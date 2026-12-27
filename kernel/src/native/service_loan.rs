//! One owned user root per in-flight service. The BSP keeps the lease,
//! endpoints and grants. Only the AP that claims Pending may enter CPL3.
use super::Service;
use crate::{smp, sync::SpinLock, task};
use alloc::boxed::Box;
use core::sync::atomic::{AtomicUsize, Ordering};
use triomphe::Arc;

// An AP can finish and send its IPI before the broker goes idle. Recheck
// the count with interrupts masked before halting.
static RETURNED: AtomicUsize = AtomicUsize::new(0);

enum Transit {
    Empty,
    Pending(Box<Service>),
    Returned(Box<Service>, u64),
}

struct Slice(Arc<SpinLock<Transit>>);

impl smp::Deferred for Slice {
    fn inbox() -> &'static smp::Inbox<Self> {
        static SLOTS: smp::Inbox<Slice> = smp::Inbox::new();
        &SLOTS
    }

    fn execute(self) {
        let Transit::Pending(mut root) = core::mem::replace(&mut *self.0.lock(), Transit::Empty)
            else { unreachable!() };
        let status = root.slice();
        // slice has restored the worker CR3 and stopped its local timer.
        let mut slot = self.0.lock();
        assert!(matches!(*slot, Transit::Empty));
        *slot = Transit::Returned(root, status);
        RETURNED.fetch_add(1, Ordering::Release);
    }
}

pub(super) struct Mailbox {
    slot: Arc<SpinLock<Transit>>,
    // BSP-only. Some from publication through collection, even when the AP
    // has finished and is already available for another request.
    cpu: Option<usize>,
}

impl Mailbox {
    pub(super) fn new() -> Option<Self> {
        Some(Self { slot: Arc::try_new(SpinLock::new(Transit::Empty)).ok()?, cpu: None })
    }

    pub(super) fn returned() -> bool { RETURNED.load(Ordering::Acquire) != 0 }

    pub(super) fn submit(&mut self, cpu: usize, root: &mut Option<Box<Service>>) -> bool {
        assert!(self.cpu.is_none() && cpu != 0);
        *self.slot.lock() = Transit::Pending(root.take().unwrap());
        if smp::submit_on(1 << cpu, Slice(self.slot.clone())) {
            self.cpu = Some(cpu);
            return true;
        }
        let Transit::Pending(service) = core::mem::replace(&mut *self.slot.lock(), Transit::Empty)
            else { unreachable!() };
        *root = Some(service);
        false
    }

    pub(super) fn collect(&mut self) -> Option<(Box<Service>, u64)> {
        self.cpu?;
        let mut slot = self.slot.lock();
        if !matches!(*slot, Transit::Returned(..)) { return None; }
        let Transit::Returned(root, status) = core::mem::replace(&mut *slot, Transit::Empty)
            else { unreachable!() };
        assert_ne!(RETURNED.fetch_sub(1, Ordering::AcqRel), 0);
        self.cpu = None;
        Some((root, status))
    }

    pub(super) fn wait(&self) {
        if self.cpu.is_none() { return; }
        while !matches!(*self.slot.lock(), Transit::Returned(..)) {
            task::idle_until_event(|| {
                self.slot.try_lock().is_some_and(|s| matches!(*s, Transit::Returned(..)))
            });
        }
    }

    /// Cancel only this root. An IPI racing with entry or completion can
    /// arrive on kernel CR3; in that case the one-shot quantum still bounds
    /// execution. Never handle a discarded syscall in the broker.
    pub(super) fn cancel(&mut self) -> Option<Box<Service>> {
        let cpu = self.cpu?;
        if let Some((root, _)) = self.collect() { return Some(root); }
        smp::reschedule(1 << cpu);
        self.wait();
        Some(self.collect().unwrap().0)
    }
}

impl Drop for Mailbox {
    fn drop(&mut self) {
        // Includes parent exit, launch failure and the pair deadline.
        drop(self.cancel());
    }
}
