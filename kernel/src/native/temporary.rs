//! A private /tmp for the ELF runner. The joined broker serializes namespace
//! changes. A name and each independent open description own separate links
//! to an inode; dup shares the description, including its seek position.
use super::{lookup, stat, vacant, InterruptFrame, Object, Space, Table, CLOEXEC, NONBLOCK, PAGE};
use crate::paging::{Extent, PageRun};
use alloc::{string::String, vec::Vec};
use core::ops::{Deref, DerefMut};
#[path = "directories.rs"]
mod directories;
#[path = "shared_file.rs"]
mod shared_file;
use directories::Location;

const CREATE: u64 = 0x40;
const EXCL: u64 = 0x80;
const TRUNC: u64 = 0x200;
pub(super) const APPEND: u64 = 0x400;
const LARGEFILE: u64 = 0x8000;
const DIRECTORY: u64 = 0x10000;
const NOFOLLOW: u64 = 0x20000;
const MFD_CLOEXEC: u64 = 1;
const MFD_ALLOW_SEALING: u64 = 2;
const SEAL_SEAL: u64 = 1;
const SEAL_SHRINK: u64 = 2;
const SEAL_GROW: u64 = 4;
const SEAL_WRITE: u64 = 8;
const SEAL_FUTURE_WRITE: u64 = 16;
const NO_WRITES: u64 = SEAL_WRITE | SEAL_FUTURE_WRITE;
type Result<T> = core::result::Result<T, i64>;

// Never expose a general heap allocation to a user page table. An inode
// owns whole zeroed frames, accessed by the broker only after all CPUs
// using this compatibility root have stopped. A mapping pins the inode.
struct DataPage(PageRun);

impl DataPage {
    fn new() -> Result<Self> {
        let frame = Extent::single().ok_or(-12i64)?;
        // SAFETY: a newly acquired, exclusively owned, unpublished page.
        unsafe { frame.pointer().write_bytes(0, PAGE); }
        Ok(Self(frame))
    }
}

impl Deref for DataPage {
    type Target = [u8; PAGE];
    fn deref(&self) -> &Self::Target {
        // SAFETY: DataPage owns the initialized frame. No user slice is
        // active during file operations; aliased transfers use staging.
        unsafe { &*self.0.pointer().cast() }
    }
}

impl DerefMut for DataPage {
    fn deref_mut(&mut self) -> &mut Self::Target {
        // SAFETY: the stopped broker is the sole writer until dispatch.
        unsafe { &mut *self.0.pointer().cast() }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Open {
    index: usize,
    pub(super) flags: u64,
    pub(super) pos: usize,
}

enum Create<'a> {
    Named(Location<'a>, u64),
    Memfd { allow_sealing: bool },
}

struct Node {
    ino: u64,
    name: Option<String>,
    parent: usize,
    directory: bool,
    mode: u32,
    descriptions: usize,
    mapped_pages: usize,
    // Only a memfd has seals. An unlinked regular file remains distinct.
    seals: Option<u64>,
    // Sorted by logical page number. Holes, including a large ftruncate,
    // require neither backing pages nor per-hole metadata.
    pages: Vec<(usize, DataPage)>,
    len: usize,
}

impl Node {
    fn sealed(&self, mask: u64) -> bool { self.seals.unwrap_or(0) & mask != 0 }
}

pub(super) struct Namespace {
    nodes: Vec<Option<Node>>,
    pins: Vec<shared_file::Pin>,
    // None denotes the read-only launch root. A current /tmp directory
    // has its own lifetime independent of descriptor closure and rename.
    cwd: Option<usize>,
    next: u64,
    free: usize,
    umask: u32,
}

fn copy(text: &str) -> Result<String> {
    let mut dst = String::new();
    dst.try_reserve_exact(text.len()).map_err(|_| -12i64)?;
    dst.push_str(text);
    Ok(dst)
}

impl Namespace {
    pub(super) fn new(pages: usize) -> Result<Self> {
        let mut nodes = Vec::new();
        nodes.try_reserve(1).map_err(|_| -12i64)?;
        nodes.push(Some(Node {
            ino: 1, name: Some(String::new()), parent: 0, directory: true, mode: 0o700,
            descriptions: 0, mapped_pages: 0, seals: None, pages: Vec::new(), len: 0,
        }));
        Ok(Self { nodes, pins: Vec::new(), cwd: None, next: 2, free: pages, umask: 0o022 })
    }

    fn find(&self, loc: Location<'_>) -> Option<usize> {
        if loc.base.is_empty() { return Some(loc.parent); }
        self.nodes.iter().position(|n| n.as_ref().is_some_and(|n|
            n.parent == loc.parent && n.name.as_deref() == Some(loc.base)))
    }

    fn node(&self, index: usize) -> &Node { self.nodes[index].as_ref().unwrap() }

    pub(super) fn directory(&self, file: Open) -> bool { self.node(file.index).directory }

    fn reap(&mut self, index: usize) {
        let n = self.node(index);
        if n.descriptions == 0 && n.mapped_pages == 0 && n.name.is_none() && self.cwd != Some(index) {
            self.free += n.pages.len();
            self.nodes[index] = None;
        }
    }

    pub(super) fn close(&mut self, file: Open) {
        self.nodes[file.index].as_mut().unwrap().descriptions -= 1;
        self.reap(file.index);
    }

    fn unlink(&mut self, index: usize) {
        let node = self.nodes[index].as_mut().unwrap();
        node.name = None;
        // A removed directory can remain open. No descriptor may follow
        // its old parent index after that parent is deleted and reused.
        node.parent = index;
        self.reap(index);
    }

    fn resize(&mut self, index: usize, len: usize) -> Result<()> {
        if len > i64::MAX as usize { return Err(-22); }
        let n = self.node(index);
        if (len < n.len && n.sealed(SEAL_SHRINK)) || (len > n.len && n.sealed(SEAL_GROW)) {
            return Err(-1);
        }
        if self.pinned(index, len, n.len) { return Err(-16); }
        let n = self.nodes[index].as_mut().unwrap();
        if len < n.len {
            let keep = n.pages.partition_point(|(i, _)| *i < len.div_ceil(PAGE));
            self.free += n.pages.len() - keep;
            n.pages.truncate(keep);
            if let Some((i, tail)) = n.pages.last_mut() {
                if *i == len / PAGE { tail[len % PAGE..].fill(0); }
            }
            if keep == 0 {
                n.pages = Vec::new();
            } else if keep < n.pages.capacity() / 4 {
                // Shrinking a file must still succeed under memory pressure.
                let mut smaller = Vec::new();
                if smaller.try_reserve_exact(keep).is_ok() {
                    smaller.append(&mut n.pages);
                    n.pages = smaller;
                }
            }
        }
        n.len = len;
        Ok(())
    }

    pub(super) fn len(&self, file: Open) -> usize { self.node(file.index).len }

    /// Page-aligned data extents for an independent private mapping.
    /// Resize clears truncated tails; gaps have no physical allocation.
    pub(super) fn data_pages(&self, file: Open, start: usize, count: usize)
        -> impl Iterator<Item = (usize, &[u8; PAGE])> + Clone
    {
        let pages = &self.node(file.index).pages;
        let first = pages.partition_point(|p| p.0 < start);
        let end = pages.partition_point(|p| p.0 < start + count);
        pages[first..end].iter().map(move |(i, data)| (*i - start, &**data))
    }

    /// Punch a hole without growing or truncating the file. Work is
    /// proportional to resident data, even for a sparse multi-GiB range.
    fn punch(&mut self, file: Open, offset: u64, len: u64) -> Result<i64> {
        if self.directory(file) { return Err(-21); }
        if file.flags & 3 == 0 { return Err(-9); }
        if len == 0 || offset > i64::MAX as u64 || len > i64::MAX as u64 { return Err(-22); }
        let end = offset.checked_add(len).filter(|&v| v <= i64::MAX as u64).ok_or(-27i64)? as usize;
        if self.node(file.index).sealed(NO_WRITES) { return Err(-1); }
        if self.pinned(file.index, offset as usize, end) { return Err(-16); }
        let node = self.nodes[file.index].as_mut().unwrap();
        let old = node.pages.len();
        node.pages.retain_mut(|(i, bytes)| {
            let base = *i * PAGE;
            let lo = (offset as usize).saturating_sub(base);
            let hi = end.saturating_sub(base).min(PAGE);
            if lo == 0 && hi == PAGE { return false; }
            if lo < hi { bytes[lo..hi].fill(0); }
            true
        });
        self.free += old - node.pages.len();
        if node.pages.is_empty() { node.pages = Vec::new(); }
        Ok(0)
    }

    /// Reserve every output page before changing even the first byte.
    pub(super) fn prepare_write(&mut self, file: Open, pos: usize, end: usize) -> Result<()> {
        if end > i64::MAX as usize { return Err(-27); }
        let node = self.node(file.index);
        if node.sealed(NO_WRITES) || (end > node.len && node.sealed(SEAL_GROW)) { return Err(-1); }
        self.materialize(file, pos, end)?;
        let node = self.nodes[file.index].as_mut().unwrap();
        node.len = node.len.max(end);
        Ok(())
    }

    // A readable shared view may need frames for holes even on a sealed
    // inode. Allocation alone cannot change the length or any file byte.
    fn materialize(&mut self, file: Open, pos: usize, end: usize) -> Result<()> {
        let node = self.nodes[file.index].as_mut().unwrap();
        let first = pos / PAGE;
        let last = end.div_ceil(PAGE);
        let lo = node.pages.partition_point(|(i, _)| *i < first);
        let hi = node.pages.partition_point(|(i, _)| *i < last);
        let missing = last - first - (hi - lo);
        if missing > self.free { return Err(-28); }
        if missing != 0 {
            // A shared mapping may cover the entire quota. Stage only
            // missing pages, then merge the affected interval once.
            let mut fresh = Vec::new();
            fresh.try_reserve_exact(missing).map_err(|_| -12i64)?;
            for i in first..last {
                if node.pages[lo..hi].binary_search_by_key(&i, |p| p.0).is_err() {
                    fresh.push((i, DataPage::new()?));
                }
            }
            node.pages.try_reserve(missing).map_err(|_| -12i64)?;
            node.pages.append(&mut fresh);
            node.pages[hi..].rotate_right(missing);
            node.pages[lo..hi + missing].sort_unstable_by_key(|p| p.0);
            self.free -= missing;
        }
        Ok(())
    }

    fn seek_extent(&self, file: Open, pos: usize, data: bool) -> Result<usize> {
        let node = self.node(file.index);
        if pos >= node.len { return Err(-6); }
        let mut page = pos / PAGE;
        let start = node.pages.partition_point(|p| p.0 < page);
        if data {
            let next = node.pages.get(start).ok_or(-6i64)?.0;
            return Ok(pos.max(next * PAGE));
        }
        for (i, _) in &node.pages[start..] {
            if *i != page { break; }
            page += 1;
        }
        Ok(node.len.min(pos.max(page * PAGE)))
    }

    pub(super) fn read(&self, file: Open, mut pos: usize, dst: &mut [u8]) {
        let node = self.node(file.index);
        let count = dst.len().min(node.len.saturating_sub(pos));
        let mut out = &mut dst[..count];
        while !out.is_empty() {
            let off = pos % PAGE;
            let n = out.len().min(PAGE - off);
            match node.pages.binary_search_by_key(&(pos / PAGE), |p| p.0) {
                Ok(i) => out[..n].copy_from_slice(&node.pages[i].1[off..off + n]),
                Err(_) => out[..n].fill(0),
            }
            out = &mut out[n..];
            pos += n;
        }
    }

    pub(super) fn write(&mut self, file: Open, mut pos: usize, mut src: &[u8]) {
        let node = self.nodes[file.index].as_mut().unwrap();
        while !src.is_empty() {
            let off = pos % PAGE;
            let n = src.len().min(PAGE - off);
            let i = node.pages.binary_search_by_key(&(pos / PAGE), |p| p.0).unwrap();
            node.pages[i].1[off..off + n].copy_from_slice(&src[..n]);
            src = &src[n..];
            pos += n;
        }
    }

    fn stat(&self, index: usize, s: &mut Space, out: u64) -> i64 {
        let node = self.node(index);
        let mut bytes = [0; 144];
        let uid = super::super::identity() as u32;
        bytes[..8].copy_from_slice(&2u64.to_le_bytes());
        bytes[8..16].copy_from_slice(&node.ino.to_le_bytes());
        let links = if node.name.is_none() { 0u64 } else if node.directory {
            2 + self.nodes.iter().flatten().filter(|n|
                n.directory && n.parent == index && n.ino != node.ino && n.name.is_some()).count() as u64
        } else { 1 };
        let kind = if node.directory { 0o040000 } else { 0o100000 };
        bytes[16..24].copy_from_slice(&links.to_le_bytes());
        bytes[24..28].copy_from_slice(&(kind | node.mode).to_le_bytes());
        bytes[28..32].copy_from_slice(&uid.to_le_bytes());
        bytes[32..36].copy_from_slice(&uid.to_le_bytes());
        bytes[48..56].copy_from_slice(&node.len.to_le_bytes());
        bytes[56..64].copy_from_slice(&PAGE.to_le_bytes());
        bytes[64..72].copy_from_slice(&(node.pages.len() * (PAGE / 512)).to_le_bytes());
        if s.write(out, &bytes).is_ok() { 0 } else { -14 }
    }
}

impl Table {
    fn open_temporary(&mut self, target: Create<'_>, flags: u64) -> Result<i64> {
        let (name, mode, seals) = match target {
            Create::Named(loc, mode) => (Some(loc), mode as u32 & !self.temporary.umask & 0o777, None),
            Create::Memfd { allow_sealing } => (None, 0o600, Some(if allow_sealing { 0 } else { SEAL_SEAL })),
        };
        if flags & !(3 | CREATE | EXCL | TRUNC | APPEND | NONBLOCK | LARGEFILE | DIRECTORY | NOFOLLOW | CLOEXEC) != 0
            || flags & (DIRECTORY | CREATE) == DIRECTORY | CREATE
            || flags & 3 == 3 || flags & TRUNC != 0 && flags & 3 == 0 { return Err(-22); }
        let existing = name.and_then(|path| self.temporary.find(path));
        let index = if let Some(index) = existing {
            if flags & (CREATE | EXCL) == CREATE | EXCL { return Err(-17); }
            let node = self.temporary.node(index);
            if node.directory && flags & (3 | TRUNC | CREATE) != 0 { return Err(-21); }
            if !node.directory && flags & DIRECTORY != 0 { return Err(-20); }
            let need = [4, 2, 6][(flags & 3) as usize];
            if (node.mode >> 6) & need != need { return Err(-13); }
            if flags & TRUNC != 0 && node.mapped_pages != 0 { return Err(-16); }
            index
        } else {
            if flags & CREATE == 0 { return Err(-2); }
            if let Some(loc) = name { self.temporary.editable(loc)?; }
            self.temporary.reserve_inode(self.limit)?
        };
        // All fallible metadata and descriptor reservations precede both
        // creation and O_TRUNC. No lookup can see an uncommitted inode.
        let new_name = if existing.is_none() { name.map(|n| copy(n.base)).transpose()? } else { None };
        let file = Open { index, flags: flags & (3 | APPEND), pos: 0 };
        let fd = self.add(Object::Temporary(file), flags)?;
        let ns = &mut self.temporary;
        if existing.is_none() {
            ns.nodes[index] = Some(Node {
                name: new_name, ino: ns.next, descriptions: 1, directory: false,
                parent: name.map_or(index, |n| n.parent),
                mode, seals, mapped_pages: 0, pages: Vec::new(), len: 0,
            });
            ns.next += 1;
        } else {
            ns.nodes[index].as_mut().unwrap().descriptions += 1;
            if flags & TRUNC != 0 { ns.resize(index, 0).unwrap(); }
        }
        Ok(fd as i64)
    }

    fn temporary_fd(&self, fd: u64) -> Result<Open> {
        let entry = self.entry(fd).ok_or(-9i64)?;
        match self.objects[entry.index].as_ref().unwrap().object {
            Object::Temporary(file) => Ok(file),
            Object::Archive(_) => Err(-30),
            _ => Err(-22),
        }
    }

    pub(super) fn regular(&mut self, s: &mut Space, f: &InterruptFrame) -> Result<i64> {
        match f.rax {
            2 | 85 | 257 => {
                let (p, flags, mode) = match f.rax {
                    2 => (f.rdi, f.rsi, f.rdx),
                    85 => (f.rdi, CREATE | TRUNC | 1, f.rsi),
                    _ => (f.rsi, f.rdx, f.r10),
                };
                let path = s.path(p).ok_or(-14i64)?;
                if let Some(loc) = self.at((f.rax == 257).then_some(f.rdi), path)? {
                    return self.open_temporary(Create::Named(loc, mode), flags);
                }
                if flags & (3 | TRUNC | CREATE) != 0 { return Err(-30); }
                let file = lookup(path).ok_or(-2i64)?;
                if flags & DIRECTORY != 0 { return Err(-20); }
                Ok(self.add(Object::Archive(file), flags)? as i64)
            }
            319 => {
                if f.rsi & !(MFD_CLOEXEC | MFD_ALLOW_SEALING) != 0 { return Err(-22); }
                if s.path(f.rdi).ok_or(-14i64)?.len() > 249 { return Err(-22); }
                let target = Create::Memfd { allow_sealing: f.rsi & MFD_ALLOW_SEALING != 0 };
                self.open_temporary(target, 2 | CREATE | if f.rsi & MFD_CLOEXEC != 0 { CLOEXEC } else { 0 })
            }
            4 | 5 | 6 | 262 => {
                let out = if f.rax == 262 { f.rdx } else { f.rsi };
                if f.rax == 262 && f.r10 & !(0x1000 | 0x100 | 0x800) != 0 { return Err(-22); }
                if f.rax == 5 || f.rax == 262 && f.r10 & 0x1000 != 0 && s.path(f.rsi) == Some("") {
                    if let Some(file) = self.file(f.rdi) { return Ok(stat(s, file, out)); }
                    return Ok(self.temporary.stat(self.temporary_fd(f.rdi)?.index, s, out));
                }
                let path = s.path(if f.rax == 262 { f.rsi } else { f.rdi }).ok_or(-14i64)?;
                if let Some(loc) = self.at((f.rax == 262).then_some(f.rdi), path)? {
                    let index = self.temporary.find(loc).ok_or(-2i64)?;
                    return Ok(self.temporary.stat(index, s, out));
                }
                let file = lookup(path).ok_or(-2i64)?;
                Ok(stat(s, file, out))
            }
            8 => {
                let entry = self.entry(f.rdi).ok_or(-9i64)?;
                let (cursor, size) = match &mut self.objects[entry.index].as_mut().unwrap().object {
                    Object::Archive(file) => (&mut file.pos, file.bytes.len()),
                    Object::Temporary(file) => {
                        if matches!(f.rdx, 3 | 4) {
                            if self.temporary.directory(*file) { return Err(-22); }
                            if f.rsi > i64::MAX as u64 { return Err(-22); }
                            file.pos = self.temporary.seek_extent(*file, f.rsi as usize, f.rdx == 3)?;
                            return Ok(file.pos as i64);
                        }
                        let size = self.temporary.len(*file);
                        (&mut file.pos, size)
                    }
                    _ => return Err(-29),
                };
                let base = match f.rdx { 0 => 0, 1 => *cursor, 2 => size, _ => return Err(-22) };
                let pos = base.checked_add_signed(f.rsi as isize).ok_or(-22i64)?;
                if pos > i64::MAX as usize { return Err(-22); }
                *cursor = pos;
                Ok(pos as i64)
            }
            21 | 269 | 439 => {
                if f.rax == 439 && f.r10 & !(0x100 | 0x200) != 0 { return Err(-22); }
                let (p, mode) = if f.rax == 21 { (f.rdi, f.rsi) } else { (f.rsi, f.rdx) };
                if mode & !7 != 0 { return Err(-22); }
                let path = s.path(p).ok_or(-14i64)?;
                let bits = if let Some(loc) = self.at((f.rax != 21).then_some(f.rdi), path)? {
                    let index = self.temporary.find(loc).ok_or(-2i64)?;
                    self.temporary.node(index).mode >> 6
                } else { lookup(path).ok_or(-2i64)?; 5 };
                if bits & mode as u32 == mode as u32 { Ok(0) } else { Err(-13) }
            }
            76 | 77 | 90 | 91 | 268 => {
                let index = if matches!(f.rax, 77 | 91) {
                    let open = self.temporary_fd(f.rdi)?;
                    if f.rax == 77 && open.flags & 3 == 0 { return Err(-22); }
                    open.index
                } else {
                    let path = s.path(if f.rax == 268 { f.rsi } else { f.rdi }).ok_or(-14i64)?;
                    let loc = self.at((f.rax == 268).then_some(f.rdi), path)?.ok_or(-30i64)?;
                    self.temporary.find(loc).ok_or(-2i64)?
                };
                match f.rax {
                    76 | 77 => {
                        if self.temporary.node(index).directory { return Err(-21); }
                        if f.rax == 76 && self.temporary.node(index).mode & 0o200 == 0 { return Err(-13); }
                        self.temporary.resize(index, f.rsi as usize)?;
                    }
                    _ => {
                        let mode = if f.rax == 268 { f.rdx } else { f.rsi };
                        self.temporary.nodes[index].as_mut().unwrap().mode = mode as u32 & 0o777;
                    }
                }
                Ok(0)
            }
            79..=84 | 87 | 217 | 258 | 263 | 264 | 316 => self.directory_call(s, f),
            285 => {
                let file = self.temporary_fd(f.rdi)?;
                if f.rsi != 3 { return Err(-95); } // PUNCH_HOLE | KEEP_SIZE
                self.temporary.punch(file, f.rdx, f.r10)
            }
            95 => Ok(core::mem::replace(&mut self.temporary.umask, f.rdi as u32 & 0o777) as i64),
            436 => {
                let (first, last) = (f.rdi as u32 as usize, f.rsi as u32 as usize);
                if first > last || f.rdx & !4 != 0 { return Err(-22); }
                for i in first..(last + 1).min(self.slots.len()) {
                    if f.rdx == 0 { self.close(i as u64); }
                    else if let Some(slot) = &mut self.slots[i] { slot.cloexec = true; }
                }
                Ok(0)
            }
            _ => Err(-38),
        }
    }
}
