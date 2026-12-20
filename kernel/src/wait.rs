//! Intrusive-free FIFO for a bounded thread group. The owner masks local
//! interrupts from the last condition check until the thread is parked.
//! Return a ready mask; never run callbacks or reschedule inside the queue.
pub(crate) struct Waiters<const N: usize> {
    entries: [(usize, u64); N],
    len: usize,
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
