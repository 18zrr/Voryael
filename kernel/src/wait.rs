//! Intrusive-free FIFO for a bounded thread group. The owner masks local
//! interrupts from the last condition check until the thread is parked.
//! Return a ready mask; never run callbacks or reschedule inside the queue.
pub(crate) struct Waiters<const N: usize> {
    entries: [(usize, u64); N],
    len: usize,
}

/// Native waits are indexed by stable thread slots, independent of CPU
/// masks. The stopped address-space owner performs the final value check
/// and enqueue as one operation before any waker can resume user execution.
#[derive(Default)]
pub(crate) struct Queue {
    fifo: alloc::collections::VecDeque<Entry>,
    // Allocated only for vector waits, indexed by the local thread slot.
    // Native family tokens can include a PID and never index this array.
    armed: alloc::vec::Vec<bool>,
}

#[derive(Clone, Copy)]
struct Entry {
    slot: usize,
    key: Key,
    index: Option<u8>,
}

pub(crate) const MAX_VECTOR: usize = 128;

/// Wakes match the word. Revocation follows the particular virtual
/// address the waiter used, even if another mapping names that word.
#[derive(Clone, Copy)]
pub(crate) struct Key {
    pub(crate) word: u64,
    pub(crate) address: u64,
}

impl From<u64> for Key {
    fn from(address: u64) -> Self { Self { word: address, address } }
}

/// Decode FUTEX_WAKE_OP. Both immediates are signed 12-bit values. The
/// comparison is signed and uses the word before the wrapping operation.
#[cfg(any(test, feature = "native-run"))]
pub(crate) fn wake_op(old: u32, op: u32) -> Result<(u32, bool), i64> {
    let arg = ((op << 8) as i32 >> 20) as u32;
    let rhs = (op << 20) as i32 >> 20;
    let arg = if op >> 31 == 0 { arg } else {
        1u32.checked_shl(arg).ok_or(-22i64)?
    };
    let new = match (op >> 28) & 7 {
        0 => arg,
        1 => old.wrapping_add(arg),
        2 => old | arg,
        3 => old & !arg,
        4 => old ^ arg,
        _ => return Err(-38),
    };
    let lhs = old as i32;
    let matched = match (op >> 24) & 15 {
        0 => lhs == rhs,
        1 => lhs != rhs,
        2 => lhs < rhs,
        3 => lhs <= rhs,
        4 => lhs > rhs,
        5 => lhs >= rhs,
        _ => return Err(-38),
    };
    Ok((new, matched))
}

impl Queue {
    pub(crate) fn park(&mut self, slot: usize, key: impl Into<Key>) -> Result<(), i64> {
        let key = key.into();
        assert!(key.word != 0);
        debug_assert!(!self.fifo.iter().any(|e| e.slot == slot));
        self.fifo.try_reserve(1).map_err(|_| -12i64)?;
        self.fifo.push_back(Entry { slot, key, index: None });
        Ok(())
    }

    /// Validate every word with the address space stopped. Reserve the
    /// whole vector up front; a bad final element leaves no subscriptions.
    pub(crate) fn park_vector(&mut self, slot: usize, count: usize,
                             mut read: impl FnMut(usize) -> Result<Key, i64>) -> Result<(), i64> {
        if !(1..=MAX_VECTOR).contains(&count) { return Err(-22); }
        debug_assert!(!self.fifo.iter().any(|e| e.slot == slot));
        if slot >= self.armed.len() {
            let len = slot.checked_add(1).ok_or(-12i64)?;
            self.armed.try_reserve(len - self.armed.len()).map_err(|_| -12i64)?;
            self.armed.resize(len, false);
        }
        self.fifo.try_reserve(count).map_err(|_| -12i64)?;
        let start = self.fifo.len();
        for i in 0..count {
            let key = match read(i) {
                Ok(key) => key,
                Err(e) => { self.fifo.truncate(start); return Err(e); }
            };
            self.fifo.push_back(Entry { slot, key, index: Some(i as u8) });
        }
        self.armed[slot] = true;
        Ok(())
    }

    pub(crate) fn remove(&mut self, slot: usize) {
        if let Some(flag) = self.armed.get_mut(slot) { *flag = false; }
        self.fifo.retain(|e| e.slot != slot);
    }

    /// Retire a batch of expired, interrupted or exited waiters in one
    /// pass. The owner supplies a stable liveness decision for each slot.
    pub(crate) fn retain(&mut self, mut live: impl FnMut(usize) -> bool) {
        self.fifo.retain(|e| {
            if e.index.is_none() { return live(e.slot); }
            let flag = &mut self.armed[e.slot];
            if *flag && !live(e.slot) { *flag = false; }
            *flag
        });
    }

    /// Cancel waits tied to a revoked user mapping before its addresses
    /// can identify a different object. Preserve FIFO order for survivors.
    pub(crate) fn revoke(&mut self, start: u64, end: u64, mut cancel: impl FnMut(usize)) {
        self.complete(usize::MAX, |e| {
            if !(start..end).contains(&e.key.address) { return false; }
            cancel(e.slot);
            true
        });
    }

    pub(crate) fn wake(&mut self, key: u64, max: usize, mut ready: impl FnMut(usize)) -> usize {
        if max == 0 || self.fifo.is_empty() { return 0; }
        // Avoid visiting the tail after satisfying a single wake. VecDeque
        // shifts the shorter side when the first matching waiter isn't first.
        if max == 1 && self.armed.is_empty() {
            let item = if self.fifo[0].key.word == key {
                self.fifo.pop_front()
            } else {
                self.fifo.iter().position(|e| e.key.word == key).and_then(|i| self.fifo.remove(i))
            };
            let Some(e) = item else { return 0 };
            ready(e.slot);
            return 1;
        }
        self.wake_matching(key, max, |slot, _| { ready(slot); true })
    }

    /// FUTEX_WAKE_BITSET leaves nonmatching waiters at their original
    /// position. Only a successful transfer consumes the caller's budget.
    pub(crate) fn wake_matching(&mut self, key: u64, max: usize,
                               mut ready: impl FnMut(usize, u8) -> bool) -> usize {
        self.complete(max, |e| e.key.word == key && ready(e.slot, e.index.unwrap_or(0)))
    }

    /// A vector consumes one wake even when two aliases match. Disable
    /// siblings immediately, then sweep earlier entries once, without
    /// allocating on wake or doing one queue traversal per sibling.
    fn complete(&mut self, max: usize, mut ready: impl FnMut(&Entry) -> bool) -> usize {
        if max == 0 { return 0; }
        if max == 1 {
            let Some(i) = self.fifo.iter().position(ready) else { return 0 };
            // A scalar wake must stay cheap even after a vector timed out
            // or when other slots are still waiting on unrelated vectors.
            let e = self.fifo[i];
            if e.index.is_some() { self.remove(e.slot); } else { self.fifo.remove(i); }
            return 1;
        }
        let mut n = 0;
        let mut sweep = false;
        self.fifo.retain(|e| {
            if e.index.is_some() && !self.armed[e.slot] { return false; }
            if n == max || !ready(e) { return true; }
            if e.index.is_some() {
                self.armed[e.slot] = false;
                sweep = true;
            }
            n += 1;
            false
        });
        if sweep { self.fifo.retain(|e| e.index.is_none() || self.armed[e.slot]); }
        n
    }

    /// Wake a prefix, then move the next sleepers behind all existing
    /// destination waiters. The owner has stopped every thread in the VM.
    /// Reserve scratch before waking anyone, even for an unbounded request.
    pub(crate) fn requeue(&mut self, from: u64, to: impl Into<Key>, wake: usize, count: usize,
                          mut ready: impl FnMut(usize, u8)) -> Result<usize, i64> {
        let to = to.into();
        if from == to.word || to.word == 0 { return Err(-22); }
        if count == 0 {
            return Ok(self.wake_matching(from, wake, |slot, index| { ready(slot, index); true }));
        }
        if count == 1 {
            let n = self.wake_matching(from, wake, |slot, index| { ready(slot, index); true });
            let Some(i) = self.fifo.iter().position(|e| e.key.word == from) else { return Ok(n) };
            // Removing the original always makes room for its replacement.
            let entry = self.fifo.remove(i).unwrap();
            self.fifo.push_back(Entry { key: to, ..entry });
            return Ok(n + 1);
        }
        let matches = self.fifo.iter().filter(|e| e.key.word == from).count();
        let move_count = matches.saturating_sub(wake).min(count);
        let mut moved = alloc::vec::Vec::new();
        moved.try_reserve_exact(move_count).map_err(|_| -12i64)?;
        let woken = self.wake_matching(from, wake, |slot, index| { ready(slot, index); true });
        if move_count == 0 { return Ok(woken); }
        // Waking a vector may have removed additional matches. Retain the
        // original vector index and update only the moved word's identity.
        self.fifo.retain(|e| {
            if e.key.word != from || moved.len() == move_count { return true; }
            moved.push(Entry { key: to, ..*e });
            false
        });
        let total = woken + moved.len();
        for entry in moved { self.fifo.push_back(entry); }
        Ok(total)
    }
}

impl<const N: usize> Waiters<N> {
    pub(crate) const fn new() -> Self {
        assert!(N > 0 && N <= 32);
        Self { entries: [(0, 0); N], len: 0 }
    }

    pub(crate) fn park(&mut self, slot: usize, key: u64) {
        assert!(slot < N && key != 0);
        self.remove(slot);
        self.entries[self.len] = (slot, key);
        self.len += 1;
    }

    pub(crate) fn remove(&mut self, slot: usize) {
        if let Some(i) = self.entries[..self.len].iter().position(|&(s, _)| s == slot) {
            self.entries.copy_within(i + 1..self.len, i);
            self.len -= 1;
        }
    }

    pub(crate) fn wake(&mut self, key: u64, mut limit: usize) -> u32 {
        let mut keep = 0;
        let mut ready = 0;
        for i in 0..self.len {
            let (slot, waiting) = self.entries[i];
            if limit != 0 && waiting == key {
                ready |= 1 << slot;
                limit -= 1;
            } else {
                self.entries[keep] = (slot, waiting);
                keep += 1;
            }
        }
        self.len = keep;
        ready
    }
}
