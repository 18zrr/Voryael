//! Directory operations in a single ELF launch. Only /tmp and directory
//! descriptors issued here can anchor relative mutations. Each linked
//! child pins its parent by making it nonempty. Renaming a directory moves
//! that one edge; descendants and open descriptions keep their identities.
use super::{copy, vacant, InterruptFrame, Namespace, Node, Object, Open, Result, Space, Table};
use alloc::vec::Vec;

#[derive(Clone, Copy)]
pub(super) struct Location<'a> {
    pub(super) parent: usize,
    pub(super) base: &'a str,
}

impl Namespace {
    fn change_dir(&mut self, next: Option<usize>) -> Result<i64> {
        if let Some(index) = next {
            let node = self.node(index);
            if !node.directory { return Err(-20); }
            if node.mode & 0o100 == 0 { return Err(-13); }
        }
        if let Some(old) = core::mem::replace(&mut self.cwd, next) { self.reap(old); }
        Ok(0)
    }

    /// Reconstruct the path from live inode edges. Bound both the length
    /// and the walk, even for chains created with short relative names.
    fn getcwd(&self, s: &mut Space, addr: u64, size: u64) -> Result<i64> {
        let mut path = Vec::new();
        let capacity = size.min(4096) as usize;
        path.try_reserve_exact(capacity).map_err(|_| -12i64)?;
        let mut append = |name: &[u8]| -> Result<()> {
            if path.len() + name.len() > capacity {
                return Err(if size < 4096 { -34 } else { -36 });
            }
            path.extend(name.iter().rev().copied());
            Ok(())
        };
        append(&[0])?;
        if let Some(mut index) = self.cwd {
            while index != 0 {
                let dir = self.node(index);
                append(dir.name.as_deref().ok_or(-2i64)?.as_bytes())?;
                append(b"/")?;
                index = dir.parent;
            }
            append(b"/tmp")?;
        } else {
            append(b"/")?;
        }
        path.reverse();
        s.write(addr, &path).map_err(|_| -14i64)?;
        Ok(path.len() as i64)
    }

    pub(super) fn reserve_inode(&mut self, limit: usize) -> Result<usize> {
        if self.next == u64::MAX { return Err(-75); }
        // The implicit root does not consume any of the launch's file slots.
        vacant(&mut self.nodes, 1, limit + 1).map_err(|e| if e == -24 { -28 } else { e })
    }

    pub(super) fn editable(&self, loc: Location<'_>) -> Result<()> {
        if loc.base.is_empty() { return Err(-16); }
        let parent = self.node(loc.parent);
        if parent.mode & 0o300 != 0o300 { return Err(-13); }
        if parent.name.is_none() { return Err(-2); }
        Ok(())
    }

    fn mkdir(&mut self, loc: Location<'_>, mode: u64, limit: usize) -> Result<i64> {
        if self.find(loc).is_some() { return Err(-17); }
        self.editable(loc)?;
        let name = copy(loc.base)?;
        let index = self.reserve_inode(limit)?;
        self.nodes[index] = Some(Node {
            ino: self.next, name: Some(name), parent: loc.parent, directory: true,
            mode: mode as u32 & !self.umask & 0o777, descriptions: 0, mapped_pages: 0,
            seals: None, pages: Vec::new(), len: 0,
        });
        self.next += 1;
        Ok(0)
    }

    fn removable(&self, index: usize, directory: bool) -> Result<()> {
        if self.node(index).directory != directory { return Err(if directory { -20 } else { -21 }); }
        if directory && self.nodes.iter().flatten().any(|n| n.name.is_some() && n.parent == index) {
            return Err(-39);
        }
        Ok(())
    }

    fn check_move(&self, index: usize, mut parent: usize) -> Result<()> {
        if self.node(index).directory {
            while parent != 0 {
                if parent == index { return Err(-22); }
                parent = self.node(parent).parent;
            }
        }
        Ok(())
    }

    fn rename(&mut self, index: usize, dest: Location<'_>, flags: u64) -> Result<i64> {
        self.editable(dest)?;
        let target = self.find(dest);
        if flags == 1 && target.is_some() { return Err(-17); }
        if target == Some(index) { return Ok(0); }
        self.check_move(index, dest.parent)?;
        if flags == 2 {
            let other = target.ok_or(-2i64)?;
            let parent = self.node(index).parent;
            self.check_move(other, parent)?;
            // Both cycle checks precede either mutation. Exchange uses
            // the existing allocations, including for nonempty directories.
            let from = self.nodes[index].as_mut().unwrap();
            let name = from.name.take();
            from.parent = dest.parent;
            let to = self.nodes[other].as_mut().unwrap();
            to.parent = parent;
            let name = core::mem::replace(&mut to.name, name);
            self.nodes[index].as_mut().unwrap().name = name;
        } else {
            if let Some(old) = target { self.removable(old, self.node(index).directory)?; }
            let name = copy(dest.base)?;
            if let Some(old) = target { self.unlink(old); }
            let from = self.nodes[index].as_mut().unwrap();
            from.name = Some(name);
            from.parent = dest.parent;
        }
        Ok(0)
    }

    fn entries(&self, file: &mut Open, s: &mut Space, addr: u64, size: usize) -> Result<i64> {
        if !self.directory(*file) { return Err(-20); }
        let dir = self.node(file.index);
        let mut written = 0;
        // Cookies 0 and 1 address dot and dot-dot; the remaining cookies
        // address stable slots. Do not consume a record on short copy-out.
        while file.pos <= self.nodes.len() {
            let (child, name) = match file.pos {
                0 => (dir, "."),
                1 => (self.node(dir.parent), ".."),
                pos => {
                    let Some((n, name)) = self.nodes[pos - 1].as_ref()
                        .filter(|n| n.parent == file.index)
                        .and_then(|n| Some((n, n.name.as_deref()?))) else {
                        file.pos += 1;
                        continue;
                    };
                    (n, name)
                }
            };
            let len = (20 + name.len()).next_multiple_of(8);
            if len > size - written {
                if written == 0 { return Err(-22); }
                break;
            }
            let dst = addr.checked_add(written as u64).ok_or(-14i64)?;
            let out = match s.output(dst, len) {
                Ok(buf) => buf,
                Err(e) if written == 0 => return Err(e),
                Err(_) => break,
            };
            out[..8].copy_from_slice(&child.ino.to_le_bytes());
            out[8..16].copy_from_slice(&(file.pos + 1).to_le_bytes());
            out[16..18].copy_from_slice(&(len as u16).to_le_bytes());
            out[18] = if child.directory { 4 } else { 8 };
            out[19..19 + name.len()].copy_from_slice(name.as_bytes());
            out[19 + name.len()..].fill(0);
            file.pos += 1;
            written += len;
        }
        Ok(written as i64)
    }
}

impl Table {
    /// Absolute names outside this namespace go to the immutable launch
    /// archive. Relative names never fall through to an unrelated grant.
    pub(super) fn at<'a>(&self, fd: Option<u64>, path: &'a str) -> Result<Option<Location<'a>>> {
        if path.is_empty() { return Err(-2); }
        let (mut parent, rest) = if path.starts_with('/') {
            if matches!(path, "/tmp" | "/tmp/") {
                return Ok(Some(Location { parent: 0, base: "" }));
            }
            let Some(rest) = path.strip_prefix("/tmp/") else { return Ok(None) };
            (0, rest)
        } else if let Some(fd) = fd.filter(|v| *v as i32 != -100) {
            let entry = self.entry(fd).ok_or(-9i64)?;
            match self.objects[entry.index].as_ref().unwrap().object {
                Object::Temporary(file) if self.temporary.directory(file) => (file.index, path),
                _ => return Err(-20),
            }
        } else if let Some(cwd) = self.temporary.cwd {
            (cwd, path)
        } else {
            if matches!(path, "tmp" | "tmp/") { return Ok(Some(Location { parent: 0, base: "" })); }
            let Some(rest) = path.strip_prefix("tmp/") else { return Ok(None) };
            (0, rest)
        };
        if path == "." { return Ok(Some(Location { parent, base: "" })); }
        let mut parts = rest.split('/').peekable();
        while let Some(base) = parts.next() {
            if base.len() > 255 { return Err(-36); }
            if matches!(base, "" | "." | "..") { return Err(-22); }
            let dir = self.temporary.node(parent);
            if !dir.directory { return Err(-20); }
            if dir.name.is_none() { return Err(-2); }
            if dir.mode & 0o100 == 0 { return Err(-13); }
            let loc = Location { parent, base };
            if parts.peek().is_none() { return Ok(Some(loc)); }
            parent = self.temporary.find(loc).ok_or(-2i64)?;
        }
        Err(-2)
    }

    pub(super) fn directory_call(&mut self, s: &mut Space, f: &InterruptFrame) -> Result<i64> {
        if f.rax == 79 { return self.temporary.getcwd(s, f.rdi, f.rsi); }
        if f.rax == 80 {
            let path = s.path(f.rdi).ok_or(-14i64)?;
            let next = match path {
                "/" => None,
                "." => self.temporary.cwd,
                ".." => match self.temporary.cwd {
                    None => None,
                    Some(index) => {
                        let node = self.temporary.node(index);
                        if node.name.is_none() { return Err(-2); }
                        if node.mode & 0o100 == 0 { return Err(-13); }
                        (index != 0).then_some(node.parent)
                    }
                },
                _ => {
                    let loc = self.at(None, path)?.ok_or(-2i64)?;
                    Some(self.temporary.find(loc).ok_or(-2i64)?)
                }
            };
            return self.temporary.change_dir(next);
        }
        if f.rax == 81 {
            let entry = self.entry(f.rdi).ok_or(-9i64)?;
            let Object::Temporary(file) = self.objects[entry.index].as_ref().unwrap().object
                else { return Err(-20) };
            return self.temporary.change_dir(Some(file.index));
        }
        if f.rax == 217 {
            let entry = self.entry(f.rdi).ok_or(-9i64)?;
            let Object::Temporary(file) = &mut self.objects[entry.index].as_mut().unwrap().object
                else { return Err(-20) };
            return self.temporary.entries(file, s, f.rsi, (f.rdx as usize).min(65536));
        }
        let relative = f.rax >= 258;
        let src = if relative { f.rsi } else { f.rdi };
        let loc = self.at(relative.then_some(f.rdi), s.path(src).ok_or(-14i64)?)?.ok_or(-30i64)?;
        if matches!(f.rax, 83 | 258) {
            return self.temporary.mkdir(loc, if relative { f.rdx } else { f.rsi }, self.limit);
        }
        let index = self.temporary.find(loc).ok_or(-2i64)?;
        self.temporary.editable(loc)?;
        if matches!(f.rax, 82 | 264 | 316) {
            let flags = if f.rax == 316 { f.r8 } else { 0 };
            if flags > 2 { return Err(-22); }
            let dst = if relative { f.r10 } else { f.rsi };
            let dest = self.at(relative.then_some(f.rdx), s.path(dst).ok_or(-14i64)?)?.ok_or(-18i64)?;
            return self.temporary.rename(index, dest, flags);
        }
        if f.rax == 263 && f.rdx & !0x200 != 0 { return Err(-22); }
        self.temporary.removable(index, f.rax == 84 || f.rax == 263 && f.rdx == 0x200)?;
        self.temporary.unlink(index);
        Ok(0)
    }
}
