//! One bounded payload queue per ELF launch. Pending masks let the broker
//! skip empty targets without walking other threads' signals. Target 0 is
//! the process; a nonzero TID is never reused in the same launch.
use alloc::collections::VecDeque;

#[derive(Clone, Copy)]
struct Entry {
    target: u64,
    signal: u64,
    value: Option<u64>,
}

pub(super) struct Queue {
    limit: usize,
    entries: VecDeque<Entry>,
}

impl Queue {
    pub(super) fn new(limit: usize) -> Self {
        Self { limit, entries: VecDeque::new() }
    }

    pub(super) fn send(&mut self, target: u64, pending: &mut u64, signal: u64,
                       value: Option<u64>) -> Result<(), i64> {
        let bit = 1 << (signal - 1);
        // Standard signals retain the first sender and value. Ordinary
        // kill/tkill need only the bit; SIGKILL never needs quota.
        if signal < 32 && *pending & bit != 0 { return Ok(()); }
        if signal >= 32 || (signal != 9 && value.is_some()) {
            if self.entries.len() >= self.limit { return Err(-11); }
            self.entries.try_reserve(1).map_err(|_| -11i64)?;
            self.entries.push_back(Entry { target, signal, value });
        }
        *pending |= bit;
        Ok(())
    }

    /// Commit only after copying the oldest matching event successfully.
    /// Only another instance for this same target can keep the bit set.
    pub(super) fn take(&mut self, target: u64, pending: &mut u64, signal: u64,
                       copy: impl FnOnce(i32, u64) -> Result<(), i64>) -> Result<(), i64> {
        let matches = |e: &Entry| e.target == target && e.signal == signal;
        let mut found = self.entries.iter().enumerate().filter(|(_, e)| matches(e));
        let first = found.next();
        let more = found.next().is_some();
        let value = first.and_then(|(_, e)| e.value);
        let code = if value.is_some() { -1 } else if target == 0 { 0 } else { -6 };
        copy(code, value.unwrap_or(0))?;
        if let Some((index, _)) = first { self.entries.remove(index); }
        if !more { *pending &= !(1 << (signal - 1)); }
        Ok(())
    }

    pub(super) fn exit(&mut self, tid: u64) {
        self.entries.retain(|e| e.target != tid);
    }

    pub(super) fn ignore(&mut self, signal: u64) {
        self.entries.retain(|e| e.signal != signal);
    }
}
