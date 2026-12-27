//! Keep the ABI tick and input cadence independent of high-resolution time.

use core::sync::atomic::{AtomicU64, Ordering};

use crate::io::outb;

const PIT_CHANNEL0: u16 = 0x40;
const PIT_COMMAND: u16 = 0x43;
const DIVISOR: u16 = 11_932; // nearest integer to 1_193_182 Hz / 100 Hz

#[export_name = "voryael_pit_ticks"]
static TICKS: AtomicU64 = AtomicU64::new(0);
static STEP: AtomicU64 = AtomicU64::new(1);
static LAST_NS: AtomicU64 = AtomicU64::new(0);
static CLOCK: crate::sync::SpinLock<Option<Clock>> = crate::sync::SpinLock::new(None);
static UNIX_BASE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct Clock {
    counter: usize, // 0 for invariant TSC
    start: u64,
    epoch: u64,
    numerator: u64,
    denominator: u64,
}

fn sample(counter: usize) -> u64 {
    // ACPI grants a page containing the naturally aligned HPET main counter.
    // It is mapped permanently as supervisor-only uncached memory.
    unsafe {
        if counter != 0 { return (counter as *const u64).read_volatile(); }
        core::arch::x86_64::_mm_lfence();
        core::arch::x86_64::_rdtsc()
    }
}

fn tsc() -> Option<(usize, u64, u64)> {
    use core::arch::x86_64::__cpuid;
    if __cpuid(0).eax < 0x15 || __cpuid(0x80000000).eax < 0x80000007
        || __cpuid(0x80000007).edx & 256 == 0 { return None; }
    let ratio = __cpuid(0x15);
    let hz = (ratio.ecx as u64 * ratio.ebx as u64).checked_div(ratio.eax as u64)?;
    (1_000_000..=20_000_000_000).contains(&hz).then_some((0, 1_000_000_000, hz))
}

fn hpet(table: &[u8]) -> Option<(usize, u64, u64)> {
    if table.len() < 56 || table[40] != 0 || table[42] != 0 { return None; }
    let base = u64::from_le_bytes(table[44..52].try_into().ok()?);
    let bar = unsafe { crate::pci::device::map(crate::pci::aperture::Owner::Hpet, base, 4096) }.ok()?;
    let period = bar.get(4);
    if bar.get(0) & (1 << 13) == 0 || !(1_000..=100_000_000).contains(&period)
        || bar.get(0x10) & 2 != 0 { return None; }
    // Do not change routing, comparator settings or the running counter.
    if bar.get(0x10) & 1 == 0 {
        let comparators = 1 + ((bar.get(0) >> 8) & 31) as usize;
        if (0..comparators).any(|i| bar.get(0x100 + i * 32) & 4 != 0) { return None; }
        bar.put(0x10, bar.get(0x10) | 1);
    }
    let addr = bar.base() + 0xf0;
    let start = sample(addr);
    (0..4096).any(|_| sample(addr) != start).then_some((addr, period.into(), 1_000_000))
}

pub(crate) fn discover(table: Option<&[u8]>) {
    let source = tsc().or_else(|| table.and_then(hpet));
    if let Some((counter, numerator, denominator)) = source {
        let epoch = ticks() * 10_000_000;
        *CLOCK.lock() = Some(Clock { counter, numerator, denominator, start: sample(counter), epoch });
    }
    if let Some(seconds) = crate::rtc::unix_seconds() {
        UNIX_BASE.store((seconds * 1_000_000_000).saturating_sub(monotonic()), Ordering::Release);
    }
    crate::diagnostics::serial_puts(match source {
        Some((0, ..)) => "[clock] invariant TSC\n",
        Some(_) => "[clock] HPET 64-bit\n",
        None => "[clock] PIT 100 Hz\n",
    });
}

pub(crate) fn monotonic() -> u64 {
    let clock = *CLOCK.lock();
    let ns = if let Some(c) = clock {
        let delta = sample(c.counter).saturating_sub(c.start) as u128;
        c.epoch.saturating_add((delta * c.numerator as u128 / c.denominator as u128)
            .min(u64::MAX as u128) as u64)
    } else { ticks().saturating_mul(10_000_000) };
    LAST_NS.fetch_max(ns, Ordering::Relaxed).max(ns)
}

/// Fixed wall-clock origin in nanoseconds. Translate absolute deadlines
/// against this origin without sampling a running clock a second time.
pub(crate) fn unix_base() -> Result<u64, i64> {
    let base = UNIX_BASE.load(Ordering::Acquire);
    if base == 0 { Err(-5) } else { Ok(base) }
}

pub(crate) fn time(clock: u64, resolution: bool) -> Result<u64, i64> {
    if !matches!(clock, 0 | 1 | 4 | 5 | 6 | 7) { return Err(-22); }
    let wall = matches!(clock, 0 | 5);
    let coarse = matches!(clock, 5 | 6);
    if resolution {
        return Ok(if coarse { 10_000_000 } else {
            CLOCK.lock().map_or(10_000_000, |c| c.numerator.div_ceil(c.denominator))
        });
    }
    let base = if wall { unix_base()? } else { 0 };
    let ns = monotonic();
    let ns = if coarse { ns / 10_000_000 * 10_000_000 } else { ns };
    Ok(base.saturating_add(ns))
}

/// A rate generator produces a single one-clock pulse per period. Avoid
/// square-wave half-period reassertions on emulated IOAPIC edge inputs.
pub fn init() {
    program(DIVISOR);
}

fn program(divisor: u16) {
    unsafe {
        outb(PIT_COMMAND, 0x34); // channel 0, low/high byte, mode 2, binary
        outb(PIT_CHANNEL0, divisor as u8);
        outb(PIT_CHANNEL0, (divisor >> 8) as u8);
    }
}

/// Only at the BSP's joined suspend boundary. Preserve 10 ms ABI units
/// while reducing periodic wakeups from 100 to 20 Hz. The PIT's 16-bit
/// reload and polled USB/ACPI wake sources limit the maximum interval.
pub(crate) fn standby(on: bool) -> u64 {
    let step = if on { 5 } else { 1 };
    crate::interrupt::without_interrupts(|| {
        program(DIVISOR * step);
        STEP.store(step.into(), Ordering::Relaxed);
        ticks()
    })
}

/// Timer IRQ handler: advance the tick counter.
pub fn tick() {
    let step = STEP.load(Ordering::Relaxed);
    let now = TICKS.fetch_add(step, Ordering::Relaxed).wrapping_add(step);
    crate::pci::device::timeout_tick();
    crate::diagnostics::trace::tick(now);
}

/// Number of timer ticks since boot.
pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}
