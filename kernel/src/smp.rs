//! Limine AP startup, preemptible workers and scoped address-space handoff.
use crate::{acpi::madt, diagnostics as log, interrupt, limine, paging::Frame, timer};
use core::{
    arch::asm,
    hint::spin_loop,
    ptr,
    sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*},
};
mod window;
// `cargo check --all-targets` also type-checks this entire kernel with
// cfg(test). Only the separate algorithm harness omits privileged entries.
macro_rules! local_hardware {
    ($($binding:item)*) => {
        mod hardware { $($binding)* }
        pub(crate) use hardware::*;
    };
}
pub(crate) mod idle;
pub(crate) mod topology;
pub(crate) mod frequency;
mod work;
mod shootdown;
#[cfg(feature = "native-run")]
mod deferred;
#[cfg(feature = "native-run")]
pub(crate) use deferred::{completions, drain, submit_io, submit_on, Deferred, Inbox};
#[cfg(all(feature = "native-run", not(feature = "installed-system")))]
pub(crate) use deferred::submit as defer;
#[cfg(feature = "native-run")]
pub(crate) use window::io_cpus;
#[cfg(feature = "native-run")]
pub(crate) use work::quantum;
pub(crate) use work::{exercise_joins, join_counts, on_cpus};
#[cfg(any(feature = "native-run", feature = "installer-media"))]
pub(crate) use work::scoped;
pub(crate) use work::peak;

const LIMIT: usize = crate::cpu::LIMIT;
const ITERATIONS: usize = 256;
const WAKE: u32 = 240;
const FLUSH: u32 = 241;
const TIMER: u32 = 242;
const RESCHEDULE: u32 = 243;
const SAMPLE: u32 = 244;

#[repr(align(64))]
struct Cpu {
    queue: crate::sync::SpinLock<crate::scheduler::Queue<2>>,
    topology: crate::sync::SpinLock<topology::Description>,
    id: AtomicU32,
    online: AtomicBool,
    current: AtomicUsize,
    rsp: [AtomicU64; 2],
    started: [AtomicUsize; 2],
    done: [AtomicUsize; 2],
    count: [AtomicUsize; 2],
    switches: AtomicUsize,
    flushed: AtomicUsize,
}

static CPUS: [Cpu; LIMIT] = [const {
    Cpu {
        queue: crate::sync::SpinLock::new(crate::scheduler::Queue::new()),
        topology: crate::sync::SpinLock::new(topology::Description::unknown(0)),
        id: AtomicU32::new(u32::MAX),
        online: AtomicBool::new(false),
        current: AtomicUsize::new(0),
        rsp: [const { AtomicU64::new(0) }; 2],
        started: [const { AtomicUsize::new(0) }; 2],
        done: [const { AtomicUsize::new(0) }; 2],
        count: [const { AtomicUsize::new(0) }; 2],
        switches: AtomicUsize::new(0),
        flushed: AtomicUsize::new(0),
    }
}; LIMIT];
static X2: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
// Logical slots are assigned densely at boot, with no CPU hotplug. Publish
// the complete set once instead of reading every AP's busy cache line on
// each broker handoff. The fallback always has CPU zero.
static ONLINE: AtomicU32 = AtomicU32::new(1);
pub(crate) static LAYOUT: crate::scheduler::Layout = crate::scheduler::Layout::new();
static ROUND: AtomicUsize = AtomicUsize::new(0);

#[repr(C)]
struct Processor {
    uid: u32,
    apic: u32,
    reserved: u64,
    entry: AtomicU64,
    argument: u64,
}
#[repr(C)]
struct Response {
    revision: u64,
    flags: u32,
    bsp: u32,
    count: u64,
    list: *const *mut Processor,
}
extern "C" {
    static limine_mp_request: [u64; 7];
    fn worker_entry();
}

unsafe fn read_msr(reg: u32) -> u64 {
    let (lo, hi): (u32, u32);
    asm!("rdmsr", in("ecx") reg, out("eax") lo, out("edx") hi);
    u64::from(lo) | (u64::from(hi) << 32)
}
unsafe fn write_msr(reg: u32, value: u64) {
    asm!("wrmsr", in("ecx") reg, in("eax") value as u32, in("edx") (value >> 32) as u32);
}
fn read(offset: usize) -> u32 {
    unsafe {
        if X2.load(Relaxed) {
            read_msr(0x800 + offset as u32 / 16) as u32
        } else {
            ptr::read_volatile((window::APIC + offset) as *const u32)
        }
    }
}
fn write(offset: usize, value: u32) {
    unsafe {
        if X2.load(Relaxed) {
            write_msr(0x800 + offset as u32 / 16, value.into());
        } else {
            ptr::write_volatile((window::APIC + offset) as *mut u32, value);
        }
    }
}
fn local_id() -> u32 {
    let id = read(0x20);
    if X2.load(Relaxed) {
        id
    } else {
        id >> 24
    }
}

fn identify(slot: usize) {
    *CPUS[slot].topology.lock() = topology::local(local_id());
}
fn startup_slot() -> usize {
    let id = local_id();
    CPUS.iter()
        .position(|c| c.id.load(Acquire) == id)
        .expect("unknown worker APIC ID")
}

pub(crate) fn message_destination() -> Option<u8> {
    if !READY.load(Acquire) || read(0xf0) & 0x100 == 0 { return None; }
    CPUS[0].id.load(Relaxed).try_into().ok()
}

pub(crate) fn device_eoi() { write(0xb0,0); }
fn wait(predicate: impl Fn() -> bool) -> bool {
    let start = timer::ticks();
    while !predicate() {
        if timer::ticks().wrapping_sub(start) > 300 {
            return false;
        }
        spin_loop();
    }
    true
}
fn send(id: u32, vector: u32) {
    if X2.load(Relaxed) {
        unsafe { write_msr(0x830, u64::from(id) << 32 | u64::from(vector)) }
    } else {
        // Keep both the idle check and the two command halves indivisible.
        // IRQ-side wakeups cannot depend on another local PIT interrupt.
        interrupt::without_interrupts(|| {
            if !(0..1_000_000).any(|_| {
                if read(0x300) & (1 << 12) == 0 { return true; }
                spin_loop();
                false
            }) { panic!("IPI delivery timeout"); }
            write(0x310, id << 24);
            write(0x300, vector);
        });
    }
}

/// Notify halted CPUs. WAKE carries no payload: the owner always rechecks
/// the queue under its own synchronization, including on spurious wakeups.
pub(crate) fn wake(mask: u32) {
    let mut targets = mask & online_mask() & !(1 << crate::cpu::slot());
    while targets != 0 {
        let cpu = targets.trailing_zeros() as usize;
        targets &= targets - 1;
        send(CPUS[cpu].id.load(Relaxed), WAKE);
    }
}

/// Interrupt remote user slices at a scheduling boundary. The receiver
/// acknowledges even a late IPI that arrives back on the kernel root.
#[cfg(feature = "native-run")]
pub(crate) fn reschedule(mask: u32) {
    let mut targets = mask & online_mask() & !(1 << crate::cpu::slot());
    while targets != 0 {
        let cpu = targets.trailing_zeros() as usize;
        targets &= targets - 1;
        send(CPUS[cpu].id.load(Relaxed), RESCHEDULE);
    }
}

pub fn init(mode: limine::BootMode) {
    if mode != limine::BootMode::Normal
        || limine::cmdline()
            .split_ascii_whitespace()
            .any(|a| a == "nosmp")
    {
        return;
    }
    let response = unsafe { (limine_mp_request[5] as *const Response).as_ref() };
    let (Some(mp), Some(topology)) = (response, *madt::TOPOLOGY.lock()) else {
        return;
    };
    if mp.list.is_null() || !(1..=madt::LIMIT as u64).contains(&mp.count) {
        return;
    }
    let base = unsafe { read_msr(0x1b) };
    if base & 0x800 == 0
        || base & 0x000f_ffff_ffff_f000 != topology.base
        || (base & 0x400 != 0) != (mp.flags & 1 != 0)
        || !window::init(topology.base, mp.count as usize)
    {
        return;
    }
    X2.store(mp.flags & 1 != 0, Relaxed);
    if local_id() != mp.bsp
        || !(0..mp.count as usize).any(|i| unsafe {
            (*mp.list.add(i))
                .as_ref()
                .is_some_and(|p| p.apic == mp.bsp && topology.contains(p.uid, p.apic))
        })
    {
        return;
    }
    log::serial_puts(if mp.flags & 1 != 0 { "[cpu] x2APIC\n" } else { "[cpu] xAPIC\n" });
    CPUS[0].id.store(mp.bsp, Release);
    identify(0);
    CPUS[0].online.store(true, Release);
    let mut next = 1;
    for i in 0..mp.count as usize {
        if next == LIMIT {
            break;
        }
        let entry = unsafe { *mp.list.add(i) };
        if entry.is_null() {
            continue;
        }
        let (uid, apic) = unsafe { ((*entry).uid, (*entry).apic) };
        if !topology.contains(uid, apic) || CPUS[..next].iter().any(|c| c.id.load(Relaxed) == apic)
        {
            continue;
        }
        if !interrupt::prepare_idt(next) {
            log::serial_puts("[smp] insufficient memory for another private IDT\n");
            break;
        }
        let cpu = &CPUS[next];
        cpu.id.store(apic, Release);
        unsafe {
            // switch_context pops six callee-saved registers and returns.
            let sp = window::top(next, 1) - 64;
            *((sp + 48) as *mut usize) = worker_loop as *const () as usize;
            cpu.rsp[1].store(sp as u64, Relaxed);
            (*entry).argument = window::top(next, 0) as u64;
            (*entry)
                .entry
                .store(worker_entry as *const () as u64, Release);
        }
        // A late AP must never join a running invalidation protocol.
        if !wait(|| cpu.online.load(Acquire)) {
            panic!("AP startup timeout");
        }
        next += 1;
    }
    let mut cpus = [crate::scheduler::Topology::default(); LIMIT];
    for (i, info) in cpus.iter_mut().enumerate().take(next) {
        *info = CPUS[i].topology.lock().groups;
    }
    LAYOUT.init(&cpus[..next]);
    ONLINE.store(((1u64 << next) - 1) as u32, Release);
    READY.store(true, Release);
    interrupt::ioapic::init(&topology);
    log::serial_puts("[smp] online=");
    log::serial_put_dec(next as u64);
    log::serial_puts("\n");
}

#[no_mangle]
extern "C" fn worker_start() -> ! {
    let slot = startup_slot();
    unsafe {
        crate::cpu::install(slot);
        interrupt::load_idt(slot);
    }
    write(0xf0, 0x100 | 255);
    write(0x80, 0);
    write(0x350, 1 << 16); // PIC ExtINT stays on the boot processor.
    // A stopped one-shot needs no periodic interrupts. Only the two
    // preemptible kernel worker lanes temporarily select periodic mode.
    write(0x380, 0);
    write(0x320, TIMER);
    write(0x3e0, 3); // divide local APIC timer by 16
    identify(slot);
    idle::init(slot);
    CPUS[slot].online.store(true, Release);
    log::trace::record(log::trace::Event::Online, slot as u16);
    worker_loop()
}

extern "C" fn worker_loop() -> ! {
    let cpu = &CPUS[crate::cpu::slot()];
    let lane = cpu.current.load(Relaxed);
    let mut parked_round = 0;
    loop {
        interrupt::disable_interrupts();
        let round = ROUND.load(Acquire);
        if cpu.done[lane].load(Relaxed) == round {
            if cpu.done[1 - lane].load(Relaxed) == round {
                if parked_round != round {
                    // Both workers have finished this periodic round.
                    // Stop the counter before selecting one-shot mode.
                    write(0x380, 0);
                    write(0x320, TIMER);
                    parked_round = round;
                }
                if work::take() { continue; }
                #[cfg(feature = "native-run")]
                if deferred::take() { continue; }
            }
            idle::halt(idle::Reason::Idle);
            continue;
        }
        write(0x320, (1 << 17) | TIMER);
        write(0x380, 100_000);
        interrupt::enable_interrupts();
        cpu.started[lane].store(round, Release);
        // The first lane must be preempted by its local APIC timer before
        // its sibling can arrive. Thereafter only the BSP needs to inspect
        // remote arrivals. Sleep on the release IPI or a local timer edge
        // instead of repeatedly scanning all other CPUs' cache lines.
        while CPUS[0].started[0].load(Acquire) != round {
            if cpu.started[1 - lane].load(Relaxed) != round {
                spin_loop();
            } else {
                crate::task::idle_until_event(|| CPUS[0].started[0].load(Acquire) == round);
            }
        }
        run_job(cpu, lane, round);
        cpu.done[lane].store(round, Release);
    }
}

pub fn irq(vector: u64) {
    let cpu = &CPUS[crate::cpu::slot()];
    if vector == u64::from(FLUSH) {
        shootdown::receive();
    } else if vector == u64::from(SAMPLE) {
        idle::capture();
    }
    write(0xb0, 0); // EOI before switching away from this interrupt stack.
    if vector == u64::from(TIMER) && !crate::cpu::pinned() {
        let lane = cpu.current.load(Relaxed);
        let round = ROUND.load(Acquire);
        let mask = u32::from(cpu.done[0].load(Relaxed) != round)
            | (u32::from(cpu.done[1].load(Relaxed) != round) << 1);
        let next = cpu.queue.lock().pick(lane, mask);
        if next == Some(1 - lane) {
            log::trace::count(log::trace::Counter::Switch);
            cpu.current.store(1 - lane, Relaxed);
            cpu.switches.fetch_add(1, Relaxed);
            unsafe {
                crate::task::switch_context(
                    cpu.rsp[lane].as_ptr(),
                    cpu.rsp[1 - lane].load(Relaxed),
                );
            }
        }
    }
}

fn run_job(cpu: &Cpu, lane: usize, round: usize) {
    for n in 0..ITERATIONS {
        let frame = Frame::allocate().expect("frame stress exhausted pool");
        unsafe {
            let p = frame.pointer().cast::<usize>();
            assert_eq!(p.read_volatile(), 0);
            p.write_volatile(n + 1);
            assert_eq!(p.read_volatile(), n + 1);
            assert_eq!((window::SCRATCH as *const usize).read_volatile(), round);
        }
        cpu.count[lane].fetch_add(1, Relaxed);
    }
}

fn aps() -> impl Iterator<Item = &'static Cpu> {
    CPUS[1..].iter().filter(|c| c.online.load(Acquire))
}

/// Logical indices, not APIC IDs. CPU zero exists even on the PIC fallback.
pub(crate) fn online_mask() -> u32 {
    ONLINE.load(Acquire)
}

pub(crate) fn handoffs() -> (u64, u64) { work::handoffs() }

/// Exclude an active deferred request from new CPU loans. It still takes
/// part in shootdowns, MSI forwarding, accounting and affinity validation.
pub(crate) fn available_mask() -> u32 {
    #[cfg(feature = "native-run")]
    let busy = deferred::busy();
    #[cfg(not(feature = "native-run"))]
    let busy = 0;
    online_mask() & !busy
}

pub(crate) fn affinity(requested: u64) -> Result<u32, i64> {
    let allowed = u32::try_from(requested).map_err(|_| -22i64)? & online_mask();
    if allowed == 0 { Err(-22) } else { Ok(allowed) }
}

fn dispatch(round: usize) {
    ROUND.store(round, Release);
    for cpu in aps() {
        send(cpu.id.load(Relaxed), WAKE);
    }
}

fn join(round: usize) {
    if !wait(|| aps().all(|cpu| cpu.done.iter().all(|done| done.load(Acquire) == round))) {
        for (i, cpu) in CPUS.iter().enumerate().skip(1) {
            if !cpu.online.load(Acquire) { continue; }
            for lane in 0..2 {
                if cpu.done[lane].load(Acquire) == round { continue; }
                log::record(format_args!(
                    "[smp] timeout round={round} cpu={i} lane={lane} started={} done={} count={} running={} switches={}\n",
                    cpu.started[lane].load(Acquire), cpu.done[lane].load(Acquire),
                    cpu.count[lane].load(Relaxed), cpu.current.load(Relaxed),
                    cpu.switches.load(Relaxed)), false);
            }
        }
        panic!("kernel work timeout");
    }
}

fn remap(frame: Option<&Frame>) {
    window::scratch(frame.map(Frame::physical));
    invalidate_shared(window::SCRATCH, 1);
}

fn invalidate_local(first: usize, pages: usize) {
    if pages >= 32 {
        // All installed CPUs run with PCIDE and PGE clear.
        unsafe {
            asm!("mov {r}, cr3", "mov cr3, {r}", r = out(reg) _, options(nostack));
        }
        return;
    }
    for i in 0..pages {
        unsafe { asm!("invlpg [{}]", in(reg) first + i * 4096, options(nostack)) }
    }
}

/// Publish a shared kernel page-table edit from any online CPU. The owner
/// retains old frames until every other active CPU acknowledges.
pub(crate) fn invalidate_shared(first: usize, pages: usize) {
    shootdown::invalidate(first, pages, online_mask());
}

/// Exercise simultaneous issuers and coalesced IPIs, including the BSP as
/// a target. The regular core test separately verifies actual PTE replacement.
#[cfg(all(feature = "native-run", not(feature = "installed-system")))]
pub(crate) fn exercise_shootdowns() {
    const ROUNDS: usize = 32;
    let mask = online_mask();
    let before = CPUS.each_ref().map(|cpu| cpu.flushed.load(Relaxed));
    let mut hits = [0; LIMIT];
    on_cpus(&mut hits, mask, |count| {
        let enabled = interrupt::interrupts_enabled();
        interrupt::enable_interrupts();
        for i in 0..ROUNDS {
            invalidate_shared(window::SCRATCH, if i % 2 == 0 { 1 } else { 513 });
            *count += 1;
        }
        if !enabled { interrupt::disable_interrupts(); }
    });
    let n = mask.count_ones() as usize;
    for i in 0..n {
        assert_eq!(hits[i], ROUNDS);
        assert_eq!(CPUS[i].flushed.load(Acquire) - before[i], ROUNDS * (n - 1));
    }
    log::serial_puts("[smp] concurrent invalidations acknowledged=");
    log::serial_put_dec((n * (n - 1) * ROUNDS) as u64);
    log::serial_puts("\n");
}

/// Run only on the BSP, with IRQs enabled, from boot or the terminal. The
/// old frame stays owned until every online AP has acknowledged INVLPG.
pub fn exercise() {
    let _submitter = crate::cpu::Pin::new();
    if available_mask() != online_mask() {
        log::serial_puts("[smp] deferred worker busy\n");
        return;
    }
    if !READY.load(Acquire) {
        log::serial_puts("[smp] worker window unavailable\n");
        return;
    }
    if !crate::paging::check_exhaustion() {
        log::serial_puts("[smp] insufficient test memory\n");
        return;
    }
    log::serial_puts("[smp] frame exhaustion and reclamation passed\n");
    let (Some(first), Some(second)) = (Frame::allocate(), Frame::allocate()) else {
        log::serial_puts("[smp] insufficient frames\n");
        return;
    };
    // Other kernel clients (including heap reclamation) issue their own
    // invalidations. Account this exercise separately from the lifetime sum.
    let before = CPUS.each_ref().map(|cpu| cpu.flushed.load(Acquire));
    for frame in [&first, &second] {
        let round = ROUND.load(Relaxed) + 1;
        unsafe {
            frame.pointer().cast::<usize>().write_volatile(round);
        }
        remap(Some(frame));
        dispatch(round);
        if !wait(|| aps().all(|ap| ap.started.iter().all(|s| s.load(Acquire) == round))) {
            for (i, cpu) in CPUS.iter().enumerate().skip(1) {
                if cpu.online.load(Acquire) && cpu.started.iter().any(|s| s.load(Acquire) != round) {
                    log::record(format_args!(
                        "[smp] admission timeout round={round} cpu={i} arrivals={}/{} running={} switches={}\n",
                        cpu.started[0].load(Acquire), cpu.started[1].load(Acquire),
                        cpu.current.load(Relaxed), cpu.switches.load(Relaxed)), false);
                }
            }
            panic!("BSP rendezvous timeout");
        }
        // Publish the admission only after both lanes on every AP have
        // arrived. The BSP still enforces the original 300-tick bounds
        // for arrival and completion, including an oversubscribed host.
        CPUS[0].started[0].store(round, Release);
        wake(online_mask() & !1);
        run_job(&CPUS[0], 0, round);
        join(round);
    }
    remap(None);
    for (i, cpu) in CPUS.iter().enumerate().filter(|(_, c)| c.online.load(Acquire)) {
        let flushed = cpu.flushed.load(Acquire);
        assert_eq!(flushed - before[i], if i == 0 { 0 } else { 3 });
        log::serial_puts("[smp] apic=");
        log::serial_put_dec(cpu.id.load(Relaxed).into());
        log::serial_puts(" jobs=");
        log::serial_put_dec(cpu.count[0].load(Relaxed) as u64);
        log::serial_puts("/");
        log::serial_put_dec(cpu.count[1].load(Relaxed) as u64);
        log::serial_puts(" preemptions=");
        log::serial_put_dec(cpu.switches.load(Relaxed) as u64);
        log::serial_puts(" flush=");
        log::serial_put_dec(flushed as u64);
        log::serial_puts(" remaps=");
        log::serial_put_dec((flushed - before[i]) as u64);
        log::serial_puts("\n");
    }
}
