//! Copy or move marked entries between folders. Each completed operation is
//! one FS transaction. Stop at the first error and retain the remaining items.
use super::*;
use alloc::collections::VecDeque;

pub(super) struct Transfer {
    cut: bool,
    pending: VecDeque<(String, u32)>,
}
pub(super) struct Job {
    remaining: VecDeque<(String, u32)>,
    destination: String,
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
            for name in names {
                let path = format!("{}/{}", self.tab.dir, name);
                let id = fs.resolve(&path)?;
                if !cut && fs.stat(id)?.1 {
                    return Err(FsError::InvalidPath);
                }
                pending.push_back((path, id));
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
        let Some(transfer) = &self.transfer else {
            self.status = "No entries on the file clipboard".into();
            return;
        };
        self.job = Some(Job {
            remaining: transfer.pending.clone(),
            destination: self.tab.dir.clone(),
            next: 0,
        });
        self.step_transfer(timer::ticks(), false);
    }

    /// One filesystem transaction per step. Keep source identity checks on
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
        let mut error =
            cancel.then(|| format!("Stopped after {} of {total}", total - job.remaining.len()));
        if let Some((path, expected)) = job.remaining.front().filter(|_| !cancel) {
            let result = volume(|fs| {
                let id = fs.resolve(path)?;
                if id != *expected {
                    return Err(FsError::FileNotFound);
                }
                if transfer.cut {
                    return fs.move_into(path, &job.destination);
                }
                if fs.stat(id)?.0 > 256 * 1024 {
                    return Err(FsError::DiskFull);
                }
                let data = fs.contents(id)?;
                let name = path.rsplit('/').next().ok_or(FsError::InvalidPath)?;
                fs.create_with_data(&format!("{}/{}", job.destination, name), &data)?;
                Ok(())
            });
            if let Err(e) = result {
                error = Some(format!(
                    "{} of {total} done; {path}: {e}",
                    total - job.remaining.len()
                ));
            } else {
                job.remaining.pop_front();
            }
        }
        invalidate();
        if error.is_none() && !job.remaining.is_empty() {
            job.next = now + 5;
            self.status = format!(
                "{} of {total} transferred   /   Esc to stop",
                total - job.remaining.len()
            );
            return;
        }
        let remaining = self.job.take().unwrap().remaining;
        let mut transfer = self.transfer.take().unwrap();
        self.tab.query.clear();
        self.refresh();
        self.status = error.unwrap_or_else(|| format!("{total} entries transferred"));
        crate::notifications::post("Explorer", &self.status);
        if !remaining.is_empty() {
            transfer.pending = remaining;
            self.transfer = Some(transfer);
        } else if !transfer.cut {
            self.transfer = Some(transfer);
        }
    }

    pub(super) fn progress(&self) -> Option<(usize, usize)> {
        let total = self.transfer.as_ref()?.pending.len();
        Some((total - self.job.as_ref()?.remaining.len(), total))
    }
}
