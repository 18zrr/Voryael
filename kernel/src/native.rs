//! Static Voryael applications and the separate Linux/x86-64 ELF experiment.
//! Each user page has dedicated backing. Supervisor mappings stay privileged.
use core::arch::{asm, global_asm};
use crate::{diagnostics as log, interrupt, limine};
use voryael_elf::{Image, PAGE};
#[cfg(feature = "native-run")]
mod files;
mod archive;
#[cfg(feature = "native-run")]
mod zenapp;
mod anonymous;
#[cfg(feature = "native-run")]
mod inherit;
#[cfg(feature = "native-run")]
pub(crate) mod swap;
mod window;
#[cfg(feature = "native-run")]
mod zen_threads;
#[cfg(feature = "native-run")]
pub(crate) mod ipc;
#[cfg(feature = "native-run")]
mod profile;
#[cfg(feature = "native-run")]
mod completion;
#[cfg(feature = "native-run")]
pub(crate) mod desktop;

global_asm!(include_str!("arch/x86_64/user.s"), options(att_syntax));

extern "C" {
    fn native_enter(entry: u64, sp: u64, root: u64, resume: usize) -> u64;
    fn native_finish(code: u64) -> !;
}

const BASE: u64 = 0x400000;
const REGIONS: usize = if cfg!(feature = "native-run") { 256 } else { 12 };
const fn end_address() -> u64 { BASE + (REGIONS * 512 * PAGE) as u64 }
const MAIN_STACK: u64 = 1 << 20;

const NX: u64 = 1 << 63;

struct Space {
    root: window::Tables,
    ptes: window::Leaves,
    window: window::Window,
    // Drop the supervisor window (including its read-only aliases) before
    // releasing any of the original file pages it may still point into.
    #[cfg(feature = "native-run")]
    file_maps: alloc::vec::Vec<profile::Mapping>,
    #[cfg(feature = "native-run")]
    segments: alloc::vec::Vec<inherit::Segment>,
    #[cfg(feature = "native-run")]
    swap: Option<swap::Pager>,
    #[cfg(feature = "native-run")]
    reclaim_cursor: usize,
    heap_end: u64,
    heap_limit: u64,
    map_base: u64,
    stack_base: u64,
    stack_floor: u64,
    tls: Option<voryael_elf::TlsTemplate<'static>>,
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
    fn setup() -> Result<Self, &'static str> {
        let (cr3, cr4): (u64, u64);
        unsafe { asm!("mov {}, cr3", "mov {}, cr4", out(reg) cr3, out(reg) cr4) };
        if cr4 & (1 << 12) != 0 { return Err("only four-level paging supported"); }
        let parent = ((cr3 & 0x000f_ffff_ffff_f000) + limine::hhdm_offset()) as *mut u64;
        let mut root = window::Tables::new(3)?;
        let ptes = window::Leaves::new()?;
        let window = unsafe { window::Window::new(parent)? };
        // SAFETY: this CR3 is the kernel root and the new table has not
        // entered service. No unrelated process directories are retained.
        unsafe { window::supervisor_entries(parent, root.as_mut_ptr(), Some(&window)); }
        root[0] = root.physical(1) | 7;
        root[512] = root.physical(2) | 7;
        Ok(Self { root, ptes, window, file_maps: alloc::vec::Vec::new(), segments: alloc::vec::Vec::new(), swap: None,
                  reclaim_cursor: 0, heap_end: 0, heap_limit: 0, map_base: 0,
                  stack_base: 0, stack_floor: 0, tls: None })
    }

    fn index(addr: u64) -> Option<usize> {
        (BASE..end_address()).contains(&addr).then(|| ((addr - BASE) as usize) / PAGE)
    }

    fn map(&mut self, addr: u64, writable: bool, exec: bool) -> Result<&mut [u8; PAGE], &'static str> {
        let i = Self::index(addr).ok_or("load outside address space")?;
        if addr % PAGE as u64 != 0 || self.ptes[i] != 0 || writable && exec {
            return Err("invalid load mapping");
        }
        self.prepare_tables(i..i+1)?;
        self.window.reserve(i..i+1)?;
        self.window.bind(i..i+1);
        let pointer = self.window.address(i * PAGE) as *mut [u8; PAGE];
        unsafe { pointer.write_bytes(0, 1); }
        self.ptes[i] = self.window.physical(i)
            | 5 | if writable {2} else {0} | if exec {0} else {NX};
        unsafe { Ok(&mut *pointer) }
    }

    /// All-or-nothing grow into a previously unmapped, guard-checked range.
    /// Previous occupants (including broker aliases) were flushed on retire.
    fn fresh_writable(&mut self, pages: core::ops::Range<usize>) -> Result<(), &'static str> {
        if self.ptes.last_used(pages.clone()).is_some() {
            return Err("overlapping anonymous pages");
        }
        self.prepare_tables(pages.clone())?;
        if let Err(e) = self.window.reserve(pages.clone()) {
            self.trim_tables(pages);
            return Err(e);
        }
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

    #[cfg(feature = "native-run")]
    fn relocate(&mut self, img: &Image, bias: u64) -> Result<(), &'static str> {
        for (addr, value) in img.relative_relocations(bias)? {
            self.write(addr, &value.to_le_bytes())?;
        }
        for offset in img.relro()?.step_by(PAGE) {
            let i = Self::index(bias + offset).ok_or("RELRO outside image")?;
            self.ptes[i] &= !2;
        }
        Ok(())
    }

    fn valid(&self, ptr: u64, n: usize, write: bool) -> bool {
        if n == 0 { return true; }
        let Some(first) = Self::index(ptr) else { return false };
        let Some(last) = ptr.checked_add(n as u64 - 1).and_then(Self::index) else { return false };
        (first..=last).all(|i| anonymous::permits(self.ptes[i], write))
    }

    /// A present, non-zero leaf always has a live supervisor alias. A
    /// writable hardware leaf has also completed any required COW. This
    /// shortcut must never cross a page or bypass software permissions.
    #[inline]
    fn resident_buffer(&self, ptr: u64, n: usize, write: bool) -> bool {
        let Some(i) = Self::index(ptr) else { return false };
        if n > PAGE - (ptr as usize % PAGE) { return false; }
        let mask = if write { 7 } else { 5 };
        self.ptes[i] & (mask | anonymous::ZERO) == mask
    }

    /// Validate the complete interval before restoring a page or returning
    /// a supervisor reference. Further eviction requires an exclusive borrow.
    fn data(&mut self, ptr: u64, n: usize) -> Option<&[u8]> {
        if n == 0 { return Some(&[]); }
        if !self.resident_buffer(ptr, n, false) {
            if !self.valid(ptr, n, false) { return None; }
            #[cfg(feature = "native-run")]
            if self.swap.is_some() {
                self.restore_pages(Self::index(ptr)?..Self::index(ptr + n as u64 - 1)? + 1).ok()?;
            }
            self.prime_input(ptr, n);
        }
        // SAFETY: all aliases are readable, page-in has completed, and
        // the stopped address space cannot mutate for the returned lifetime.
        Some(unsafe { core::slice::from_raw_parts(self.window.address((ptr-BASE) as usize) as *const u8, n) })
    }

    fn path(&mut self, ptr: u64) -> Option<&str> {
        // Validate once per page. Never require the page after the
        // terminator to be mapped, even when NUL is at the last byte.
        let mut len = 0;
        while len < 4096 {
            let p = ptr.checked_add(len as u64)?;
            let n = (4096 - len).min(PAGE - p as usize % PAGE);
            if let Some(i) = self.data(p, n)?.iter().position(|&b| b == 0) {
                return core::str::from_utf8(self.data(ptr, len + i)?).ok();
            }
            len += n;
        }
        None
    }

    /// Borrow a complete, validated destination only for the synchronous
    /// copy. No address-space mutation, eviction or CPL3 execution can
    /// occur while the exclusive supervisor slice is live.
    fn output(&mut self, ptr: u64, n: usize) -> Result<&mut [u8], i64> {
        if n == 0 { return Ok(&mut []); }
        if !self.resident_buffer(ptr, n, true) {
            if !self.valid(ptr, n, true) { return Err(-14); }
            // Two adjacent file mappings can alias the same physical
            // page. At most PAGE bytes always cover disjoint offsets.
            // Larger destinations with shared files use write() below.
            #[cfg(feature = "native-run")]
            if n > PAGE && (Self::index(ptr).unwrap()..=Self::index(ptr + n as u64 - 1).unwrap())
                .any(|i| self.ptes[i] & files::SHARED != 0) { return Err(-14); }
            self.prime_output(ptr, n).map_err(|_| -12i64)?;
        }
        // SAFETY: all bytes in this range are distinct, and all peers
        // have joined before a shared copy.
        let dst = self.window.address((ptr - BASE) as usize) as *mut u8;
        Ok(unsafe { core::slice::from_raw_parts_mut(dst, n) })
    }

    fn write(&mut self, ptr: u64, bytes: &[u8]) -> Result<(), &'static str> {
        if bytes.len() > PAGE {
            if !self.valid(ptr, bytes.len(), true) { return Err("unmapped output buffer"); }
            self.prime_output(ptr, bytes.len())?;
            // Never form one mutable reference spanning repeated physical
            // bytes. After complete preflight these copies cannot fault.
            for (i, part) in bytes.chunks(PAGE).enumerate() {
                let dst = self.window.address((ptr - BASE) as usize + i * PAGE) as *mut u8;
                // SAFETY: the source is broker-owned; the destination is
                // writable and contains no overlapping offsets in this part.
                unsafe { dst.copy_from_nonoverlapping(part.as_ptr(), part.len()); }
            }
            return Ok(());
        }
        self.output(ptr, bytes.len()).map_err(|e| if e == -14 { "unmapped output buffer" }
            else { "output backing unavailable" })?.copy_from_slice(bytes);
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

pub(crate) use crate::random::fill as fill_random;

#[cfg(feature = "native-run")]
struct ImageStart {
    space: Space,
    entry: u64,
    sp: u64,
    fs: u64,
}

/// Place an ET_DYN image at an independently chosen, congruent address.
/// Check the complete span before allocating any of its pages.
#[cfg(feature = "native-run")]
fn placement(img: &Image, low: u64, high: u64, gap: u64) -> Result<(u64, u64), &'static str> {
    let len = img.segments().last().ok_or("missing load segment")?.range().end;
    let align = img.load_alignment();
    let minimum = if img.position_independent {
        low.checked_next_multiple_of(align).ok_or("load alignment overflow")?
    } else { 0 };
    let end = minimum.checked_add(len).filter(|&n| n <= high).ok_or("image outside address space")?;
    let shift = if img.position_independent { crate::random::gap(gap.min(high - end), align) } else { 0 };
    Ok((minimum + shift, end + shift))
}

#[cfg(feature = "native-run")]
fn prepare(zenapp: bool) -> Result<ImageStart, &'static str> {
    use crate::random::gap;
    const SIZE: u64 = PAGE as u64;
    let img = Image::parse(limine::module_bytes(0).ok_or("missing program module")?)?;
    if img.entry == 0 || (zenapp && img.interpreter.is_some()) {
        return Err("missing entry or unsupported native interpreter");
    }
    let ceiling = end_address() - MAIN_STACK - SIZE;
    let (bias, mut last) = placement(&img, BASE, ceiling, 16 << 20)?;
    let mut space = Space::setup()?;
    space.image(&img, bias)?;
    if zenapp && img.position_independent { space.relocate(&img, bias)?; }
    let (entry, ld_base) = if img.interpreter.is_some() {
        let ld = Image::parse(limine::module_bytes(1).ok_or("missing interpreter module")?)?;
        if !ld.position_independent || ld.interpreter.is_some() || ld.entry == 0 {
            return Err("invalid interpreter");
        }
        let (loader, stop) = placement(&ld, last + SIZE, ceiling, 16 << 20)?;
        space.image(&ld, loader)?;
        last = stop;
        (loader + ld.entry, loader)
    } else { (bias + img.entry, 0) };
    let stack = ceiling + SIZE - gap((ceiling - last).min(16 << 20), SIZE);
    let top = stack + MAIN_STACK;
    space.stack_base = stack;
    space.stack_floor = stack - SIZE;
    let first = Space::index(stack).ok_or("stack outside address space")?;
    let count = MAIN_STACK as usize / PAGE;
    if space.ptes.last_used(first-1..first+count).is_some() {
        return Err("load overlaps main stack or guard");
    }
    space.stack(first..first+count)?;
    let free = space.stack_floor - last;
    let heap = last + gap(free.saturating_sub(256 << 20).min(8 << 20), SIZE);
    space.heap_end = heap;
    if zenapp {
        space.tls = Some(img.static_tls()?);
        let heap_budget = if limine::cmdline().split_ascii_whitespace().any(|arg| arg == "browser-app") {
            ((stack - heap) / 2).min(192 << 20) & !(SIZE - 1)
        } else { 64 << 20 };
        space.heap_limit = (heap + heap_budget).min(space.stack_floor);
        let extra = (space.stack_floor - space.heap_limit).saturating_sub(128 << 20);
        space.map_base = space.heap_limit + gap(extra.min(16 << 20), SIZE);
        let (sp, fs) = space.init_thread_tls(top)?;
        // A SysV-aligned stack for a freestanding C entry function. There
        // is no caller: applications terminate through the exit syscall.
        return Ok(ImageStart { space, entry, sp, fs });
    }
    space.heap_limit = (heap + (64 << 20)).min(space.stack_floor);
    space.map_base = space.heap_limit + gap((space.stack_floor - space.heap_limit).min(16 << 20), SIZE);
    let entropy = top - 16;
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
    Ok(ImageStart { space, entry, sp, fs: 0 })
}

#[cfg(feature = "native-run")]
pub fn boot(zenapp: bool) {
    let check_frames = limine::cmdline().split_ascii_whitespace().any(|arg| arg == "coretest");
    // Measure both sides with an empty clean LRU. A disk fill by a worker
    // can otherwise legitimately retain whole per-CPU allocation arenas.
    if check_frames { crate::fs::reclaim_clean(); }
    crate::allocator::reclaim();
    let before = crate::paging::available();
    let run = || if zenapp {
        zen_threads::Group::load("native").map(|group| group.run())
    } else {
        zen_threads::Group::compatibility().map(|group| group.run())
    };
    #[cfg(not(feature = "installed-system"))]
    let result = if check_frames && zenapp &&
        limine::cmdline().split_ascii_whitespace().any(|arg| arg == "profiletest") {
        crate::fs::test_account(run)
    } else { run() };
    #[cfg(feature = "installed-system")]
    let result = run();
    swap::reap();
    if check_frames {
        let bytes = crate::fs::reclaim_clean();
        if bytes != 0 {
            log::serial_puts("[memory] post-run clean ext4 bytes=");
            log::serial_put_dec(bytes as u64);
            log::serial_puts("\n");
        }
    }
    crate::allocator::reclaim();
    if check_frames {
        let after = crate::paging::available();
        log::serial_puts("[memory] native frames before=");
        log::serial_put_dec(before as u64);
        log::serial_puts(" after=");
        log::serial_put_dec(after as u64);
        log::serial_puts("\n");
    }
    log::serial_puts("[runelf] ");
    match result {
        Ok(status) => { log::serial_puts("status="); log::serial_put_dec(status); }
        Err(reason) => log::serial_puts(reason),
    }
    log::serial_puts("\n");
}

/// Validate return state before either ABI can resume a CPL3 context.
pub fn trap(user: &mut interrupt::UserFrame, _fx: &mut crate::cpu::State) -> bool {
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
        if user.regs.vector < 32 || matches!(user.regs.vector, 32 | 242 | 243 | 256)
        {
            ipc::capture(user, _fx);
        }
        // Other IRQs belong to the device or IPI handler, even while the
        // BSP happens to be running another thread group.
        return false;
    }
    #[cfg(feature = "native-run")]
    { zen_threads::trap(user, _fx) }
    #[cfg(not(feature = "native-run"))]
    { false }
}
