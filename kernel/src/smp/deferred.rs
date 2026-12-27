//! Owned work independent of scoped register loans. The BSP is the only
//! publisher. Each AP owns one mailbox; only its consumer clears its bit,
//! after returning to kernel CR3 and dropping the owned task.
use crate::{cpu, interrupt, sync::SpinLock};
#[cfg(not(feature = "installed-system"))]
use alloc::boxed::Box;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::*};

static BUSY: AtomicU32 = AtomicU32::new(0);
static COMPLETED: AtomicU64 = AtomicU64::new(0);
static NEXT: [SpinLock<Option<fn(usize)>>; cpu::LIMIT] =
    [const { SpinLock::new(None) }; cpu::LIMIT];

/// One typed, statically reserved slot per AP. The dispatcher publishes
/// the matching consumer after filling the slot, so a busy bit always
/// implies one fully owned job. No allocator or raw pointers on this path.
pub(crate) struct Inbox<T>([SpinLock<Option<T>>; cpu::LIMIT]);

impl<T> Inbox<T> {
    pub(crate) const fn new() -> Self {
        Self([const { SpinLock::new(None) }; cpu::LIMIT])
    }
}

pub(crate) trait Deferred: Send + Sized + 'static {
    fn inbox() -> &'static Inbox<Self>;
    fn execute(self);
}

fn consume<T: Deferred>(index: usize) {
    let task = T::inbox().0[index].lock().take().expect("pending AP task");
    task.execute();
}

pub(super) fn busy() -> u32 { BUSY.load(Acquire) }

/// Sequence for race-free idle checks; also counts completed AP jobs.
pub(crate) fn completions() -> u64 { COMPLETED.load(Acquire) }

/// Join owned requests before boot accounting or controller teardown.
/// Only used at BSP boundaries that cannot hold a filesystem transaction.
pub(crate) fn drain() {
    assert!(interrupt::interrupts_enabled() && cpu::slot() == 0);
    while busy() != 0 {
        interrupt::disable_interrupts();
        if busy() != 0 {
            super::idle::halt(super::idle::Reason::Wait);
        } else {
            interrupt::enable_interrupts();
        }
    }
}

// The boot-only concurrency gate submits heterogeneous closures. Ordinary
// storage and process work already owns a ticket or mailbox before admission.
#[cfg(not(feature = "installed-system"))]
impl Deferred for Box<dyn FnOnce() + Send> {
    fn inbox() -> &'static Inbox<Self> {
        static SLOTS: Inbox<Box<dyn FnOnce() + Send>> = Inbox::new();
        &SLOTS
    }
    fn execute(self) { self(); }
}

#[cfg(not(feature = "installed-system"))]
pub(crate) fn submit(job: impl FnOnce() + Send + 'static) -> bool {
    let Ok(job) = crate::allocator::try_box_with((), || Ok(job)) else { return false };
    submit_io(job as Box<dyn FnOnce() + Send>)
}

/// Only processors with deep stacks may run filesystem transactions.
pub(crate) fn submit_io(job: impl Deferred) -> bool { submit_on(super::io_cpus(), job) }

/// Transfer an owned task to a processor in `allowed`. Callers that can
/// enter the filesystem must use `submit_io` to enforce stack requirements.
pub(crate) fn submit_on<T: Deferred>(allowed: u32, job: T) -> bool {
    assert_eq!(cpu::slot(), 0);
    let _pin = cpu::Pin::new();
    let free = super::available_mask() & allowed & !1;
    if free == 0 { return false; }
    let index = free.trailing_zeros() as usize;
    let bit = 1 << index;
    assert!(T::inbox().0[index].lock().replace(job).is_none());
    assert!(NEXT[index].lock().replace(consume::<T>).is_none());
    assert_eq!(BUSY.fetch_or(bit, Release) & bit, 0);
    super::wake(bit);
    true
}

pub(super) fn take() -> bool {
    let index = cpu::slot();
    let bit = 1 << index;
    if busy() & bit == 0 { return false; }
    let job = NEXT[index].lock().take().expect("published work");
    // Not preemptible into a scratch-test lane, but must be able to
    // acknowledge shootdowns and sleep for a forwarded device interrupt.
    let _pin = cpu::Pin::new();
    interrupt::enable_interrupts();
    job(index);
    interrupt::disable_interrupts();
    COMPLETED.fetch_add(1, Release);
    BUSY.fetch_and(!bit, Release);
    super::wake(1);
    true
}
