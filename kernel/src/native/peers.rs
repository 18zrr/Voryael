//! Admission to a bounded user dispatch. All extended CPU loans in a
//! process family use the same end tick and stop at the first broker call.
use core::sync::atomic::{AtomicU64, Ordering::*};

pub(super) struct Peers {
    /// Zero selects a short dispatch. Otherwise every CPU observes the
    /// same absolute end, including CPUs arriving after a timer interrupt.
    pub(super) until: u64,
    pub(super) multiple: bool,
    state: AtomicU64,
}

impl Peers {
    const STOP: u64 = 1 << 32;
    const MISSED: u64 = 1 << 33;

    pub(super) fn new(mask: u32, until: u64) -> Self {
        debug_assert_ne!(mask, 0);
        Self { until, multiple: !mask.is_power_of_two(), state: AtomicU64::new(0) }
    }

    /// Admission and stop share a modification order. With IF clear the
    /// CPU either receives the stop IPI at IRET or sees STOP here. A short
    /// loan always gets one chance to run, even on an oversubscribed host.
    pub(super) fn enter(&self, cpu: usize, now: u64) -> bool {
        debug_assert!(cpu < 32);
        if self.until != 0 && now >= self.until {
            self.state.fetch_or(Self::MISSED, Release);
            return false;
        }
        if !self.multiple { return true; }
        let previous = self.state.fetch_or(1 << cpu, AcqRel);
        if self.until == 0 || previous & Self::STOP == 0 { return true; }
        self.leave(cpu);
        self.state.fetch_or(Self::MISSED, Release);
        false
    }

    pub(super) fn leave(&self, cpu: usize) {
        if self.multiple { self.state.fetch_and(!(1 << cpu), AcqRel); }
    }

    /// Only the first stop request needs to interrupt active CPUs.
    pub(super) fn stop(&self) -> u32 {
        let previous = self.state.fetch_or(Self::STOP, AcqRel);
        if previous & Self::STOP == 0 { previous as u32 } else { 0 }
    }

    pub(super) fn stopped(&self) -> bool { self.state.load(Acquire) & Self::STOP != 0 }

    /// Inspect only after joining all participating CPUs on the kernel root.
    /// A missed admission forces short service at the next placement.
    pub(super) fn joined(&self) -> bool {
        let state = self.state.load(Acquire);
        assert_eq!(state as u32, 0);
        state & Self::MISSED == 0
    }
}
