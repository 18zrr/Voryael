//! Limine AP startup, preemptible workers and scoped address-space handoff.
use crate::{acpi::madt, diagnostics as log, interrupt, limine, paging::Frame, timer};
use core::{
    arch::asm,
    hint::spin_loop,
    ptr,
    sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*},
};
mod window;
mod work;
#[cfg(feature = "native-run")]
pub(crate) use work::{scoped, quantum};
pub(crate) use work::peak;

const LIMIT: usize = crate::cpu::LIMIT;
const ITERATIONS: usize = 256;
const WAKE: u32 = 240;
const FLUSH: u32 = 241;
const TIMER: u32 = 242;

#[repr(align(64))]
struct Cpu {
    queue: crate::sync::SpinLock<crate::scheduler::Queue<2>>,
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
static ROUND: AtomicUsize = AtomicUsize::new(0);
static INVALIDATION: AtomicUsize = AtomicUsize::new(0);
static FIRST: AtomicUsize = AtomicUsize::new(0);
static PAGES: AtomicUsize = AtomicUsize::new(0);
static CLEAR_BASE: AtomicUsize = AtomicUsize::new(0);
static CLEAR_END: AtomicUsize = AtomicUsize::new(0);
static NEXT_PAGE: AtomicUsize = AtomicUsize::new(0);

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
        if !wait(|| read(0x300) & (1 << 12) == 0) {
            panic!("IPI delivery timeout");
        }
        write(0x310, id << 24);
        write(0x300, vector);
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
        || !window::init(topology.base)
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
    write(0x320, 1 << 16 | TIMER);
    write(0x3e0, 3); // divide local APIC timer by 16
    CPUS[slot].online.store(true, Release);
    log::trace::record(log::trace::Event::Online, slot as u16);
    worker_loop()
}

extern "C" fn worker_loop() -> ! {
    let cpu = &CPUS[crate::cpu::slot()];
    let lane = cpu.current.load(Relaxed);
    loop {
        interrupt::disable_interrupts();
        let round = ROUND.load(Acquire);
        if cpu.done[lane].load(Relaxed) == round {
            if cpu.done[1 - lane].load(Relaxed) == round {
                write(0x320, 1 << 16 | TIMER);
                if work::take() { continue; }
            }
            unsafe {
                asm!("sti", "hlt", options(nostack));
            }
            continue;
        }
        write(0x320, (1 << 17) | TIMER);
        write(0x380, 100_000);
        interrupt::enable_interrupts();
        cpu.started[lane].store(round, Release);
        if CLEAR_BASE.load(Relaxed) != 0 {
            clear_pages();
        } else {
            // No cooperative yield: the other kernel lane must be scheduled
            // even if the first one never returns voluntarily.
            if !wait(|| {
                CPUS[0].started[0].load(Acquire) == round
                    && aps().all(|ap| ap.started.iter().all(|s| s.load(Acquire) == round))
            }) {
                panic!("worker rendezvous timeout");
            }
            run_job(cpu, lane, round);
        }
        cpu.done[lane].store(round, Release);
    }
}

pub fn irq(vector: u64) {
    let cpu = &CPUS[crate::cpu::slot()];
    if vector == u64::from(FLUSH) {
        let ticket = INVALIDATION.load(Acquire);
        invalidate_local(FIRST.load(Relaxed), PAGES.load(Relaxed));
        cpu.flushed.store(ticket, Release);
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

pub(crate) fn affinity(requested: u64) -> Result<u32, i64> {
    let allowed = u32::try_from(requested).map_err(|_| -22i64)? & online_mask();
    if allowed == 0 { Err(-22) } else { Ok(allowed) }
}

fn clear_pages() {
    let end = CLEAR_END.load(Relaxed);
    loop {
        // Claim a cache-friendly group of pages per atomic operation.
        const CHUNK: usize = 8 * 4096;
        let address = NEXT_PAGE.fetch_add(CHUNK, Relaxed);
        if address >= end {
            return;
        }
        unsafe {
            (address as *mut u8).write_bytes(0, CHUNK.min(end - address));
        }
    }
}

fn dispatch(round: usize) {
    ROUND.store(round, Release);
    for cpu in aps() {
        send(cpu.id.load(Relaxed), WAKE);
    }
}

fn join(round: usize) {
    if !wait(|| aps().all(|cpu| cpu.done.iter().all(|done| done.load(Acquire) == round))) {
        panic!("kernel work timeout");
    }
}

/// Clear exclusively owned, page-aligned backing through a shared kernel alias.
/// The BSP is the only submitter. No AP retains the address after join.
pub(crate) unsafe fn zero_pages(base: usize, len: usize) {
    if !READY.load(Acquire) || !interrupt::interrupts_enabled() || aps().next().is_none() {
        (base as *mut u8).write_bytes(0, len);
        return;
    }
    debug_assert!(base.is_multiple_of(4096) && len.is_multiple_of(4096));
    let _submitter = crate::cpu::Pin::new();
    CLEAR_BASE.store(base, Relaxed);
    CLEAR_END.store(base + len, Relaxed);
    NEXT_PAGE.store(base, Relaxed);
    let round = ROUND.load(Relaxed) + 1;
    dispatch(round);
    clear_pages();
    join(round);
    CLEAR_BASE.store(0, Relaxed);
}

fn remap(frame: Option<&Frame>) {
    window::scratch(frame.map(Frame::physical));
    invalidate_shared(window::SCRATCH, 1);
}

fn invalidate_local(first: usize, pages: usize) {
    for i in 0..pages {
        unsafe { asm!("invlpg [{}]", in(reg) first + i * 4096, options(nostack)) }
    }
}

/// The BSP owns shared kernel page-table edits. Publish the entire range
/// before issuing IPIs. No caller may release old frames until we return.
pub(crate) fn invalidate_shared(first: usize, pages: usize) {
    log::trace::record(log::trace::Event::Shootdown, pages.min(65535) as u16);
    assert!(first.is_multiple_of(4096) && pages != 0 && pages <= 512);
    assert!(first.checked_add(pages * 4096 - 1).is_some());
    assert!(crate::cpu::slot() == 0 && interrupt::interrupts_enabled());
    let _submitter = crate::cpu::Pin::new();
    invalidate_local(first, pages);
    FIRST.store(first, Relaxed);
    PAGES.store(pages, Relaxed);
    let ticket = INVALIDATION.fetch_add(1, AcqRel) + 1;
    for cpu in aps() {
        send(cpu.id.load(Relaxed), FLUSH);
    }
    if !wait(|| aps().all(|c| c.flushed.load(Acquire) == ticket)) {
        panic!("TLB shootdown timeout");
    }
}

/// Run only on the BSP, with IRQs enabled, from boot or the terminal. The
/// old frame stays owned until every online AP has acknowledged INVLPG.
pub fn exercise() {
    let _submitter = crate::cpu::Pin::new();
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
    for frame in [&first, &second] {
        let round = ROUND.load(Relaxed) + 1;
        unsafe {
            frame.pointer().cast::<usize>().write_volatile(round);
        }
        remap(Some(frame));
        dispatch(round);
        CPUS[0].started[0].store(round, Release);
        if !wait(|| aps().all(|ap| ap.started.iter().all(|s| s.load(Acquire) == round))) {
            panic!("BSP rendezvous timeout");
        }
        run_job(&CPUS[0], 0, round);
        join(round);
    }
    remap(None);
    for cpu in CPUS.iter().filter(|c| c.online.load(Acquire)) {
        log::serial_puts("[smp] apic=");
        log::serial_put_dec(cpu.id.load(Relaxed).into());
        log::serial_puts(" jobs=");
        log::serial_put_dec(cpu.count[0].load(Relaxed) as u64);
        log::serial_puts("/");
        log::serial_put_dec(cpu.count[1].load(Relaxed) as u64);
        log::serial_puts(" preemptions=");
        log::serial_put_dec(cpu.switches.load(Relaxed) as u64);
        log::serial_puts(" flush=");
        log::serial_put_dec(cpu.flushed.load(Relaxed) as u64);
        log::serial_puts("\n");
    }
}
