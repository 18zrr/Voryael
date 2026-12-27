//! Bounded numeric breadcrumbs. No pointers, buffers, user data or strings.
//! Each word is independently decodable, even during a nested panic. A
//! crashed writer can lose one event, never block an interrupt or a dump.
use crate::{cpu, timer};
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering::*};

const SIZE: usize = 128;
static HEAD: AtomicUsize = AtomicUsize::new(0);
static RING: [AtomicU64; SIZE] = [const { AtomicU64::new(0) }; SIZE];

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Event {
    Boot = 1,
    Online,
    Route,
    Switch,
    Fault,
    Shootdown,
    Barrier,
    Stall,
    Oom,
    SlowLock,
}

pub(crate) fn record(event: Event, value: u16) {
    let word = (timer::ticks() << 29) | (value as u64) << 13
        | (cpu::slot() as u64) << 8 | event as u64;
    RING[HEAD.fetch_add(1, Relaxed) % SIZE].store(word, Release);
}

pub(crate) fn last(count: usize, mut visit: impl FnMut(u64)) {
    let end = HEAD.load(Acquire);
    for i in end.saturating_sub(count.min(SIZE))..end {
        let word = RING[i % SIZE].load(Acquire);
        if word != 0 { visit(word); }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Counter { Irq, Fault, Switch, Remote, Contended }
#[repr(align(64))]
struct Local([AtomicU64; 5]);
static COUNTS: [Local; cpu::LIMIT] =
    [const { Local([const { AtomicU64::new(0) }; 5]) }; cpu::LIMIT];

pub(crate) fn count(which: Counter) {
    COUNTS[cpu::slot()].0[which as usize].fetch_add(1, Relaxed);
}

// Soft watchdog: no lock acquisition, forced exits or I/O on the timer stack.
static HEARTBEAT: AtomicU64 = AtomicU64::new(0);
static STALLS: AtomicU64 = AtomicU64::new(0);
pub(crate) fn progress() { HEARTBEAT.store(timer::ticks().max(1), Relaxed); }
pub(crate) fn tick(now: u64) {
    let last = HEARTBEAT.load(Relaxed);
    if last != 0 && now.saturating_sub(last) == 500 {
        STALLS.fetch_add(1, Relaxed);
        record(Event::Stall, 500);
    }
}

pub(crate) fn report() {
    crate::allocator::reclaim();
    crate::process::report();
    super::record(format_args!("[stats] heap_live={} committed={} huge_2m={}\n",
        crate::allocator::used(), crate::allocator::committed(), crate::allocator::huge_pages()), true);
    super::record(format_args!("[stats] clean_cache_bytes_reclaimed={}\n", crate::fs::reclaimed_bytes()), true);
    super::record(format_args!("[stats] peak_batch={}\n", crate::smp::peak()), true);
    let (loans, direct) = crate::smp::handoffs();
    super::record(format_args!("[stats] remote_loans={loans} without_wake_ipi={direct}\n"), true);
    let (halts, ipis) = crate::smp::join_counts();
    super::record(format_args!("[stats] join_halts={halts} completion_ipis={ipis}\n"), true);
    super::record(format_args!("[stats] ns={} ticks={} free_frames={} stalls={}\n",
        timer::monotonic(), timer::ticks(), crate::paging::available(), STALLS.load(Relaxed)), true);
    for (cpu, local) in COUNTS.iter().enumerate() {
        let [irq, faults, switches, remote, contended] =
            local.0.each_ref().map(|n| n.load(Relaxed));
        let calls = crate::cpu::syscall_count(cpu);
        if irq | calls | faults | switches | remote | contended != 0 {
            super::record(format_args!(
                "[stats] cpu={cpu} irq={irq} syscalls={calls} faults={faults} switches={switches} remote={remote} contended={contended}\n"), true);
        }
    }
    last(12, |word| {
        super::record(format_args!("[trace] tick={} cpu={} event={} value={}\n",
            word >> 29, word >> 8 & 31, word & 255, word >> 13 & 65535), false);
    });
}
