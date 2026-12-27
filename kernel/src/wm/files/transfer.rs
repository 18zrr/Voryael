//! Copy or move marked entries between folders. Stop at the first error
//! and retain the remaining items.
use super::*;
use alloc::collections::VecDeque;
use voryael_storage::vfs::FileIdentity;

pub(super) struct Transfer {
    cut: bool,
    pending: VecDeque<(String, FileIdentity)>,
}
pub(super) struct Job {
    done: usize,
    destination: String,
    directory: FileIdentity,
    next: u64,
}

impl Files {
    pub(super) fn toggle_mark(&mut self) {
        let Some((name, _)) = self.entries.get(self.selected) else {
            return;
        };
        if let Some(i) = self.marked.iter().position(|n| n == name) {
            self.marked.remove(i);
        } else {
            self.marked.push(name.clone());
        }
        self.status = format!("{} marked for Copy or Cut", self.marked.len());
    }

    pub(super) fn copy_selection(&mut self, cut: bool) {
        let names = if self.marked.is_empty() {
            let Some((name, _)) = self.entries.get(self.selected) else {
                return;
            };
            core::slice::from_ref(name)
        } else {
            &self.marked
        };
        let result = volume(|fs| {
            let mut pending = VecDeque::new();
            pending
                .try_reserve_exact(names.len())
                .map_err(|_| FsError::IoError)?;
            for name in names {
                let path = format!("{}/{}", self.tab.dir, name);
                let id = fs.resolve(&path)?;
                if !cut && fs.stat(id)?.1 {
                    return Err(FsError::InvalidPath);
                }
                pending.push_back((path, fs.identity(id)?));
            }
            Ok(pending)
        });
        match result {
            Ok(pending) => {
                self.status = format!(
                    "{} ready to {} | Ctrl+V in destination",
                    pending.len(),
                    if cut { "move" } else { "copy" }
                );
                self.transfer = Some(Transfer { cut, pending });
            }
            Err(e) => {
                self.transfer = None;
                self.status = format!("Selection unavailable: {e} (only files can be copied)");
            }
        }
    }

    pub(super) fn paste_selection(&mut self) {
        if self.transfer.is_none() {
            self.status = "No entries on the file clipboard".into();
            return;
        }
        let Ok(directory) = volume(|fs| {
            let id = fs.resolve(&self.tab.dir)?;
            if !fs.stat(id)?.1 {
                return Err(FsError::InvalidPath);
            }
            fs.identity(id)
        }) else {
            self.status = "Destination unavailable".into();
            return;
        };
        self.job = Some(Job {
            done: 0,
            destination: self.tab.dir.clone(),
            directory,
            next: 0,
        });
        self.step_transfer(timer::ticks(), false);
    }

    /// One file per step. Keep source identity checks on
    /// every item; cancellation and errors leave only unfinished entries queued.
    pub(in crate::wm) fn step_transfer(&mut self, now: u64, cancel: bool) {
        let Some(job) = self.job.as_mut() else { return };
        if !cancel && now < job.next {
            return;
        }
        let Some(transfer) = self.transfer.as_ref() else {
            self.job = None;
            return;
        };
        let total = transfer.pending.len();
        let mut error = cancel.then(|| format!("Stopped after {} of {total}", job.done));
        if let Some((path, expected)) = transfer.pending.get(job.done).filter(|_| !cancel) {
            let result = volume(|fs| {
                let dir = fs.resolve(&job.destination)?;
                if fs.identity(dir)? != job.directory {
                    return Err(FsError::FileNotFound);
                }
                let id = fs.resolve(path)?;
                if fs.identity(id)? != *expected {
                    return Err(FsError::FileNotFound);
                }
                if transfer.cut {
                    return fs.move_into(path, &job.destination);
                }
                let name = path.rsplit('/').next().ok_or(FsError::InvalidPath)?;
                fs.copy_file(id, &format!("{}/{}", job.destination, name))
            });
            if let Err(e) = result {
                error = Some(format!("{} of {total} done; {path}: {e}", job.done));
            } else {
                job.done += 1;
            }
        }
        invalidate();
        if error.is_none() && job.done < total {
            job.next = now + 5;
            self.status = format!("{} of {total} transferred   /   Esc to stop", job.done);
            return;
        }
        let done = self.job.take().unwrap().done;
        let mut transfer = self.transfer.take().unwrap();
        self.tab.query.clear();
        self.refresh();
        self.status = error.unwrap_or_else(|| format!("{total} entries transferred"));
        crate::notifications::post("Explorer", &self.status);
        if done < total {
            transfer.pending.drain(..done);
            self.transfer = Some(transfer);
        } else if !transfer.cut {
            self.transfer = Some(transfer);
        }
    }

    pub(super) fn progress(&self) -> Option<(usize, usize)> {
        let total = self.transfer.as_ref()?.pending.len();
        Some((self.job.as_ref()?.done, total))
    }
}
