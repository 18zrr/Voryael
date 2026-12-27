//! Per-sender shootdowns. Each pinned issuer owns one range until every
//! requested CPU acknowledges it. A target drains a bitmap because the APIC
//! may coalesce multiple deliveries of the same interrupt vector.
use super::{invalidate_local, send, wait, CPUS, FLUSH, LIMIT};
use crate::{cpu, diagnostics as log, interrupt};
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};

#[repr(align(64))]
struct Range {
    first: AtomicUsize,
    pages: AtomicUsize,
    awaiting: AtomicU32,
}

#[repr(align(64))]
struct Pending(AtomicU32);

static REQUESTS: [Range; LIMIT] = [const { Range {
    first: AtomicUsize::new(0),
    pages: AtomicUsize::new(0),
    awaiting: AtomicU32::new(0),
} }; LIMIT];
static PENDING: [Pending; LIMIT] = [const { Pending(AtomicU32::new(0)) }; LIMIT];

pub(super) fn receive() {
    let target = cpu::slot();
    let mut pending = PENDING[target].0.swap(0, Acquire);
    while pending != 0 {
        let sender = pending.trailing_zeros() as usize;
        pending &= pending - 1;
        let range = &REQUESTS[sender];
        invalidate_local(range.first.load(Relaxed), range.pages.load(Relaxed));
        CPUS[target].flushed.fetch_add(1, Relaxed);
        // The issuer can recycle the range and the backing immediately
        // after acquiring the last acknowledgement. No further reads here.
        range.awaiting.fetch_and(!(1 << target), Release);
    }
}

/// Publish PTE writes to the selected CPUs. The caller must own the changed
/// mappings and retain removed pages until return. No IRQ path may submit.
pub(super) fn invalidate(first: usize, pages: usize, targets: u32) {
    assert!(interrupt::interrupts_enabled());
    assert!(first.is_multiple_of(4096) && pages != 0);
    assert!(pages.checked_mul(4096).and_then(|n| first.checked_add(n - 1)).is_some());
    let _pin = cpu::Pin::new();
    let slot = cpu::slot();
    let mut others = targets & super::online_mask() & !(1 << slot);
    log::trace::record(log::trace::Event::Shootdown, pages.min(65535) as u16);
    let range = &REQUESTS[slot];
    assert_eq!(range.awaiting.load(Relaxed), 0);
    range.first.store(first, Relaxed);
    range.pages.store(pages, Relaxed);
    range.awaiting.store(others, Relaxed);
    while others != 0 {
        let target = others.trailing_zeros() as usize;
        others &= others - 1;
        if PENDING[target].0.fetch_or(1 << slot, Release) == 0 {
            send(CPUS[target].id.load(Relaxed), FLUSH);
        }
    }
    invalidate_local(first, pages);
    if !wait(|| range.awaiting.load(Acquire) == 0) {
        panic!("TLB shootdown timeout");
    }
}
