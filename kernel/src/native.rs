//! Static Voryael applications and the separate Linux/x86-64 ELF experiment.
//! Each user page has dedicated backing. Supervisor mappings stay privileged.
use core::arch::{asm, global_asm};
use core::ptr::addr_of_mut;
use crate::{diagnostics as log, interrupt, limine, timer};
use voryael_elf::{Image, PAGE};
mod files;
mod archive;
mod threads;
mod pipes;
mod zenapp;
mod anonymous;
mod window;
mod zen_threads;
#[cfg(feature = "native-run")]
mod placement;
#[cfg(feature = "native-run")]
pub(crate) mod ipc;
#[cfg(feature = "native-run")]
mod profile;
#[cfg(feature = "native-run")]
pub(crate) mod desktop;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

static ZENAPP: AtomicBool = AtomicBool::new(false);
#[export_name = "voryael_native_pid"]
static PROCESS_ID: AtomicU32 = AtomicU32::new(0);
#[cfg(feature = "native-run")]
static OWNER: crate::sync::SpinLock<Option<crate::process::Lease>> = crate::sync::SpinLock::new(None);
static USER_FS: AtomicU64 = AtomicU64::new(0);
static BOOT_NETWORK: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "native-run")]
static BOOT_PROFILE: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "native-run")]
static BROKER_FRAME: AtomicUsize = AtomicUsize::new(0);
static RESUME: AtomicUsize = AtomicUsize::new(0);

fn pause(fx: &mut crate::cpu::State) -> ! {
    // Both syscall and IRQ frames live on the private RSP0 stack until
    // the next native_enter; native_finish restores the caller's page table.
    RESUME.store(fx.as_ptr() as usize, Ordering::Relaxed);
    unsafe { native_finish(514) }
}

global_asm!(include_str!("arch/x86_64/user.s"), options(att_syntax));

extern "C" {
    fn native_enter(entry: u64, sp: u64, root: u64, resume: usize,
                    remote: Option<unsafe extern "C" fn(usize)>) -> u64;
    fn native_finish(code: u64) -> !;
}

const BASE: u64 = 0x400000;
const REGIONS: usize = if cfg!(feature = "native-run") { 256 } else { 12 };
const LOADER: u64 = BASE + 0x200000;
static END: AtomicU64 = AtomicU64::new(BASE);
fn end_address() -> u64 { END.load(Ordering::Relaxed) }
fn stack_address() -> u64 { end_address() - 0x100000 }

#[cfg(feature = "native-run")]
fn release() {
    // Called only on kernel CR3 after the sole native process stops and
    // after joining any remote user slice, including partial load failure.
    let space = unsafe { &mut *addr_of_mut!(SPACE) };
    if end_address() != BASE {
        space.ptes.fill(0);
        space.window.retire(0..space.ptes.len());
        END.store(BASE, Ordering::Relaxed);
    }
    RESUME.store(0, Ordering::Relaxed);
    BROKER_FRAME.store(0, Ordering::Relaxed);
    PROCESS_ID.store(0, Ordering::Relaxed);
    drop(OWNER.lock().take());
}
const NX: u64 = 1 << 63;

#[repr(C, align(4096))]
struct Space {
    root: [u64; 512],
    pdpt: [u64; 512],
    pd: [u64; 512],
    ptes: [u64; REGIONS * 512],
    window: window::Window,
    heap_end: u64,
    heap_limit: u64,
    tls: Option<voryael_elf::TlsTemplate<'static>>,
}
static mut SPACE: Space = Space {
    root: [0; 512], pdpt: [0; 512], pd: [0; 512], ptes: [0; REGIONS * 512],
    window: window::Window::new(),
    heap_end: 0, heap_limit: 0,
    tls: None,
};
static mut DEADLINE: u64 = 0;

/// One saved user context per stopped thread, shared by the two thread
/// schedulers. Only a stopped thread has a frame. Keep the 832-byte vector
/// area in place so a switch never assembles another context on RSP0.
#[derive(Clone, Copy)]
struct ThreadContext {
    frame: Option<interrupt::UserFrame>,
    fx: crate::cpu::State,
    fs: u64,
}

impl ThreadContext {
    const EMPTY: Self = Self { frame: None, fx: [0; 832], fs: 0 };

    fn save(&mut self, frame: &interrupt::UserFrame, fx: &crate::cpu::State, fs: u64) {
        debug_assert!(self.frame.is_none());
        self.fx.copy_from_slice(fx);
        self.fs = fs;
        self.frame = Some(*frame);
    }

    fn restore(&mut self, frame: &mut interrupt::UserFrame, fx: &mut crate::cpu::State) -> u64 {
        *frame = self.frame.take().expect("thread not stopped");
        fx.copy_from_slice(&self.fx);
        self.fs
    }

    fn stopped(&mut self) -> &mut interrupt::UserFrame {
        self.frame.as_mut().expect("thread not stopped")
    }
}

/// Installed applications inherit the authenticated account and its private
/// primary group. The launch-only environment uses an unprivileged test ID.
fn identity() -> i64 {
    #[cfg(feature = "installed-system")]
    { match crate::setup::session_uid() { 0 => -13, uid => uid.into() } }
    #[cfg(not(feature = "installed-system"))]
    { 1000 }
}

pub(crate) unsafe fn rdmsr(msr: u32) -> u64 {
    let (lo, hi): (u32, u32);
    asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi);
    u64::from(lo) | (u64::from(hi) << 32)
}
pub(crate) unsafe fn wrmsr(msr: u32, val: u64) {
    asm!("wrmsr", in("ecx") msr, in("eax") val as u32, in("edx") (val >> 32) as u32);
}

impl Space {
    #[cfg(feature = "native-run")]
    fn setup(&mut self) -> Result<(), &'static str> {
        let (cr3, cr4): (u64, u64);
        unsafe { asm!("mov {}, cr3", "mov {}, cr4", out(reg) cr3, out(reg) cr4) };
        if cr4 & (1 << 12) != 0 { return Err("only four-level paging supported"); }
        assert_eq!(end_address(), BASE);
        let parent = ((cr3 & 0x000f_ffff_ffff_f000) + limine::hhdm_offset()) as *mut u64;
        // Sole writer on kernel CR3. Only this process uses the new slot.
        unsafe { window::install(parent)?; }
        END.store(BASE + (self.ptes.len() * PAGE) as u64, Ordering::Relaxed);
        for i in 256..512 {
            self.root[i] = unsafe { *parent.add(i) } & !4;
        }
        self.root[0] = limine::physical(self.pdpt.as_ptr() as usize) | 7;
        self.pdpt[0] = limine::physical(self.pd.as_ptr() as usize) | 7;
        for i in 0..REGIONS {
            self.pd[(BASE >> 21) as usize + i] = limine::physical(&self.ptes[i*512] as *const _ as usize) | 7;
        }
        Ok(())
    }

    fn index(addr: u64) -> Option<usize> {
        (BASE..end_address()).contains(&addr).then(|| ((addr - BASE) as usize) / PAGE)
    }

    fn map(&mut self, addr: u64, writable: bool, exec: bool) -> Result<&mut [u8; PAGE], &'static str> {
        let i = Self::index(addr).ok_or("load outside address space")?;
        if addr % PAGE as u64 != 0 || self.ptes[i] != 0 || writable && exec {
            return Err("invalid load mapping");
        }
        self.window.reserve(i..i+1)?;
        self.window.bind(i..i+1);
        let pointer = (window::BASE + i * PAGE) as *mut [u8; PAGE];
        unsafe { pointer.write_bytes(0, 1); }
        self.ptes[i] = self.window.physical(i)
            | 5 | if writable {2} else {0} | if exec {0} else {NX};
        unsafe { Ok(&mut *pointer) }
    }

    /// All-or-nothing grow into a previously unmapped, guard-checked range.
    /// Previous occupants (including broker aliases) were flushed on retire.
    fn fresh_writable(&mut self, pages: core::ops::Range<usize>) -> Result<(), &'static str> {
        if self.ptes[pages.clone()].iter().any(|&pte| pte != 0) {
            return Err("overlapping anonymous pages");
        }
        self.window.reserve(pages.clone())?;
        self.window.bind_zeroed(pages.clone());
        for i in pages { self.ptes[i] = self.window.physical(i) | NX | 7; }
        Ok(())
    }

    fn image(&mut self, img: &Image, bias: u64) -> Result<(), &'static str> {
        for seg in img.segments() {
            for addr in seg.range().step_by(PAGE) {
                let address = bias.checked_add(addr).ok_or("load address overflow")?;
                let page = self.map(address, seg.flags & 2 != 0, seg.flags & 1 != 0)?;
                seg.load_page(addr, page)?;
            }
        }
        Ok(())
    }

    fn valid(&self, ptr: u64, n: usize, write: bool) -> bool {
        if n == 0 { return true; }
        let Some(first) = Self::index(ptr) else { return false };
        let Some(last) = ptr.checked_add(n as u64 - 1).and_then(Self::index) else { return false };
        self.ptes[first..=last].iter().all(|&pte| anonymous::permits(pte, write))
    }

    fn data(&self, ptr: u64, n: usize) -> Option<&[u8]> {
        self.valid(ptr,n,false).then(|| if n == 0 { &[] } else {
            self.prime_input(ptr, n);
            unsafe { core::slice::from_raw_parts((window::BASE + (ptr-BASE) as usize) as *const u8, n) }
        })
    }

    fn path(&self, ptr: u64) -> Option<&str> {
        let len = (0..4096).find(|&n| ptr.checked_add(n).and_then(|p| self.data(p,1)) == Some(&[0][..]))?;
        core::str::from_utf8(self.data(ptr,len as usize)?).ok()
    }

    fn write(&mut self, ptr: u64, bytes: &[u8]) -> Result<(), &'static str> {
        if !self.valid(ptr,bytes.len(),true) { return Err("unmapped output buffer"); }
        if !bytes.is_empty() {
            self.prime_output(ptr, bytes.len())?;
            unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(),
                (window::BASE + (ptr-BASE) as usize) as *mut u8, bytes.len()) };
        }
        Ok(())
    }

    fn write_random(&mut self, dst: u64, len: usize) -> i64 {
        let mut buffer = [0; 256];
        let Some(bytes) = buffer.get_mut(..len) else { return -22 };
        if !self.valid(dst, len, true) { return -14; }
        if !bytes.is_empty() && fill_random(bytes).is_err() { return -5; }
        if self.write(dst, bytes).is_err() { return -14; }
        len as i64
    }
}

pub(crate) fn fill_random(out: &mut [u8]) -> Result<(), &'static str> {
    use core::arch::x86_64::{__cpuid, _rdrand64_step};
    if __cpuid(1).ecx & (1<<30) == 0 { return Err("random bytes need RDRAND (QEMU -cpu max)"); }
    for chunk in out.chunks_mut(8) {
        let mut word = 0;
        if !(0..10).any(|_| unsafe { _rdrand64_step(&mut word) == 1 }) { return Err("RDRAND failed"); }
        chunk.copy_from_slice(&word.to_ne_bytes()[..chunk.len()]);
    }
    Ok(())
}

// End the mutable borrow of Space before entering user mode. The syscall
// dispatcher then has exclusive access until native_enter returns.
#[cfg(feature = "native-run")]
fn prepare(zenapp: bool) -> Result<(u64,u64,u64), &'static str> {
    let img = Image::parse(limine::module_bytes(0).ok_or("missing program module")?)?;
    if zenapp && (img.interpreter.is_some() || img.position_independent || img.entry == 0) {
        return Err("Voryael ABI v1 requires a static ET_EXEC image");
    }
    let bias = if img.position_independent { BASE } else {0};
    let space = unsafe { &mut *addr_of_mut!(SPACE) };
    space.setup()?;
    space.image(&img,bias)?;
    let (entry, ld_base) = if img.interpreter.is_some() {
        let ld = Image::parse(limine::module_bytes(1).ok_or("missing interpreter module")?)?;
        if !ld.position_independent || ld.interpreter.is_some() || ld.entry == 0 {
            return Err("invalid interpreter");
        }
        space.image(&ld, LOADER)?;
        (LOADER + ld.entry, LOADER)
    } else { (bias + img.entry, 0) };
    let stack = stack_address();
    let first = Space::index(stack).ok_or("stack outside address space")?;
    let count = (end_address() - stack) as usize / PAGE;
    if space.ptes[first-1..first+count].iter().any(|pte| *pte != 0) {
        return Err("load overlaps main stack or guard");
    }
    space.window.clear_stack(first..first+count)?;
    for (i, pte) in space.ptes[first..first+count].iter_mut().enumerate() {
        *pte = space.window.physical(first + i) | NX | 7;
    }
    if zenapp {
        space.tls = Some(img.static_tls()?);
        let end = img.segments().last().ok_or("missing load segment")?.range().end;
        if end > stack - PAGE as u64 { return Err("no space for main stack guard"); }
        space.heap_end = end;
        let heap_budget = if limine::cmdline().split_ascii_whitespace().any(|arg| arg == "browser-app") {
            ((stack - end) / 2).min(192 << 20) & !(PAGE as u64 - 1)
        } else { 64 << 20 };
        space.heap_limit = (end + heap_budget).min(stack - PAGE as u64);
        let (sp, fs) = space.init_thread_tls(end_address())?;
        USER_FS.store(fs, Ordering::Relaxed);
        zen_threads::init(sp);
        let name = if limine::cmdline().split_ascii_whitespace().any(|a| a == "browser-app") {
            "Browser"
        } else { "native" };
        let lease = crate::process::Lease::new(name, 0, identity())?;
        PROCESS_ID.store(lease.id(), Ordering::Relaxed);
        *OWNER.lock() = Some(lease);
        // A SysV-aligned stack for a freestanding C entry function. There
        // is no caller: applications terminate through the exit syscall.
        return Ok((entry, sp, limine::physical(space.root.as_ptr() as usize)));
    }
    let entropy = end_address() - 16;
    let mut seed = [0; 16];
    fill_random(&mut seed)?;
    space.write(entropy,&seed)?;
    let (phdr, phent, phnum) = img.program_headers().ok_or("unmapped PHDR")?;
    let argv: &[&str] = &["/app/program"];
    let mut cursor=entropy;
    let mut words=alloc::vec![argv.len() as u64];
    for group in [argv, &["LD_LIBRARY_PATH=/lib:/app","HOME=/home/zenith","TMPDIR=/tmp"][..]] {
        for text in group {
            cursor-=text.len() as u64+1;
            space.write(cursor,text.as_bytes())?;
        // Stack pages started zeroed, including each string terminator.
            words.push(cursor);
        }
        words.push(0);
    }
    let name=words[1];
    words.extend_from_slice(&[3,bias+phdr,4,phent,5,phnum,6,4096,7,ld_base,
        9,bias+img.entry,11,1000,12,1000,13,1000,14,1000,17,100,23,0,25,entropy,31,name,0,0]);
    let sp = (cursor - words.len() as u64 * 8) & !15;
    for (i,word) in words.iter().enumerate() { space.write(sp + 8*i as u64,&word.to_le_bytes())?; }
    Ok((entry,sp,limine::physical(space.root.as_ptr() as usize)))
}

#[cfg(feature = "native-run")]
pub fn boot(zenapp: bool) {
    let check_frames = limine::cmdline().split_ascii_whitespace().any(|arg| arg == "coretest");
    let before = crate::paging::available();
    let (entry,sp,root) = match prepare(zenapp) {
        Ok(state) => state,
        Err(e) => { release(); log::serial_puts("[runelf] "); log::serial_puts(e); log::serial_puts("\n"); return; }
    };
    let network = zenapp && limine::cmdline().split_ascii_whitespace().any(|s| s == "zenapp-network");
    BOOT_NETWORK.store(network, Ordering::Relaxed);
    let mut streams = network.then(crate::net::streams::Streams::default);
    let mut profile = (zenapp && limine::cmdline().split_ascii_whitespace().any(|s| s == "zenapp-profile"))
        .then(profile::Profile::new);
    BOOT_PROFILE.store(profile.is_some(), Ordering::Relaxed);
    let deadline = timer::ticks() + 9000;
    let mut resume = 0;
    let status = 'process: loop {
        let status = enter((entry,sp,root), zenapp, resume, deadline);
        if status != 514 { break status; }
        let frame = BROKER_FRAME.swap(0, Ordering::Relaxed) as *mut interrupt::InterruptFrame;
        if !frame.is_null() {
            // The syscall frame is on the dedicated RSP0 stack; no app or
            // other native dispatch can run until the next enter() below.
            let f = unsafe { &mut *frame };
            let space = unsafe { &mut *addr_of_mut!(SPACE) };
            f.rax = if matches!(f.rax, 50..=60) {
                streams.as_mut().map_or(-13, |streams| zenapp::tcp_call(streams, space, f))
            } else {
                profile.as_mut().ok_or(-13i64).and_then(|p| p.call(space, f)).unwrap_or_else(|e| e)
            } as u64;
        }
        if frame.is_null() {
            if let Some(profile) = profile.as_mut() { profile.progress(); }
        }
        resume = RESUME.swap(0, Ordering::Relaxed);
        if let Some(streams) = streams.as_mut() {
            streams.poll();
            // isr_common saves the extended state immediately below the
            // privilege-transition frame. Neither area is in user pages.
            let fx = unsafe { &mut *(resume as *mut crate::cpu::State) };
            let user = unsafe { &mut *((resume + size_of::<crate::cpu::State>()) as *mut interrupt::UserFrame) };
            while !zen_threads::resume_network(user, fx, streams) {
                if timer::ticks() >= deadline { break 'process 512; }
                unsafe { asm!("hlt", options(nomem, nostack)); }
                streams.poll();
            }
        } else {
            crate::net::poll();
        }
    };
    BOOT_PROFILE.store(false, Ordering::Relaxed);
    if network {
        BOOT_NETWORK.store(false, Ordering::Relaxed);
        crate::net::disconnect();
        crate::net::poll();
    }
    release();
    if check_frames {
        let after = crate::paging::available();
        log::serial_puts("[memory] native frames before=");
        log::serial_put_dec(before as u64);
        log::serial_puts(" after=");
        log::serial_put_dec(after as u64);
        log::serial_puts("\n");
    }
    log::serial_puts("[runelf] status=");
    log::serial_put_dec(status);
    log::serial_puts("\n");
}

fn enter((entry,sp,root): (u64,u64,u64), zenapp: bool, resume: usize, deadline: u64) -> u64 {
    interrupt::without_interrupts(|| unsafe {
        let _entry = crate::cpu::Pin::new();
        assert_eq!(crate::cpu::slot(), 0);
        let fs = rdmsr(0xc0000100);
        wrmsr(0xc0000100, if zenapp { USER_FS.load(Ordering::Relaxed) } else { 0 });
        wrmsr(0xc0000102, 0); // SWAPGS supplies a clean user base.
        DEADLINE = deadline;
        if !zenapp { threads::init(); }
        ZENAPP.store(zenapp, Ordering::Relaxed);
        crate::cpu::scalar_gate(zenapp);
        #[cfg(feature = "native-run")]
        let remote = (resume != 0 && placement::mask() & 1 == 0)
            .then_some(placement::resume as unsafe extern "C" fn(usize));
        #[cfg(not(feature = "native-run"))]
        let remote = None;
        if zenapp { zen_threads::account(true); }
        let result = native_enter(entry,sp,root,resume,remote);
        if zenapp { zen_threads::account(false); }
        crate::cpu::scalar_gate(false);
        if zenapp { USER_FS.store(rdmsr(0xc0000100), Ordering::Relaxed); }
        ZENAPP.store(false, Ordering::Relaxed);
        wrmsr(0xc0000100,fs);
        result
    })
}

pub fn trap(user: &mut interrupt::UserFrame, fx: &mut crate::cpu::State) -> bool {
    // IRET must never fault on a non-canonical user stack inside the ring-0
    // return path. A user may set RSP without touching the stack at all.
    if user.sp >> 47 != 0 || user.regs.rip >> 47 != 0 {
        if (32..=255).contains(&user.regs.vector) {
            // A malformed stack must not strand an interrupt in service.
            interrupt::rust_interrupt_handler(&mut user.regs);
        }
        unsafe { native_finish(269) }
    }
    #[cfg(feature = "native-run")]
    if ipc::capturing() {
        if user.regs.vector < 32 || matches!(user.regs.vector, 32 | 242 | 256) {
            ipc::capture(user, fx);
        }
        // Other IRQs belong to the device or IPI handler, even while the
        // BSP happens to be running another thread group.
        return false;
    }
    let handled = dispatch_trap(user, fx, 0, 0);
    if handled && !ZENAPP.load(Ordering::Relaxed) {
        threads::deliver(unsafe { &mut *addr_of_mut!(SPACE) }, user, fx);
    }
    #[cfg(feature = "native-run")]
    if handled && placement::mask() & 1 == 0 {
        placement::run(user, fx);
    }
    handled
}

fn dispatch_trap(user: &mut interrupt::UserFrame, fx: &mut crate::cpu::State,
                 origin: usize, remote_fault: usize) -> bool {
    let f = &mut user.regs;
    if f.vector == 14 && ZENAPP.load(Ordering::Relaxed) {
        let address = if origin == 0 { crate::page_table::fault_address() } else { remote_fault };
        let space = unsafe { &mut *addr_of_mut!(SPACE) };
        match space.resolve_zero(address as u64, f.error_code) {
            Ok(true) => return true,
            Ok(false) => {}
            Err(_) => unsafe { native_finish(517) },
        }
    }
    if f.vector < 32 {
        crate::crash::application(f);
        unsafe { native_finish(256 + f.vector) };
    }
    if f.vector == 32 || (origin != 0 && f.vector == 242) {
        // The AP acknowledged its own quantum. Only PIT advances ABI time.
        if origin == 0 {
            timer::tick();
            interrupt::eoi(32);
        }
        if timer::ticks() >= unsafe { DEADLINE } { unsafe { native_finish(512) } }
        if BOOT_NETWORK.load(Ordering::Relaxed) { pause(fx); }
        if ZENAPP.load(Ordering::Relaxed) { zen_threads::schedule(user, fx); }
        else { threads::schedule(user,fx); }
        #[cfg(feature = "native-run")]
        if BOOT_PROFILE.load(Ordering::Relaxed) { pause(fx); }
        return true;
    }
    if f.vector != 256 { return false; }
    let s = unsafe { &mut *addr_of_mut!(SPACE) };
    if ZENAPP.load(Ordering::Relaxed) {
        #[cfg(feature = "native-run")]
        if matches!(f.rax, 30..=37 | 50..=60 | 90..=92) || (desktop::RUNNING.load(Ordering::Relaxed) && matches!(f.rax, 62 | 64..=69)) {
            BROKER_FRAME.store(f as *mut _ as usize, Ordering::Relaxed);
            pause(fx);
        }
        let network = BOOT_NETWORK.load(Ordering::Relaxed);
        #[cfg(feature = "native-run")]
        if f.rax == 61 {
            if network { zen_threads::wait_network(s, user, fx); }
            else { f.rax = -13i64 as u64; }
            return true;
        }
        if f.rax == 11 && network {
            f.rax = 0;
            pause(fx);
        } else if matches!(f.rax, 12..=14 | 16) {
            f.rax = zenapp::stream_call(s, f, network) as u64;
        } else if f.rax == 99 {
            f.rax = origin as u64;
        } else if matches!(f.rax, 20..=29 | 84 | 85 | 97 | 98) {
            zen_threads::dispatch(s, user, fx);
        } else {
            f.rax = zenapp::dispatch(s, f) as u64;
        }
        return true;
    }
    if f.rax == 309 {
        f.rax = threads::getcpu(s, f.rdi, f.rsi, origin as u32) as u64;
        return true;
    }
    if matches!(f.rax,13..=15|24|35|56|60|62|127|186|200|202..=204|218|230|231|234) {
        threads::call(s,user,fx);
        return true;
    }
    if pipes::call(s,user,fx) { return true; }
    let f=&mut user.regs;
    let emit = |ptr, n: u64| -> i64 {
        if n > 65536 { return -22; }
        if let Some(data) = s.data(ptr,n as usize) {
            for &b in data { log::putc(b); }
            n as i64
        } else { -14 }
    };
    let result = match f.rax {
        1 if f.rdi == 1 || f.rdi == 2 => emit(f.rsi,f.rdx),
        20 if f.rdi == 1 || f.rdi == 2 => {
            let mut written = 0;
            if f.rdx > 16 { -22 } else if let Some(iov) = s.data(f.rsi, 16*f.rdx as usize) {
                for v in iov.chunks_exact(16) {
                    let n = emit(u64::from_le_bytes(v[..8].try_into().unwrap()),
                                 u64::from_le_bytes(v[8..].try_into().unwrap()));
                    if n < 0 { written = n; break; }
                    written += n;
                }
                written
            } else { -14 }
        }
        158 if f.rdi == 0x1002 && (BASE..end_address()).contains(&f.rsi) => {
            unsafe { wrmsr(0xc0000100,f.rsi); } 0
        }
        _ => files::syscall(s,f),
    };
    f.rax = result as u64;
    true
}
