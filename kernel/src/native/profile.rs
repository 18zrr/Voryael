//! File broker for a launch-granted Browser profile on the mounted Voryael FS.
//! Disk operations run on the kernel page table while all app threads are paused.
use super::Space;
use crate::{fs, interrupt::InterruptFrame};
use alloc::{format, string::String};
use voryael_fs::FsError;

const DIRECTORY: &str = "BrowserData";
const FILE_LIMIT: u64 = 256 * 1024;
const FILE_COUNT: usize = 16;

struct Handle {
    inode: u32,
    path: String,
    writable: bool,
}

pub(super) struct Profile {
    handles: [Option<Handle>; FILE_COUNT],
}

fn errno(err: FsError) -> i64 {
    match err {
        FsError::FileNotFound => -2,
        FsError::DiskFull => -28,
        FsError::PermissionDenied => -13,
        FsError::InvalidPath => -22,
        _ => -5,
    }
}

impl Profile {
    pub(super) fn new() -> Self {
        Self { handles: [const { None }; FILE_COUNT] }
    }

    fn named(&mut self, space: &Space, f: &InterruptFrame) -> Result<i64, i64> {
        if !(1..=56).contains(&f.rsi) { return Err(-22); }
        let bytes = space.data(f.rdi, f.rsi as usize).ok_or(-14i64)?;
        if !bytes.iter().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(b))
            || matches!(bytes, b"." | b"..") { return Err(-22); }
        let name = core::str::from_utf8(bytes).unwrap();
        let path = format!("{DIRECTORY}/{name}");
        let flags = f.rdx;
        if f.rax == 30 && (flags & !7 != 0 || flags & 2 != 0 && flags & 1 == 0
            || flags & 4 != 0 && flags & 2 == 0) { return Err(-22); }
        fs::volume(|vol| {
            let existing = match vol.resolve(&path) {
                Ok(id) => Some(id),
                Err(FsError::FileNotFound) => None,
                Err(e) => return Err(e),
            };
            if let Some(id) = existing {
                if vol.stat(id)?.1 { return Err(FsError::InvalidPath); }
            }
            if f.rax == 36 { return Ok(i64::from(existing.is_some())); }
            if existing.is_some_and(|id| self.handles.iter().flatten().any(|h| h.inode == id)) {
                return Ok(-16);
            }
            if f.rax == 37 {
                vol.unlink(&path)?;
                return Ok(0);
            }
            let Some(slot) = self.handles.iter().position(Option::is_none) else { return Ok(-24) };
            let inode = match existing {
                Some(_) if flags & 4 != 0 => return Ok(-17),
                Some(id) => id,
                None if flags & 2 != 0 => {
                    let parent = match vol.resolve(DIRECTORY) {
                        Ok(id) => id,
                        Err(FsError::FileNotFound) => vol.create(DIRECTORY, true)?,
                        Err(e) => return Err(e),
                    };
                    if vol.list(DIRECTORY)?.len() >= FILE_COUNT { return Err(FsError::DiskFull); }
                    vol.create_at(parent, name, false)?
                }
                None => return Err(FsError::FileNotFound),
            };
            self.handles[slot] = Some(Handle { inode, path, writable: flags & 1 != 0 });
            Ok(slot as i64)
        }).map_err(errno)
    }

    pub(super) fn call(&mut self, space: &mut Space, f: &InterruptFrame) -> Result<i64, i64> {
        if matches!(f.rax, 30 | 36 | 37) { return self.named(space, f); }
        let slot = self.handles.get_mut(f.rdi as usize).ok_or(-9i64)?;
        let handle = slot.as_ref().ok_or(-9i64)?;
        if f.rax == 31 { *slot = None; return Ok(0); }
        if matches!(f.rax, 33 | 35) && !handle.writable { return Err(-13); }
        let inode = handle.inode;
        // Explorer can rename or unlink a profile file while Browser is
        // open. Never follow a recycled inode outside the profile directory.
        let validate = |vol: &mut voryael_fs::disk::VoryaelFs<_>| {
            if vol.resolve(&handle.path)? != inode { return Err(FsError::FileNotFound); }
            Ok(())
        };
        match f.rax {
            32 | 33 => {
                let count = f.rdx as usize;
                let offset = f.r10;
                if count > 65536 { return Err(-22); }
                if !space.valid(f.rsi, count, f.rax == 32) { return Err(-14); }
                if f.rax == 32 {
                    let data = fs::volume(|vol| { validate(vol)?; vol.read_range(inode, offset, count) }).map_err(errno)?;
                    space.write(f.rsi, &data).map_err(|_| -14i64)?;
                    return Ok(data.len() as i64);
                }
                let end = offset.checked_add(f.rdx).filter(|&n| n <= FILE_LIMIT).ok_or(-28i64)?;
                if count == 0 { return Ok(0); }
                let data = space.data(f.rsi, count).ok_or(-14i64)?;
                fs::volume(|vol| {
                    validate(vol)?;
                    if vol.stat(inode)?.0 > FILE_LIMIT { return Err(FsError::DiskFull); }
                    // Voryael FS replaces an inode's extents in one journaled transaction.
                    let mut contents = vol.read(inode)?;
                    contents.resize(contents.len().max(end as usize), 0);
                    contents[offset as usize..end as usize].copy_from_slice(data);
                    vol.write(inode, &contents)
                }).map_err(errno)?;
                Ok(count as i64)
            }
            34 => fs::volume(|vol| { validate(vol)?; vol.stat(inode) }).map(|(size, _)| size as i64).map_err(errno),
            35 if f.rsi <= FILE_LIMIT =>
                fs::volume(|vol| { validate(vol)?; vol.truncate(inode, f.rsi) }).map(|()| 0).map_err(errno),
            35 => Err(-28),
            _ => Err(-38),
        }
    }
}
