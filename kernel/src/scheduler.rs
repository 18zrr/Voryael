//! Bounded EEVDF-inspired run queue. Charge elapsed residency on the CPU
//! owning the queue. An AP worker queue uses equal local timer requests.
const NORMAL: u32 = 1024;
const SCALE: u64 = 1 << 26;
const REQUEST: u64 = 4096;

#[derive(Clone, Copy)]
struct Entity {
    weight: u32,
    deadline_step: u64,
    service: u64,
    slices: u64,
}

impl Entity {
    const NEW: Self = Self {
        weight: NORMAL, deadline_step: SCALE / NORMAL as u64, service: 0, slices: 0,
    };
}

/// One owner under a local interrupt mask. Slot indices are not public IDs.
pub(crate) struct Queue<const N: usize> {
    tasks: [Entity; N],
    active: u32,
    floor: u64,
    running: bool,
    since: Option<u64>,
    elapsed: u64,
}

impl<const N: usize> Queue<N> {
    pub(crate) const fn new() -> Self {
        assert!(N > 0 && N <= 32);
        Self { tasks: [Entity::NEW; N], active: 0, floor: 0, running: true,
               since: None, elapsed: 0 }
    }

    /// Retire the previous identity before a slot is reused.
    pub(crate) fn reset(&mut self, slot: usize) {
        self.active &= !(1 << slot);
        self.tasks[slot] = Entity::NEW;
    }

    /// Return the old weight on success. A zero-share class is never valid.
    pub(crate) fn weight(&mut self, slot: usize, weight: u32) -> Option<u32> {
        if !(64..=4096).contains(&weight) { return None; }
        self.tasks[slot].deadline_step = SCALE / weight as u64;
        Some(core::mem::replace(&mut self.tasks[slot].weight, weight))
    }

    pub(crate) fn slices(&self, slot: usize) -> u64 { self.tasks[slot].slices }

    pub(crate) fn resume(&mut self, now: u64) {
        self.since = Some(now);
    }

    pub(crate) fn pause(&mut self, now: u64) {
        if let Some(start) = self.since.take() {
            self.elapsed = self.elapsed.saturating_add(now.saturating_sub(start));
        }
    }

    /// Only subtract samples from the same clock. A short yield has a
    /// nonzero cost, while a VM deschedule or long pinned section cannot
    /// leave more than four nominal requests of debt. Exclude broker waits.
    pub(crate) fn pick_at(&mut self, current: usize, runnable: u32, now: u64) -> Option<usize> {
        self.pause(now);
        let cost = (core::mem::take(&mut self.elapsed) >> 12).clamp(1, REQUEST * 4);
        if runnable != 0 { self.resume(now); }
        self.select(current, runnable, cost)
    }

    pub(crate) fn pick(&mut self, current: usize, runnable: u32) -> Option<usize> {
        self.select(current, runnable, REQUEST)
    }

    /// Charge the outgoing request. An entity is eligible when its virtual
    /// service is no greater than the weighted mean of runnable service.
    /// Earliest virtual deadline wins; ties rotate away from the caller.
    fn select(&mut self, current: usize, runnable: u32, cost: u64) -> Option<usize> {
        // The last thread can block the whole group. Polling its deadline
        // after HLT is not another dispatch and must not accrue service debt.
        if self.running {
            let task = &mut self.tasks[current];
            task.service += (task.deadline_step * cost).div_ceil(REQUEST);
            task.slices = task.slices.saturating_add(1);
        }
        self.running = runnable != 0;
        let mut total = 0u64;
        let mut weight = 0u64;
        let mut minimum = u64::MAX;
        let mut mask = runnable;
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            let t = &mut self.tasks[i];
            // A sleeper may retain debt, but cannot accumulate unlimited
            // credit while absent and then starve continuously ready peers.
            if self.active & (1 << i) == 0 { t.service = t.service.max(self.floor); }
            minimum = minimum.min(t.service);
            total += t.service * t.weight as u64;
            weight += t.weight as u64;
        }
        self.active = runnable;
        if weight == 0 { return None; }
        self.floor = minimum;
        let mut best = None;
        let mut deadline = u64::MAX;
        // Rotate only the ready set. A two-thread group need not inspect
        // thirty empty slots at every voluntary handoff.
        let start = (current + 1) as u32;
        let mut candidates = runnable.rotate_right(start);
        while candidates != 0 {
            let i = ((candidates.trailing_zeros() + start) & 31) as usize;
            candidates &= candidates - 1;
            let t = self.tasks[i];
            // Compare against the mean without division. Normalization
            // below and the 32 * 4096 weight bound keep this within u64.
            if t.service * weight > total { continue; }
            let end = t.service + t.deadline_step;
            if end < deadline {
                best = Some(i);
                deadline = end;
            }
        }
        // Keep weighted sums bounded even for a machine with years of uptime.
        if minimum >= 1 << 36 {
            for t in &mut self.tasks { t.service = t.service.saturating_sub(minimum); }
            self.floor = 0;
        }
        best
    }
}
