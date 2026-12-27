//! A queue belongs to the device from the first configuration command,
//! even if the command times out before a queue ID comes back.
use alloc::{collections::VecDeque, vec::Vec};

pub(crate) const UNCERTAIN: &str = "Wi-Fi DMA ownership uncertain; restart required";

pub(super) const INT_SW_ERR: u32 = 1 << 25;
pub(super) const INT_HW_ERR: u32 = 1 << 29;

pub(super) fn firmware_error(causes: u32) -> bool {
    causes & (INT_SW_ERR | INT_HW_ERR) != 0 || causes & 0xffff_fff0 == 0xa5a5_a5a0
}

/// The wide legacy header uses group one for commands that also occur
/// in group zero. The top sequence bit distinguishes notifications.
pub(crate) struct Packet {
    pub cmd: u8,
    pub group: u8,
    pub seq: u16,
    pub data: Vec<u8>,
}

impl Packet {
    pub(super) fn header(cmd: u8, group: u8, seq: u16) -> Option<Self> {
        let group = if group == 1 { 0 } else { group };
        if group == 0 && cmd == wlan::mvm::REPLY_ERROR {
            return None;
        }
        Some(Self {
            cmd,
            group,
            seq,
            data: Vec::new(),
        })
    }

    fn matches(&self, group: u8, cmd: u8, sequence: Option<u16>) -> bool {
        self.cmd == cmd
            && self.group == if group == 1 { 0 } else { group }
            && match sequence {
                Some(seq) => self.seq == seq && self.seq & 0x8000 == 0,
                None => self.seq & 0x8000 != 0,
            }
    }
}

/// Only one command is outstanding. Reject ambiguous ownership before
/// releasing any DMA slot. Unrelated messages stay in original RX order.
pub(super) fn completion(
    pending: &VecDeque<Packet>,
    causes: u32,
    group: u8,
    cmd: u8,
    sequence: Option<u16>,
) -> Result<Option<usize>, ()> {
    if firmware_error(causes) {
        return Err(());
    }
    let mut matching = pending
        .iter()
        .enumerate()
        .filter(|(_, p)| p.matches(group, cmd, sequence));
    let first = matching.next().map(|(index, _)| index);
    if sequence.is_some() && matching.next().is_some() {
        return Err(());
    }
    Ok(first)
}

/// A twelve-bit scheduler SSN can wrap between two completions. A stale
/// completion from another lap of the host ring cannot release live slots.
pub(super) fn progress(read: u32, write: u32, ssn: u32) -> Option<u32> {
    let delta = ssn.wrapping_sub(read) & 0xfff;
    let used = write.wrapping_sub(read) & 0xffff;
    (delta != 0 && delta <= used).then_some((read + delta) & 0xffff)
}

/// Retry timing is independent of the lifetime of a particular firmware
/// instance. A reset during backoff cannot spend another association try.
#[derive(Default)]
pub(crate) struct Reconnect {
    due: Option<u64>,
    attempts: u8,
}

impl Reconnect {
    pub(crate) fn explicit(&mut self, now: u64) {
        self.attempts = 0;
        self.due = Some(now);
    }

    pub(crate) fn later(&mut self, now: u64) {
        if self.due.is_none() && self.attempts < 5 {
            self.due = Some(now.saturating_add(1000 << self.attempts));
            self.attempts += 1;
        }
    }

    pub(crate) fn take_due(&mut self, now: u64) -> bool {
        if self.due.is_some_and(|deadline| deadline <= now) {
            self.due = None;
            return true;
        }
        false
    }
}

pub(crate) enum Ownership<Q> {
    Stopped,
    Running(Option<Q>),
    Quarantined { _pending: Option<Q> },
}

impl<Q> Ownership<Q> {
    pub(crate) fn start(&mut self) -> bool {
        if !matches!(self, Self::Stopped) {
            return false;
        }
        *self = Self::Running(None);
        true
    }

    pub(crate) fn active(&self) -> bool {
        matches!(self, Self::Running(_))
    }
    pub(crate) fn quarantined(&self) -> bool {
        matches!(self, Self::Quarantined { .. })
    }

    pub(crate) fn check_suspend(&self, enabled: bool) -> Result<(), &'static str> {
        if self.quarantined() {
            return Err(UNCERTAIN);
        }
        if enabled || self.active() {
            return Err("turn Wi-Fi off before suspending");
        }
        Ok(())
    }

    pub(crate) fn stage(&mut self, queue: Q) -> bool {
        let Self::Running(slot @ None) = self else {
            return false;
        };
        *slot = Some(queue);
        true
    }

    pub(crate) fn accept(&mut self) -> Option<Q> {
        let Self::Running(slot) = self else {
            return None;
        };
        slot.take()
    }

    /// Attempt the PCI drain even when an engine is stuck. Once ownership
    /// is uncertain neither another reset nor a later readback can free it.
    pub(crate) fn stop(
        &mut self,
        engines: impl FnOnce() -> bool,
        drain: impl FnOnce() -> bool,
    ) -> bool {
        let Self::Running(slot) = self else {
            return !self.quarantined();
        };
        let idle = engines();
        if drain() && idle {
            *self = Self::Stopped;
            true
        } else {
            *self = Self::Quarantined {
                _pending: slot.take(),
            };
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn faults_take_precedence_over_simultaneous_replies_and_notifications() {
        let reply = || Packet::header(0x1d, 1, 0xff).unwrap();
        let mut pending = VecDeque::from([
            Packet::header(0x1d, 0, 0x80ff).unwrap(),
            Packet::header(0x1d, 2, 0xff).unwrap(),
            Packet::header(0x1d, 1, 0xfe).unwrap(),
            reply(),
        ]);
        for cause in [0xa5a5_a5a1, u32::MAX, INT_SW_ERR, INT_HW_ERR | 1] {
            assert_eq!(completion(&pending, cause, 1, 0x1d, Some(0xff)), Err(()));
            assert_eq!(completion(&pending, cause, 0, 0x1d, None), Err(()));
        }
        for group in [0, 1] {
            assert!(Packet::header(wlan::mvm::REPLY_ERROR, group, 0x8000).is_none());
            assert_eq!(completion(&pending, 0, group, 0x1d, None), Ok(Some(0)));
            assert_eq!(
                completion(&pending, 0, group, 0x1d, Some(0xff)),
                Ok(Some(3))
            );
            assert_eq!(completion(&pending, 0, group, 0x1d, Some(0)), Ok(None));
        }
        pending.push_back(reply());
        assert_eq!(completion(&pending, 0, 0, 0x1d, Some(0xff)), Err(()));
        assert_eq!(pending.len(), 5);
        assert!(Packet::header(wlan::mvm::REPLY_ERROR, 2, 42).is_some());
    }

    #[test]
    fn tx_completion_accepts_progress_only_within_the_outstanding_interval() {
        for read in [0, 0xff, 0xffe, 0xfffe] {
            let write = (read + 75) & 0xffff;
            for delta in 0..4096 {
                let expected = (1..=75).contains(&delta).then_some((read + delta) & 0xffff);
                assert_eq!(progress(read, write, (read + delta) & 0xfff), expected);
            }
        }
    }

    #[test]
    fn reconnect_survives_firmware_boot_and_explicit_switch_resets_budget() {
        let mut r = Reconnect::default();
        let mut now = 0;
        r.explicit(now);
        r.later(now); // boot following station teardown
        assert!(r.take_due(now));
        assert!(!r.take_due(now));
        for delay in [1000, 2000, 4000, 8000, 16000] {
            r.later(now);
            r.later(now + 500);
            now += delay;
            assert!(!r.take_due(now - 1));
            assert!(r.take_due(now));
        }
        r.later(now);
        assert!(!r.take_due(u64::MAX));
        r.explicit(now);
        assert!(r.take_due(now));
        r.later(now);
        assert!(r.take_due(now + 1000));
    }

    struct Queue<'a>(&'a Cell<u32>);
    impl Drop for Queue<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[test]
    fn pending_dma_survives_either_failed_fence_and_every_retry() {
        for (engine, bus) in [(false, true), (true, false), (false, false)] {
            let drops = Cell::new(0);
            let mut state = Ownership::Stopped;
            assert!(state.start() && state.stage(Queue(&drops)));
            let mut drained = false;
            assert!(!state.stop(
                || engine,
                || {
                    drained = true;
                    bus
                }
            ));
            assert!(drained && state.quarantined());
            assert_eq!(state.check_suspend(false), Err(UNCERTAIN));
            assert!(!state.start() && state.accept().is_none());
            assert!(!state.stop(|| unreachable!(), || unreachable!()));
            assert_eq!(drops.get(), 0);
        }
    }

    #[test]
    fn administrative_disable_needs_confirmed_stop_before_sleep_or_reuse() {
        let drops = Cell::new(0);
        let mut state = Ownership::Stopped;
        assert!(state.check_suspend(true).is_err()); // Enabled, including RF-kill retries.
        assert!(state.start() && !state.start() && state.check_suspend(false).is_err());
        assert!(state.stage(Queue(&drops)));
        assert!(!state.stage(Queue(&drops)));
        let assigned = state.accept().unwrap();
        assert!(state.stage(Queue(&drops)));
        assert_eq!(drops.get(), 1);
        assert!(state.stop(
            || true,
            || {
                assert_eq!(drops.get(), 1);
                true
            }
        ));
        assert_eq!(drops.get(), 2);
        drop(assigned);
        assert_eq!(drops.get(), 3);
        assert!(state.stop(|| unreachable!(), || unreachable!()));
        assert!(state.check_suspend(false).is_ok() && state.start());
    }
}
