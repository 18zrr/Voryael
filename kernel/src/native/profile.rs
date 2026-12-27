//! File broker for a launch-granted Browser profile on the account mount.
//! Deferred work owns its inputs and an exact mount lease. Kernel workers
//! never touch app mappings. Only the joined broker copies results out.
use super::{completion::{Queue, Reply}, Space};
use crate::{fs, interrupt::InterruptFrame};
use alloc::{string::String, vec::Vec};
use triomphe::Arc;
use voryael_storage::{vfs::{FileIdentity, SelectedFile}, FsError};
#[path = "mapping.rs"]
mod mapping;
pub(super) use mapping::Mapping;

const DIRECTORY: &str = "BrowserData";
const FILE_LIMIT: u64 = 256 * 1024;

struct Handle {
    file: FileIdentity,
    path: Arc<String>,
    writable: bool,
}

impl Handle {
    // The volume revalidates the path and identity for every operation.
    // A lookup token may expire while this descriptor is still open.
    fn selection(&self) -> SelectedFile<'_> {
        SelectedFile { path: &self.path, expected: self.file }
    }
}

pub(super) struct Profile {
    mount: Option<fs::AccountLease>,
    handles: Vec<Option<Handle>>,
    limit: usize,
}

enum Operation { Read(usize), Write(Vec<u8>) }

pub(super) struct Request {
    mount: fs::AccountLease,
    path: Arc<String>,
    file: FileIdentity,
    offset: u64,
    op: Operation,
}

impl Request {
    pub(super) fn execute(self) -> Result<Reply, i64> {
        self.mount.apply(|vol, _| {
            let file = SelectedFile { path: &self.path, expected: self.file };
            match self.op {
                Operation::Read(n) => vol.read_selected(file, self.offset, n).map(|(_, data)| Reply::Bytes(data)),
                Operation::Write(data) => {
                    vol.write_selected(file, self.offset, &data, FILE_LIMIT)?;
                    Ok(Reply::Written(data.len()))
                }
            }
        }).map_err(errno)
    }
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
        Self::on_mount(fs::account_lease().ok())
    }

    pub(super) fn on_mount(mount: Option<fs::AccountLease>) -> Self {
        Self {
            mount,
            handles: Vec::new(),
            limit: crate::process::limits().profile_files,
        }
    }

    fn submit(&self, queue: &mut Queue, space: &mut Space, f: &InterruptFrame) -> Result<i64, i64> {
        let handle = self.handles.get(f.rdi as usize).and_then(Option::as_ref).ok_or(-9i64)?;
        let offset = if f.rax == 90 { f.rsi } else { f.r10 };
        if f.rdx > 65536 || offset.checked_add(f.rdx).is_none() { return Err(-22); }
        queue.reserve()?;
        let count = f.rdx as usize;
        let op = if f.rax == 90 {
            Operation::Read(count)
        } else {
            if !handle.writable { return Err(-13); }
            if offset + f.rdx > FILE_LIMIT { return Err(-28); }
            Operation::Write(super::completion::snapshot(space, f.rsi, count)?)
        };
        let work = Request {
            mount: self.mount.clone().ok_or(-13i64)?, path: handle.path.clone(),
            file: handle.file, offset, op,
        };
        queue.file(f.rdi, work)
    }

    fn named(&mut self, space: &mut Space, f: &InterruptFrame) -> Result<i64, i64> {
        if !(1..=56).contains(&f.rsi) {
            return Err(-22);
        }
        let bytes = space.data(f.rdi, f.rsi as usize).ok_or(-14i64)?;
        if !bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(b))
            || matches!(bytes, b"." | b"..")
        {
            return Err(-22);
        }
        let name = core::str::from_utf8(bytes).unwrap();
        let path = crate::allocator::try_format(format_args!("{DIRECTORY}/{name}")).map_err(|_| -12i64)?;
        let path = Arc::try_new(path).map_err(|_| -12i64)?;
        let flags = f.rdx;
        if f.rax == 30
            && (flags & !7 != 0
                || flags & 2 != 0 && flags & 1 == 0
                || flags & 4 != 0 && flags & 2 == 0)
        {
            return Err(-22);
        }
        self.mount.as_ref().ok_or(-13i64)?.apply(|vol, _| {
            let existing = match vol.resolve_unique(&path) {
                Ok(id) => Some(id),
                Err(FsError::FileNotFound) => None,
                Err(e) => return Err(e),
            };
            if let Some(id) = existing {
                if vol.stat(id)?.1 {
                    return Err(FsError::InvalidPath);
                }
            }
            if f.rax == 36 {
                return Ok(i64::from(existing.is_some()));
            }
            let identity = existing.map(|id| vol.identity(id)).transpose()?;
            if identity.is_some_and(|file| self.handles.iter().flatten().any(|h| h.file == file)) {
                return Ok(-16);
            }
            if f.rax == 37 {
                vol.unlink(&path)?;
                return Ok(0);
            }
            let slot = match crate::process::vacant(&mut self.handles, self.limit) {
                Ok(i) => i,
                Err(e) => return Ok(e),
            };
            let file = match identity {
                Some(_) if flags & 4 != 0 => return Ok(-17),
                Some(id) => id,
                None if flags & 2 != 0 => {
                    match vol.resolve_unique(DIRECTORY) {
                        Ok(id) if vol.stat(id)?.1 => (),
                        Ok(_) => return Err(FsError::InvalidPath),
                        Err(FsError::FileNotFound) => {
                            vol.create_path(DIRECTORY, true)?;
                        }
                        Err(e) => return Err(e),
                    };
                    if vol.list(DIRECTORY)?.len() >= self.limit {
                        return Err(FsError::DiskFull);
                    }
                    let id = vol.create_path(&path, false)?;
                    vol.identity(id)?
                }
                None => return Err(FsError::FileNotFound),
            };
            self.handles[slot] = Some(Handle {
                file,
                path,
                writable: flags & 1 != 0,
            });
            Ok(slot as i64)
        })
        .map_err(errno)
    }

    pub(super) fn call(&mut self, queue: &mut Queue, space: &mut Space, f: &InterruptFrame) -> Result<i64, i64> {
        if matches!(f.rax, 90 | 109) { return self.submit(queue, space, f); }
        if f.rax == 114 { return self.map_file(queue, space, f); }
        if f.rax == 115 { return self.sync_file(queue, space, f.rdi); }
        if matches!(f.rax, 30 | 36 | 37) {
            return self.named(space, f);
        }
        let mount = self.mount.as_ref().ok_or(-13i64)?;
        if matches!(f.rax, 31 | 33 | 35) && queue.file_busy(f.rdi) { return Err(-16); }
        let slot = self.handles.get_mut(f.rdi as usize).ok_or(-9i64)?;
        let handle = slot.as_ref().ok_or(-9i64)?;
        if f.rax == 31 {
            if space.file_mapped(f.rdi) { return Err(-16); }
            *slot = None;
            return Ok(0);
        }
        if matches!(f.rax, 33 | 35) && !handle.writable {
            return Err(-13);
        }
        match f.rax {
            32 | 33 => {
                let count = f.rdx as usize;
                let offset = f.r10;
                if count > 65536 {
                    return Err(-22);
                }
                if !space.valid(f.rsi, count, f.rax == 32) {
                    return Err(-14);
                }
                if f.rax == 32 {
                    let (_, data) = mount.apply(|vol, _| {
                        vol.read_selected(handle.selection(), offset, count)
                    }).map_err(errno)?;
                    space.write(f.rsi, &data).map_err(|_| -14i64)?;
                    return Ok(data.len() as i64);
                }
                offset
                    .checked_add(f.rdx)
                    .filter(|&n| n <= FILE_LIMIT)
                    .ok_or(-28i64)?;
                if count == 0 {
                    return Ok(0);
                }
                let data = space.data(f.rsi, count).ok_or(-14i64)?;
                mount.apply(|vol, _| {
                    vol.write_selected(handle.selection(), offset, data, FILE_LIMIT)
                })
                .map_err(errno)?;
                Ok(count as i64)
            }
            34 => mount.apply(|vol, _| vol.selected_size(handle.selection()))
                .map(|size| size as i64).map_err(errno),
            35 if f.rsi <= FILE_LIMIT => mount.apply(|vol, _| vol.truncate_selected(handle.selection(), f.rsi))
                .map(|()| 0).map_err(errno),
            35 => Err(-28),
            _ => Err(-38),
        }
    }
}
