//! Halt residency is charged only on the CPU that executed HLT. The first
//! interrupt closes the interval before EOI, callbacks or a stack switch.
//! No cross-CPU TSC subtraction, clock lock, periodic AP tick or IRQ logging.
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering::*};

const REASONS: usize = 4;
const SOURCES: usize = 6;

/// Why this CPU could stop executing. Do not equate time in the desktop
/// idle task with time halted: a driver can also sleep for its interrupt.
#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum Reason {
    Idle,
    Wait,
    Device,
    Input,
}

#[derive(Clone, Copy, Default)]
struct Sample {
    elapsed: u64,
    halted: [u64; REASONS],
    wakes: [u64; SOURCES],
}

impl Sample {
    fn total(&self) -> u64 { self.halted.iter().sum() }
}

#[repr(align(64))]
struct Local {
    base: AtomicU64,
    since: AtomicU64,
    reason: AtomicUsize,
    halted: [AtomicU64; REASONS],
    wakes: [AtomicU64; SOURCES],
}

impl Local {
    const NEW: Self = Self {
        base: AtomicU64::new(0),
        since: AtomicU64::new(0),
        reason: AtomicUsize::new(REASONS),
        halted: [const { AtomicU64::new(0) }; REASONS],
        wakes: [const { AtomicU64::new(0) }; SOURCES],
    };

    // Exactly one writer, running with local interrupts masked. Atomics
    // avoid aliasing assumptions across the halt and its interrupt frame.
    fn enter(&self, reason: Reason, now: u64) {
        debug_assert_eq!(self.reason.load(Relaxed), REASONS);
        self.reason.store(reason as usize, Relaxed);
        self.since.store(now, Relaxed);
    }

    #[inline]
    fn leave(&self, vector: u64, now: impl FnOnce() -> u64) {
        let reason = self.reason.load(Relaxed);
        if reason == REASONS { return; }
        let ticks = now().saturating_sub(self.since.load(Relaxed));
        self.reason.store(REASONS, Relaxed);
        let counter = &self.halted[reason];
        counter.store(counter.load(Relaxed).saturating_add(ticks), Relaxed);
        let source = match vector {
            32 | 242 => 0,          // PIT or local timer
            240 | 243 => 1,         // work or reschedule IPI
            241 => 2,               // TLB invalidation
            33..=47 | 80..=83 => 3, // legacy or PCI device
            244 => 4,               // explicit cpustat sample
            _ => 5,                 // spurious or no ordinary IRQ
        };
        let counter = &self.wakes[source];
        counter.store(counter.load(Relaxed).saturating_add(1), Relaxed);
    }

    fn sample(&self, now: u64) -> Sample {
        debug_assert_eq!(self.reason.load(Relaxed), REASONS);
        Sample {
            elapsed: now.saturating_sub(self.base.load(Relaxed)),
            halted: self.halted.each_ref().map(|n| n.load(Relaxed)),
            wakes: self.wakes.each_ref().map(|n| n.load(Relaxed)),
        }
    }
}

/// Percentage of the local counter interval spent outside HLT. A reset
/// or backward step invalidates this interval rather than wrapping it.
pub(crate) fn busy(before: (u64, u64), after: (u64, u64)) -> Option<u8> {
    let total = after.0.checked_sub(before.0)?;
    let active = total.checked_sub(after.1.checked_sub(before.1)?)?;
    ((active as u128 * 100 + total as u128 / 2).checked_div(total as u128)?).try_into().ok()
}

local_hardware! {
    use super::*;
    use crate::{cpu, diagnostics as log, interrupt, smp, task::timestamp};

    static LOCAL: [Local; cpu::LIMIT] = [const { Local::NEW }; cpu::LIMIT];

    pub(crate) fn init(slot: usize) {
        LOCAL[slot].base.store(timestamp(), Relaxed);
    }

    /// Called only after the final readiness check with IF clear. STI's
    /// interrupt shadow spans HLT. A non-IRQ exit still closes the interval.
    pub(crate) fn halt(reason: Reason) {
        debug_assert!(!interrupt::interrupts_enabled());
        let local = &LOCAL[cpu::slot()];
        local.enter(reason, timestamp());
        // SAFETY: this stack may sleep, the IDT is live and no caller
        // requires a masked return. The IRQ itself may resume on a new stack.
        unsafe { core::arch::asm!("sti", "hlt", "cli", options(nostack)) };
        local.leave(0, timestamp);
        interrupt::enable_interrupts();
    }

    /// End the interval before the IRQ can preempt this task or AP lane.
    #[inline]
    pub(crate) fn wake(vector: u64) {
        LOCAL[cpu::slot()].leave(vector, timestamp);
    }

    /// The desktop samples just the BSP without disturbing parked workers.
    pub(crate) fn bsp() -> (u64, u64) {
        debug_assert_eq!(cpu::slot(), 0);
        let local = interrupt::without_interrupts(|| LOCAL[0].sample(timestamp()));
        (local.elapsed, local.total())
    }

    // A diagnostic request has one BSP publisher. APs capture their own
    // clocks on demand; the caller can time out without leaving a borrowed
    // pointer in flight. Late/coalesced IPIs can answer the latest request.
    #[repr(align(64))]
    struct Reply {
        generation: AtomicU64,
        elapsed: AtomicU64,
        halted: [AtomicU64; REASONS],
        wakes: [AtomicU64; SOURCES],
    }
    static REQUEST: AtomicU64 = AtomicU64::new(0);
    static REPLIES: [Reply; cpu::LIMIT] = [const { Reply {
        generation: AtomicU64::new(0),
        elapsed: AtomicU64::new(0),
        halted: [const { AtomicU64::new(0) }; REASONS],
        wakes: [const { AtomicU64::new(0) }; SOURCES],
    } }; cpu::LIMIT];

    pub(crate) fn capture() {
        let i = cpu::slot();
        let reply = &REPLIES[i];
        let generation = REQUEST.load(Acquire);
        if reply.generation.load(Relaxed) == generation { return; }
        let sample = LOCAL[i].sample(timestamp());
        reply.elapsed.store(sample.elapsed, Relaxed);
        for (c, n) in reply.halted.iter().zip(sample.halted) { c.store(n, Relaxed); }
        for (c, n) in reply.wakes.iter().zip(sample.wakes) { c.store(n, Relaxed); }
        reply.generation.store(generation, Release);
    }

    pub(crate) fn report() {
        assert!(cpu::slot() == 0 && interrupt::interrupts_enabled());
        let n = smp::online_mask().count_ones() as usize;
        let generation = REQUEST.fetch_add(1, AcqRel).wrapping_add(1);
        for cpu in &smp::CPUS[1..n] {
            smp::send(cpu.id.load(Relaxed), smp::SAMPLE);
        }
        interrupt::without_interrupts(capture);
        let ready = |r: &Reply| r.generation.load(Acquire) == generation;
        smp::wait(|| REPLIES[..n].iter().all(ready));
        log::record(format_args!("[cpu] online={n} sample={generation} units=local-TSC\n"), true);
        for (i, r) in REPLIES[..n].iter().enumerate() {
            if !ready(r) {
                log::record(format_args!("[idle] cpu={i} sample unavailable\n"), true);
                continue;
            }
            let elapsed = r.elapsed.load(Relaxed);
            let [idle, wait, device, input] = r.halted.each_ref().map(|v| v.load(Relaxed));
            let [timer, work, tlb, irq, sample, other] = r.wakes.each_ref().map(|v| v.load(Relaxed));
            let info = *smp::CPUS[i].topology.lock();
            let t = info.groups;
            let (siblings, socket) = smp::LAYOUT.masks(i);
            log::record(format_args!(
                "[idle] cpu={i} total={elapsed} idle={idle} wait={wait} device={device} input={input}\n"), true);
            log::record(format_args!(
                "[wake] cpu={i} timer={timer} work={work} tlb={tlb} device={irq} sample={sample} other={other}\n"), true);
            log::record(format_args!(
                "[topology] cpu={i} package={} core={} kind={:#x} leaf={:#x} siblings={siblings:#x} socket={socket:#x}\n",
                t.package, t.core, t.kind, info.source), true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_wake_ends_the_interval_before_preemption() {
        let local = Local::NEW;
        local.base.store(15, Relaxed);
        local.enter(Reason::Idle, 100);
        local.leave(32, || 500);
        // Timer preempted the idle stack, followed by device IRQs and
        // another task's controller wait before the first stack resumes.
        local.leave(80, || unreachable!());
        local.enter(Reason::Device, 700);
        local.leave(81, || 799);
        local.leave(0, || unreachable!());
        let s = local.sample(1015);
        assert_eq!(s.halted, [400, 0, 99, 0]);
        assert_eq!(s.wakes, [1, 0, 0, 1, 0, 0]);
        assert_eq!(busy((0, 0), (s.elapsed, s.total())), Some(50));
        for (i, vector) in [240, 241, 242, 243, 244, 255].into_iter().enumerate() {
            let now = 1100 + i as u64 * 100;
            local.enter(if i < 2 { Reason::Input } else { Reason::Wait }, now);
            local.leave(vector, || now + 50);
        }
        let end = local.sample(2015);
        assert_eq!(end.wakes, [2, 2, 1, 1, 1, 1]);
        assert_eq!(end.halted, [400, 200, 99, 100]);
        assert_eq!(busy((s.elapsed, s.total()), (end.elapsed, end.total())), Some(70));
        assert_eq!(busy((1, 0), (1, 0)), None);
        assert_eq!(busy((1, 0), (2, 2)), None);
        assert_eq!(busy((100, 0), (1, 0)), None);
        assert_eq!(busy((0, 0), (u64::MAX, u64::MAX)), Some(0));
    }
}
