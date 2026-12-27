//! Process-owned descriptions. Duplication shares position, status flags,
//! pipe endpoint lifetime and event counters. Writable files are private
//! to the launch; a descriptor is never a host or account handle.
use super::*;
use super::anonymous::{zero_leaf, ELF_ANON, ZERO};
use crate::{interrupt::InterruptFrame, timer};
use alloc::vec::Vec;
#[path = "pipes.rs"]
mod pipes;
#[path = "epoll.rs"]
mod epoll;
#[path = "timerfd.rs"]
mod timerfd;
#[path = "temporary.rs"]
mod temporary;
use pipes::Pipe;
pub(super) use pipes::Pending;

#[derive(Clone,Copy)]
struct File { bytes: &'static [u8], ino: u64, pos: usize }
const NONBLOCK: u64 = 0x800;
const CLOEXEC: u64 = 0x80000;
// x86-64 software PTE bits. Preserve the open description's maximum
// rights separately from the current user access, including PROT_NONE.
pub(super) const SHARED: u64 = 1 << 55;
const SHARED_WRITE: u64 = 1 << 56;

#[derive(Clone, Copy)]
struct Entry {
    index: usize,
    cloexec: bool,
    generation: u64,
}

enum Object {
    Input,
    Console,
    Archive(File),
    Temporary(temporary::Open),
    Pipe { index: usize, write: bool },
    Event { count: u64, semaphore: bool },
    Poller(epoll::Poller),
    Timer(timerfd::Timer),
}

struct Description {
    object: Object,
    refs: usize,
    nonblock: bool,
}

pub(super) struct Table {
    slots: Vec<Option<Entry>>,
    objects: Vec<Option<Description>>,
    pipes: Vec<Option<Pipe>>,
    // Nothing below each cursor is vacant. A close can move a cursor
    // backwards. A failed reservation never moves it past a free entry.
    next_slot: usize,
    next_object: usize,
    next_pipe: usize,
    interests: Vec<epoll::Interest>,
    alarms: timerfd::Alarms,
    temporary: temporary::Namespace,
    limit: usize,
    // Lowering RLIMIT_NOFILE must leave existing descriptions and private
    // inode quotas intact. The launch policy is their independent ceiling.
    soft_fds: usize,
    hard_fds: usize,
    serial: u64,
    trace: [u64; 8],
}

fn vacant<T>(v: &mut Vec<Option<T>>, first: usize, limit: usize) -> Result<usize, i64> {
    if first >= limit { return Err(-24); }
    if let Some(i) = v.get(first..v.len().min(limit)).and_then(|tail| tail.iter().position(Option::is_none)) {
        return Ok(first + i);
    }
    let i = first.max(v.len());
    if i >= limit { return Err(-24); }
    v.try_reserve(i + 1 - v.len()).map_err(|_| -12i64)?;
    v.resize_with(i + 1, || None);
    Ok(i)
}

impl Table {
    pub(super) fn new() -> Result<Self, i64> {
        let limits = crate::process::limits();
        let mut files = Self {
            slots: Vec::new(), objects: Vec::new(), pipes: Vec::new(),
            next_slot: 0, next_object: 0, next_pipe: 0,
            interests: Vec::new(), alarms: Default::default(),
            temporary: temporary::Namespace::new(limits.tmp_pages)?,
            limit: limits.descriptors, soft_fds: limits.descriptors, hard_fds: limits.descriptors,
            serial: 0, trace: [0; 8],
        };
        for object in [Object::Input, Object::Console, Object::Console] { files.add(object, 0)?; }
        Ok(files)
    }

    fn attach(&mut self, slot: usize, index: usize, cloexec: bool) {
        self.serial += 1;
        self.slots[slot] = Some(Entry { index, cloexec, generation: self.serial });
        if slot == self.next_slot { self.next_slot += 1; }
        self.objects[index].as_mut().unwrap().refs += 1;
    }

    fn add(&mut self, object: Object, flags: u64) -> Result<usize, i64> {
        let slot = vacant(&mut self.slots, self.next_slot, self.soft_fds)?;
        let index = vacant(&mut self.objects, self.next_object, self.limit)?;
        self.objects[index] = Some(Description { object, refs: 0, nonblock: flags & NONBLOCK != 0 });
        self.next_object = index + 1;
        self.next_slot = slot;
        self.attach(slot, index, flags & CLOEXEC != 0);
        Ok(slot)
    }

    fn entry(&self, n: u64) -> Option<Entry> { *self.slots.get(n as usize)? }

    fn file(&self, n: u64) -> Option<File> {
        match self.objects[self.entry(n)?.index].as_ref()?.object {
            Object::Archive(file) => Some(file),
            _ => None,
        }
    }

    fn close(&mut self, n: u64) -> i64 {
        let Some(entry) = self.entry(n) else { return -9 };
        self.slots[n as usize] = None;
        self.next_slot = self.next_slot.min(n as usize);
        self.serial += 1;
        let desc = self.objects[entry.index].as_mut().unwrap();
        desc.refs -= 1;
        if desc.refs != 0 { return 0; }
        // Registrations follow the open description through dup and
        // descriptor reuse. Retire them before reusing its object index.
        self.unwatch(entry.index);
        self.next_object = self.next_object.min(entry.index);
        match self.objects[entry.index].take().unwrap().object {
            Object::Temporary(file) => self.temporary.close(file),
            Object::Timer(timer) => self.disarm(entry.index, timer),
            Object::Pipe { index, write } => {
                let pipe = self.pipes[index].as_mut().unwrap();
                let peer = if write { pipe.writer = None; pipe.reader }
                    else { pipe.reader = None; pipe.writer };
                if let Some(other) = peer { self.notify(other, 8 | 16); }
                else {
                    self.pipes[index] = None;
                    self.next_pipe = self.next_pipe.min(index);
                }
            }
            _ => {}
        }
        0
    }

    fn control(&mut self, s: &Space, f: &InterruptFrame) -> i64 {
        let Some(entry) = self.entry(f.rdi) else { return -9 };
        let (slot, cloexec) = match f.rax {
            33 | 292 => {
                if f.rax == 292 && (f.rdi == f.rsi || f.rdx & !CLOEXEC != 0) { return -22; }
                if f.rdi == f.rsi { return f.rsi as i64; }
                if f.rsi >= self.soft_fds as u64 { return -9; }
                let slot = f.rsi as usize;
                if slot >= self.slots.len() {
                    if self.slots.try_reserve(slot + 1 - self.slots.len()).is_err() { return -12; }
                    self.slots.resize(slot + 1, None);
                }
                self.close(f.rsi);
                (slot, f.rax == 292 && f.rdx & CLOEXEC != 0)
            }
            32 | 72 if f.rax == 32 || matches!(f.rsi, 0 | 1030) => {
                let first = if f.rax == 32 { 0 } else { f.rdx as usize };
                if f.rax == 72 && first >= self.soft_fds { return -22; }
                let slot = match vacant(&mut self.slots, first.max(self.next_slot), self.soft_fds) {
                    Ok(slot) => slot, Err(e) => return e,
                };
                if first <= self.next_slot { self.next_slot = slot; }
                (slot, f.rax == 72 && f.rsi == 1030)
            }
            _ => {
                let desc = self.objects[entry.index].as_mut().unwrap();
                return match f.rsi {
                    1033 | 1034 => match desc.object {
                        Object::Temporary(file) => self.temporary.seals(s, file, f.rsi == 1033, f.rdx),
                        _ => -22,
                    },
                    1032 => match desc.object {
                        Object::Pipe { .. } => pipes::CAPACITY as i64,
                        _ => -9,
                    },
                    1 => entry.cloexec as i64,
                    2 if f.rdx & !1 == 0 => {
                        self.slots[f.rdi as usize].as_mut().unwrap().cloexec = f.rdx != 0;
                        0
                    }
                    3 => {
                        let mode = match desc.object {
                            Object::Console | Object::Pipe { write: true, .. } => 1,
                            Object::Event { .. } | Object::Poller(_) | Object::Timer(_) => 2,
                            Object::Temporary(file) => file.flags as i64,
                            _ => 0,
                        };
                        mode | if desc.nonblock { NONBLOCK as i64 } else { 0 }
                    }
                    4 if f.rdx & !(NONBLOCK | temporary::APPEND | 3) == 0 => {
                        if let Object::Temporary(file) = &mut desc.object {
                            file.flags = (file.flags & 3) | (f.rdx & temporary::APPEND);
                        } else if f.rdx & temporary::APPEND != 0 { return -22; }
                        desc.nonblock = f.rdx & NONBLOCK != 0;
                        self.serial += 1;
                        0
                    }
                    _ => -22,
                };
            }
        };
        self.attach(slot, entry.index, cloexec);
        slot as i64
    }

    /// x86-64 getrlimit, setrlimit and prlimit64 share the same two-u64
    /// record. Stage input first: old and new can refer to the same buffer.
    fn nofile(&mut self, s: &mut Space, f: &InterruptFrame) -> i64 {
        let (resource, new, old) = match f.rax {
            97 if f.rsi != 0 => (f.rdi, 0, f.rsi),
            160 if f.rsi != 0 => (f.rdi, f.rsi, 0),
            302 if f.rdi <= 1 => (f.rsi, f.rdx, f.r10),
            302 => return -3,
            _ => return -14,
        };
        if resource != 7 { return -22; }
        let change = if new == 0 { None } else {
            let Some(data) = s.data(new, 16) else { return -14 };
            let soft = usize::from_le_bytes(data[..8].try_into().unwrap());
            let hard = usize::from_le_bytes(data[8..].try_into().unwrap());
            if soft > hard { return -22; }
            if hard > self.hard_fds { return -1; }
            Some((soft, hard))
        };
        if old != 0 {
            let mut record = [0; 16];
            record[..8].copy_from_slice(&self.soft_fds.to_le_bytes());
            record[8..].copy_from_slice(&self.hard_fds.to_le_bytes());
            if s.write(old, &record).is_err() { return -14; }
        }
        if let Some((soft, hard)) = change {
            self.soft_fds = soft;
            self.hard_fds = hard;
        }
        0
    }
}

fn lookup(path: &str) -> Option<File> {
    let member = super::archive::find(limine::module_bytes(2)?, path)?;
    Some(File { bytes: member.bytes, ino: member.offset as u64, pos: 0 })
}

fn mmap(files: &mut Table, s: &mut Space, f: &interrupt::InterruptFrame) -> i64 {
    const NOREPLACE: u64 = 0x100000;
    const POPULATE: u64 = 0x8000;
    // SHARED, PRIVATE, FIXED, ANONYMOUS, DENYWRITE, EXECUTABLE, NORESERVE,
    // POPULATE, STACK and FIXED_NOREPLACE. Do not silently downgrade a request
    // for locked, huge, growing or synchronized mappings.
    const FLAGS: u64 = 3 | 16 | 32 | 0x800 | 0x1000 | 0x4000 | POPULATE | 0x20000 | NOREPLACE;
    let exclusive = f.r10 & NOREPLACE != 0;
    let fixed = exclusive || f.r10 & 16 != 0;
    let prot = f.rdx;
    if f.rsi == 0 || prot & !7 != 0 || prot & 6 == 6 || f.r9 % PAGE as u64 != 0
        || !matches!(f.r10 & 3, 1 | 2) { return -22; }
    if f.r10 & !FLAGS != 0 { return -95; }
    if fixed && !f.rdi.is_multiple_of(PAGE as u64) { return -22; }
    let len = match f.rsi.checked_next_multiple_of(PAGE as u64) { Some(n) => n, None => return -12 };
    let addr = if fixed {f.rdi} else {
        let mut candidate = s.map_base;
        loop {
            let Some(stop)=candidate.checked_add(len) else {return -12};
            if stop > s.stack_floor {return -12;}
            let start=Space::index(candidate).unwrap();
            let count=(len/PAGE as u64) as usize;
            if let Some(last)=s.ptes.last_used(start..start+count) {
                candidate+=((last-start+1)*PAGE) as u64;
            } else {break candidate;}
        }
    };
    let Some(end) = addr.checked_add(len) else { return -12 };
    if addr < s.heap_limit || addr % PAGE as u64 != 0 || end > s.stack_floor { return -12; }
    let source = if f.r10 & 32 == 0 {
        if f.r9.checked_add(len).is_none_or(|n| n > i64::MAX as u64) { return -75; }
        let Some(entry) = files.entry(f.r8) else { return -9 };
        let object = &files.objects[entry.index].as_ref().unwrap().object;
        match object {
            Object::Temporary(file) if files.temporary.directory(*file) => return -19,
            Object::Temporary(file) if file.flags & 3 == 1 => return -13,
            Object::Archive(_) | Object::Temporary(_) => Some(object),
            _ => return -9,
        }
    } else { None };
    let first = Space::index(addr).unwrap();
    let last = Space::index(end - 1).unwrap();
    // A logical zero or PROT_NONE reservation occupies the interval too.
    // Check under the joined broker before allocating any table or frame.
    if exclusive && s.ptes.last_used(first..last+1).is_some() { return -17; }
    if f.r10 & 3 == 1 {
        let file = match source {
            Some(Object::Temporary(file)) => Some(*file),
            None if f.r9 == 0 => None,
            None => return -22,
            _ => return -95,
        };
        let pages = first..last+1;
        if s.prepare_tables(pages.clone()).is_err() { return -12; }
        if let Err(e) = files.temporary.map_shared(s, file, pages.clone(), f.r9 as usize, prot) {
            s.trim_tables(pages);
            return e;
        }
        return addr as i64;
    }
    if s.prepare_tables(first..last+1).is_err() { return -12; }
    // Read-only zero aliases already have a present hardware leaf. Writable
    // population uses the full reservation path, including sparse holes.
    let lazy = prot & 4 == 0 && (prot & 2 == 0 || f.r10 & POPULATE == 0);
    if source.is_none() && lazy {
        // The broker owns a stopped root. Invalidate the previous supervisor
        // aliases before releasing private pages on a fixed replacement.
        if fixed && !exclusive {
            files.temporary.detach(s, first..last+1);
            s.window.retire(first..last+1);
        }
        s.ptes.fill(first..last+1, zero_leaf(prot) | ELF_ANON);
        return addr as i64;
    }
    if let Some(Object::Temporary(file)) = source.filter(|_| lazy) {
        // Retain a snapshot of the file's populated pages. Every hole
        // starts as a read-only zero alias, including in writable views.
        // The ELF_ANON marker stays clear: discard must reject file views.
        let start = f.r9 as usize / PAGE;
        let indices = files.temporary.data_pages(*file, start, last - first + 1)
            .map(|(offset, _)| first + offset);
        if s.window.reserve_scattered(indices).is_err() {
            s.trim_tables(first..last+1);
            return -12;
        }
        if fixed && !exclusive { files.temporary.detach(s, first..last+1); }
        let data = files.temporary.data_pages(*file, start, last - first + 1);
        let indices = data.clone().map(|(offset, _)| first + offset);
        s.ptes.fill(first..last+1, zero_leaf(prot));
        for (offset, bytes) in data {
            let i = first + offset;
            s.ptes[i] = 0;
            // Both page tables and every destination frame were acquired
            // before the first change to this stopped address space.
            let page = s.map(addr + (offset * PAGE) as u64, prot & 2 != 0, false).unwrap();
            page.copy_from_slice(bytes);
            if prot == 0 { s.ptes[i] &= !4; }
        }
        if fixed && !exclusive {
            // Bind all new data first. Retiring gaps can prune unrelated
            // unpublished reservations in the same 16-page chunk.
            let mut gap = first;
            for i in indices {
                s.window.retire(gap..i);
                gap = i + 1;
            }
            s.window.retire(gap..last+1);
        }
        return addr as i64;
    }
    if s.window.reserve_private(first..last+1).is_err() {
        s.trim_tables(first..last+1);
        return -12;
    }
    if fixed && !exclusive { files.temporary.detach(s, first..last+1); }
    for p in (addr..end).step_by(PAGE) {
        let i = Space::index(p).unwrap();
        if !fixed && s.ptes[i] != 0 { return -12; }
        s.ptes[i] = 0;
        let page = s.map(p,prot & 2 != 0, prot & 4 != 0).unwrap();
        if let Some(object) = source {
            if let Some(offset) = f.r9.checked_add(p-addr).and_then(|n| usize::try_from(n).ok()) {
                match object {
                    Object::Archive(file) => if let Some(rest) = file.bytes.get(offset..) {
                        let n = PAGE.min(rest.len());
                        page[..n].copy_from_slice(&rest[..n]);
                    },
                    Object::Temporary(file) => files.temporary.read(*file, offset, page),
                    _ => unreachable!(),
                }
            }
        } else { s.ptes[i] |= ELF_ANON; }
        // Keep physical frame metadata for later mprotect, remove user access
        // for PROT_NONE so userspace cannot touch a reservation.
        if prot == 0 { s.ptes[i] &= !4; }
        unsafe { asm!("invlpg [{}]",in(reg) p); }
    }
    addr as i64
}

/// Validate the whole interval before discarding, reclaiming or populating
/// the first page. ELF mappings use present zero leaves for readable holes.
fn advise(s: &mut Space, addr: u64, len: u64, advice: u64) -> i64 {
    if !matches!(advice, 4 | 21..=23) { return -22; }
    if !addr.is_multiple_of(PAGE as u64) { return -22; }
    if len == 0 { return 0; }
    let Some(last) = addr.checked_add(len - 1).and_then(Space::index) else { return -12 };
    let Some(first) = Space::index(addr) else { return -12 };
    let pages = first..last+1;
    for i in pages.clone() {
        let pte = s.ptes[i];
        if pte == 0 { return -12; }
        if advice >= 22 {
            if !anonymous::permits(pte, advice == 23) { return -22; }
        } else if pte & (ELF_ANON | NX) != ELF_ANON | NX { return -22; }
    }
    if advice == 21 {
        // MADV_PAGEOUT is advisory. Without a paging grant, only identical
        // zeros can be evicted without throwing away application data.
        s.reclaim_zeros(pages.clone(), pages.len());
        return 0;
    }
    if advice == 22 {
        s.prime_input(addr, len as usize);
        return 0;
    }
    if advice == 23 {
        // Do not reserve private copies for shared files. The sparse
        // reservation rolls back all holes on failure, including when
        // nonzero pages and unrelated mappings separate them.
        let holes = pages.clone().filter(|&i| s.ptes[i] & ZERO != 0);
        let result = if pages.clone().all(|i| s.ptes[i] & ZERO != 0) {
            s.window.reserve_private(pages.clone())
        } else {
            s.window.reserve_scattered(holes)
        };
        if result.is_err() { return -12; }
        let mut i = first;
        while i <= last {
            if s.ptes[i] & ZERO == 0 { i += 1; continue; }
            let start = i;
            while i <= last && s.ptes[i] & ZERO != 0 { i += 1; }
            s.make_private(start..i);
        }
        return 0;
    }
    for i in first..=last {
        let pte = s.ptes[i];
        let prot = if pte & 4 == 0 { 0 } else if anonymous::permits(pte, true) { 3 } else { 1 };
        s.ptes[i] = zero_leaf(prot) | ELF_ANON;
    }
    s.window.retire(first..last+1);
    0
}

fn stat(s: &mut Space, file: File, out:u64) -> i64 {
    let mut st = [0;144];
    st[0..8].copy_from_slice(&1u64.to_le_bytes()); // st_dev
    st[8..16].copy_from_slice(&file.ino.to_le_bytes());
    st[16..24].copy_from_slice(&1u64.to_le_bytes());
    st[24..28].copy_from_slice(&0o100555u32.to_le_bytes());
    st[48..56].copy_from_slice(&(file.bytes.len() as u64).to_le_bytes());
    st[56..64].copy_from_slice(&4096u64.to_le_bytes());
    if s.write(out,&st).is_ok() {0} else {-14}
}

impl Table {
pub(super) fn syscall(&mut self, s: &mut Space, f: &InterruptFrame) -> i64 {
    match f.rax {
        2 | 4..=6 | 8 | 21 | 76 | 77 | 79..=85 | 87 | 90 | 91 | 95 | 217 | 257 | 258 |
        262..=264 | 268 | 269 | 285 | 316 | 319 | 436 | 439 => self.regular(s, f).unwrap_or_else(|e| e),
        97 | 160 | 302 => self.nofile(s, f),
        3 => self.close(f.rdi),
        22 | 293 => self.pipe(s, f).unwrap_or_else(|e| e),
        16 => self.ioctl(s, f),
        213 | 233 | 291 => self.epoll_control(s, f).unwrap_or_else(|e| e),
        283 | 286 | 287 => self.timer_control(s, f).unwrap_or_else(|e| e),
        32 | 33 | 72 | 292 => self.control(s, f),
        284 | 290 => self.event(f).unwrap_or_else(|e| e),
        28 => advise(s, f.rdi, f.rsi, f.rdx),
        26 => {
            // Temporary files are in RAM. Writes are already visible to
            // every descriptor and alias, so no cache needs flushing.
            if !f.rdi.is_multiple_of(PAGE as u64) || f.rdx & !7 != 0 || f.rdx & 5 == 5 {
                return -22;
            }
            if f.rsi == 0 { return 0; }
            let Some(first) = Space::index(f.rdi) else { return -12 };
            let Some(last) = f.rdi.checked_add(f.rsi - 1).and_then(Space::index) else { return -12 };
            if (first..=last).any(|i| s.ptes[i] == 0) { return -12; }
            if (first..=last).any(|i| s.ptes[i] & SHARED == 0) { return -95; }
            0
        }
        9 => {
            let r=mmap(self,s,f);
            if r<0 {
                log::serial_puts("[runelf] mmap failed: len="); log::serial_put_hex(f.rsi);
                log::serial_puts(" addr="); log::serial_put_hex(f.rdi);
                log::serial_puts(" prot="); log::serial_put_hex(f.rdx);
                log::serial_puts(" flags="); log::serial_put_hex(f.r10);
                log::serial_puts("\n");
            }
            r
        },
        10 | 11 => {
            let prot = f.rdx;
            let Some(sz) = f.rsi.checked_next_multiple_of(PAGE as u64) else {return -22};
            let Some(end) = f.rdi.checked_add(sz) else {return -22};
            if f.rdi < BASE || f.rdi % PAGE as u64 != 0 || end > end_address() ||
                (f.rax == 11 && sz == 0) || (f.rax==10 && (prot & !7 != 0 || prot & 6 == 6)) {return -22;}
            if sz == 0 { return 0; }
            let pages = Space::index(f.rdi).unwrap()..Space::index(end - 1).unwrap()+1;
            if f.rax == 10 {
                for i in pages.clone() {
                    let pte = s.ptes[i];
                    if pte & 1 == 0 { return -12; }
                    if pte & SHARED != 0 && (prot & 4 != 0 || prot & 2 != 0 && pte & SHARED_WRITE == 0) {
                        return -13;
                    }
                }
            } else {
                self.temporary.detach(s, pages.clone());
            }
            // Never make the system zero frame executable. Acquire private
            // backing for all zero leaves before changing any permission.
            if f.rax == 10 && prot & 4 != 0 {
                if pages.clone().any(|i| s.ptes[i] & ZERO != 0)
                    && s.window.reserve_private(pages.clone()).is_err() { return -12; }
            }
            for addr in (f.rdi..end).step_by(PAGE) {
                let i = Space::index(addr).unwrap();
                if f.rax == 11 {
                    if s.ptes[i] == 0 { continue; }
                    s.ptes[i] = 0;
                } else if s.ptes[i] & SHARED != 0 {
                    s.ptes[i] = (s.ptes[i] & !6) | (prot & 2) | if prot != 0 { 4 } else { 0 };
                } else if s.ptes[i] & ZERO != 0 && prot & 4 == 0 {
                    s.ptes[i] = zero_leaf(prot) | (s.ptes[i] & ELF_ANON);
                } else {
                    if s.ptes[i] & ZERO != 0 {
                        s.window.bind_zeroed(i..i+1);
                    }
                    s.ptes[i] = s.window.physical(i) | (s.ptes[i] & ELF_ANON) | 1 |
                        (if prot!=0 {4} else {0}) | (if prot & 2 != 0 {2} else {0}) |
                        (if prot & 4 == 0 {NX} else {0});
                }
                if f.rax == 10 || sz < 32 * PAGE as u64 {
                    unsafe {asm!("invlpg [{}]",in(reg) addr);}
                }
            }
            if f.rax == 11 {
                s.window.retire(pages.clone());
                s.trim_tables(pages);
            }
            0
        }
        89 if s.path(f.rdi)==Some("/proc/self/exe") => {
            let bytes = b"/app/program";
            let n = bytes.len().min(f.rdx as usize);
            if s.write(f.rsi,&bytes[..n]).is_ok() {n as i64} else {-14}
        }
        39 | 111 => 1, // isolated launch namespace
        121 | 124 if f.rdi <= 1 => 1,
        121 | 124 => -3,
        102 | 104 | 107 | 108 => super::identity(),
        110 => 0, // boot-launched, no userspace parent
        228 | 229 => {
            let ns = match timer::time(f.rdi, f.rax == 229) { Ok(ns) => ns, Err(e) => return e };
            let mut ts = [0;16];
            ts[..8].copy_from_slice(&(ns/1_000_000_000).to_le_bytes());
            ts[8..].copy_from_slice(&(ns%1_000_000_000).to_le_bytes());
            if (f.rax == 229 && f.rsi == 0) || s.write(f.rsi,&ts).is_ok() {0} else {-14}
        }
        318 => s.write_random(f.rdi, (f.rsi as usize).min(256)),
        _ => {
            let bit=1u64<<(f.rax%64);
            if f.rax<512 && self.trace[f.rax as usize/64] & bit == 0 {
                self.trace[f.rax as usize/64] |= bit;
                log::serial_puts("[runelf] unsupported syscall "); log::serial_put_dec(f.rax); log::serial_puts("\n");
            }
            -38
        }
    }
}
}
