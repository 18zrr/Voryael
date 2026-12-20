//! Short kernel critical sections. Code also reachable from an IRQ must use
//! `with_irqs_masked` on every task-side acquisition. Never yield with a guard.

use core::hint::spin_loop;
use crate::cpu::Pin;
use core::sync::atomic::{AtomicUsize, Ordering};

/// FIFO ticket lock. Waiters poll shared cache lines with reads rather than
/// invalidating the line on every failed swap. There are fewer live waiters
/// than counter values, including when both counters wrap.
pub struct SpinLock<T> {
    next: AtomicUsize,
    serving: AtomicUsize,
    value: core::cell::UnsafeCell<T>,
}

// SAFETY: exactly one outstanding ticket can equal `serving`. Its guard
// releases all accesses before the successor acquires the same counter.
unsafe impl<T: Send> Sync for SpinLock<T> {}

impl<T> SpinLock<T> {
    /// Short critical section shared with an interrupt handler. Mask locally
    /// before acquiring; release the lock before restoring the caller's IF.
    pub fn with_irqs_masked<R>(&self, op: impl FnOnce(&mut T) -> R) -> R {
        crate::interrupt::without_interrupts(|| op(&mut self.lock()))
    }

    /// Create a new unlocked lock around `value`.
    pub const fn new(value: T) -> Self {
        SpinLock {
            next: AtomicUsize::new(0),
            serving: AtomicUsize::new(0),
            value: core::cell::UnsafeCell::new(value),
        }
    }

    /// Acquire the lock, spinning until it is available.
    pub fn lock(&self) -> SpinLockGuard<'_, T> {
        let pin = Pin::new();
        let ticket = self.next.fetch_add(1, Ordering::Relaxed);
        if self.serving.load(Ordering::Acquire) != ticket {
            #[cfg(not(test))]
            crate::diagnostics::trace::count(crate::diagnostics::trace::Counter::Contended);
            #[cfg(not(test))]
            let mut spins = 0u32;
            while self.serving.load(Ordering::Acquire) != ticket {
                #[cfg(not(test))]
                {
                    spins = spins.wrapping_add(1);
                    if spins == 1_000_000 {
                        crate::diagnostics::trace::record(crate::diagnostics::trace::Event::SlowLock,
                            ticket.wrapping_sub(self.serving.load(Ordering::Relaxed)) as u16);
                    }
                }
                spin_loop();
            }
        }
        SpinLockGuard { lock: self, _pin: pin }
    }

    /// Attempt acquisition without queuing behind an interrupted owner.
    pub fn try_lock(&self) -> Option<SpinLockGuard<'_, T>> {
        let pin = Pin::new();
        let ticket = self.serving.load(Ordering::Acquire);
        self.next.compare_exchange(ticket, ticket.wrapping_add(1),
                                   Ordering::Relaxed, Ordering::Relaxed).ok()?;
        Some(SpinLockGuard { lock: self, _pin: pin })
    }
}

/// RAII guard returned by [`SpinLock::lock`].
pub struct SpinLockGuard<'a, T> {
    lock: &'a SpinLock<T>,
    _pin: Pin,
}

impl<T> core::ops::Deref for SpinLockGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.lock.value.get() }
    }
}

impl<T> core::ops::DerefMut for SpinLockGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T> Drop for SpinLockGuard<'_, T> {
    fn drop(&mut self) {
        let ticket = self.lock.serving.load(Ordering::Relaxed);
        self.lock.serving.store(ticket.wrapping_add(1), Ordering::Release);
    }
}
