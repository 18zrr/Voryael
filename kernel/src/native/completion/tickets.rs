//! Allocate ticket state before publishing an ID to the process.
use crate::sync::SpinLock;
use alloc::vec::Vec;
use triomphe::Arc;

#[derive(PartialEq)]
pub(super) enum Source {
    File(u64),
    Socket(u64),
}

pub(super) struct Ticket<T> {
    pub id: u64,
    pub source: Source,
    pub state: Arc<SpinLock<T>>,
}

pub(super) struct Tickets<T> {
    pub entries: Vec<Ticket<T>>,
    next: u64,
    limit: usize,
}

impl<T> Tickets<T> {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            entries: Vec::new(),
            next: 1,
            limit,
        }
    }

    /// Also used before copying any potentially large input buffer.
    pub(super) fn reserve(&mut self) -> Result<(), i64> {
        if self.entries.len() >= self.limit {
            return Err(-11);
        }
        if self.next > i64::MAX as u64 {
            return Err(-75);
        }
        self.entries.try_reserve(1).map_err(|_| -12)
    }

    pub(super) fn push(&mut self, source: Source, state: T) -> Result<i64, i64> {
        self.reserve()?;
        let state = Arc::try_new(SpinLock::new(state)).map_err(|_| -12i64)?;
        let id = self.next;
        self.entries.push(Ticket { id, source, state });
        self.next += 1;
        Ok(id as i64)
    }
}
