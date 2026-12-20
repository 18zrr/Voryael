//! Two explicitly launch-granted static services. Each owns its user page
//! tables. Run disjoint user slices concurrently, then join on kernel CR3
//! before the BSP broker copies data, parks a receiver or changes a grant.
use super::{native_enter, native_finish, Image, NX, PAGE};
use crate::{diagnostics as log, interrupt::UserFrame, limine, paging::Frame, timer};
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::{ptr, sync::atomic::{AtomicPtr, Ordering}};

const BASE: usize = 0x400000;
const END: usize = BASE + 512 * PAGE;
const SHARED: usize = END - 18 * PAGE;
const CAPACITY: usize = 8;
const MAX_MESSAGE: usize = 128;
pub(super) const SLICE: u64 = 516;
const COW: u64 = 1 << 9;

#[repr(C, align(64))]
#[derive(Clone, Copy)]
pub(super) struct Context {
    pub(super) fx: crate::cpu::State,
    pub(super) user: UserFrame,
    pub(super) fault: usize,
}
const _: () = assert!(core::mem::size_of::<UserFrame>() == 176);
const _: () = assert!(core::mem::offset_of!(Context, user) == 832);
static CAPTURE: [AtomicPtr<Context>; crate::cpu::LIMIT] =
    [const { AtomicPtr::new(ptr::null_mut()) }; crate::cpu::LIMIT];

pub(super) fn capturing() -> bool {
    !CAPTURE[crate::cpu::slot()].load(Ordering::Relaxed).is_null()
}

pub(super) fn capture(user: &UserFrame, fx: &crate::cpu::State) -> ! {
    if user.regs.vector == 32 {
        timer::tick();
        crate::interrupt::eoi(32);
    } else if user.regs.vector == 242 {
        crate::smp::device_eoi();
    }
    // The owner registered its local, live output before entering CPL3.
    // native_finish never returns to the interrupted RSP0 stack.
    unsafe {
        let output = CAPTURE[crate::cpu::slot()].load(Ordering::Relaxed);
        let fault = if user.regs.vector == 14 { crate::page_table::fault_address() } else { 0 };
        output.write(Context { fx: *fx, user: *user, fault });
        native_finish(SLICE)
    }
}

/// Run a stopped context until the first trap, with no access to the BSP
/// broker's dispatcher. The caller has sole ownership of the user root and
/// the aligned register buffer. IRET consumes this buffer before any user
/// trap can run. Capture then copies from the separate CPU-local RSP0 stack
/// directly back into it, rather than passing 1 KiB frames by value.
pub(super) unsafe fn captured(entry: u64, sp: u64, root: u64, frame: &mut Context,
                             resume: bool, user_fs: &mut u64) -> u64 {
    crate::interrupt::without_interrupts(|| {
        let _entry = crate::cpu::Pin::new();
        let output = ptr::from_mut(frame);
        let slot = &CAPTURE[crate::cpu::slot()];
        assert!(slot.swap(output, Ordering::Relaxed).is_null());
        let fs = super::rdmsr(0xc0000100);
        super::wrmsr(0xc0000100, *user_fs);
        super::wrmsr(0xc0000102, 0);
        crate::smp::quantum(true);
        let status = native_enter(entry, sp, root, if resume { output as usize } else { 0 }, None);
        crate::smp::quantum(false);
        *user_fs = super::rdmsr(0xc0000100);
        super::wrmsr(0xc0000100, fs);
        slot.store(ptr::null_mut(), Ordering::Relaxed);
        // Only capture() can return SLICE, after overwriting the whole frame.
        status
    })
}

struct Pages {
    root: Frame,
    _pdpt: Frame,
    _pd: Frame,
    pt: Frame,
    private: Vec<(usize, Frame)>,
}

impl Pages {
    fn new() -> Result<Self, &'static str> {
        let frame = || Frame::allocate().ok_or("no frames");
        let (root, pdpt, pd, pt) = (frame()?, frame()?, frame()?, frame()?);
        unsafe {
            let cr3: usize;
            core::arch::asm!("mov {}, cr3", out(reg) cr3);
            let cr4: usize;
            core::arch::asm!("mov {}, cr4", out(reg) cr4);
            if cr4 & (1 << 12) != 0 {
                return Err("unsupported paging level");
            }
            let parent =
                ((cr3 & 0x000f_ffff_ffff_f000) + limine::hhdm_offset() as usize) as *const u64;
            for i in 256..512 {
                root.pointer()
                    .cast::<u64>()
                    .add(i)
                    .write(parent.add(i).read() & !4);
            }
            root.pointer().cast::<usize>().write(pdpt.physical() | 7);
            pdpt.pointer().cast::<usize>().write(pd.physical() | 7);
            pd.pointer()
                .cast::<usize>()
                .add(BASE >> 21)
                .write(pt.physical() | 7);
        }
        Ok(Self {
            root,
            _pdpt: pdpt,
            _pd: pd,
            pt,
            private: Vec::new(),
        })
    }

    fn entry(&self, addr: usize) -> Option<*mut u64> {
        if !(BASE..END).contains(&addr) {
            return None;
        }
        Some(unsafe { self.pt.pointer().cast::<u64>().add((addr - BASE) / PAGE) })
    }

    fn map(&mut self, addr: usize, frame: &Frame, flags: u64) -> Result<(), &'static str> {
        let entry = self.entry(addr).ok_or("page outside service region")?;
        if !addr.is_multiple_of(PAGE) || unsafe { entry.read() } != 0 {
            return Err("overlapping service page");
        }
        unsafe {
            entry.write(frame.physical() as u64 | flags | 5);
        }
        Ok(())
    }

    fn revoke(&mut self, frame: &Frame) {
        // Both service roots are inactive at this broker boundary. PGE and
        // PCID are off, so no translation can outlive the next CR3 install.
        let pte = self.entry(SHARED).unwrap();
        unsafe {
            let old = pte.read();
            if old != 0 {
                assert_eq!(old & 0x000f_ffff_ffff_f000, frame.physical() as u64);
                pte.write(0);
            }
        }
    }

    fn allocate(&mut self, addr: usize, flags: u64) -> Result<&mut [u8; PAGE], &'static str> {
        self.private
            .try_reserve(1)
            .map_err(|_| "no frame metadata")?;
        let frame = Frame::allocate().ok_or("no frames")?;
        self.map(addr, &frame, flags)?;
        let p = frame.pointer();
        self.private.push((addr, frame));
        Ok(unsafe { &mut *p.cast() })
    }

    fn load(&mut self, img: &Image) -> Result<(), &'static str> {
        if img.interpreter.is_some() || img.position_independent || img.entry == 0 {
            return Err("service requires static ET_EXEC");
        }
        for segment in img.segments() {
            let range = segment.range();
            if range.start < BASE as u64 || range.end > SHARED as u64 {
                return Err("service too large");
            }
            let flags =
                (if segment.flags & 1 == 0 { NX } else { 0 }) | u64::from(segment.flags & 2);
            for address in range.step_by(PAGE) {
                segment.load_page(address, self.allocate(address as usize, flags)?)?;
            }
        }
        // One absent guard between the grant slot and 64 KiB user stack.
        for addr in (END - 16 * PAGE..END).step_by(PAGE) {
            self.allocate(addr, NX | 2)?;
        }
        Ok(())
    }

    /// Copy only private descriptors. Grants, device rights and endpoint
    /// queues never cross this boundary. Commit the parent downgrade last.
    fn fork(&mut self) -> Result<Self, &'static str> {
        let mut child = Self::new()?;
        child.private.try_reserve_exact(self.private.len()).map_err(|_| "no fork metadata")?;
        for (addr, frame) in &self.private {
            let pte = unsafe { self.entry(*addr).unwrap().read() };
            let flags = (pte & NX) | if pte & (COW | 2) != 0 { COW } else { 0 };
            let shared = frame.share().ok_or("too many frame owners")?;
            child.map(*addr, &shared, flags)?;
            child.private.push((*addr, shared));
        }
        for (addr, _) in &self.private {
            let p = self.entry(*addr).unwrap();
            unsafe {
                let old = p.read();
                if old & 2 != 0 { p.write((old & !2) | COW); }
            }
        }
        Ok(child)
    }

    /// The broker owns both inactive page tables. The next CR3 installation
    /// invalidates translations; never promote code or a read-only grant.
    fn private_write(&mut self, addr: usize) -> Result<(), i64> {
        let page = addr & !(PAGE - 1);
        let pte = self.entry(page).ok_or(-14i64)?;
        let old = unsafe { pte.read() };
        if old & 7 == 7 { return Ok(()); }
        if old & (COW | NX | 7) != COW | NX | 5 { return Err(-14); }
        let (_, owner) = self.private.iter_mut().find(|(a, _)| *a == page).ok_or(-14i64)?;
        if owner.exclusive() {
            // The other address space exited or already copied this page.
            unsafe { pte.write((old & !COW) | 2) };
            return Ok(());
        }
        let copy = Frame::allocate().ok_or(-12i64)?;
        unsafe {
            copy.pointer().copy_from_nonoverlapping(owner.pointer(), PAGE);
            pte.write(copy.physical() as u64 | NX | 7);
        }
        *owner = copy;
        Ok(())
    }

    fn resolve(&mut self, ctx: &Context) -> bool {
        ctx.user.regs.vector == 14 && ctx.user.regs.error_code == 7
            && self.entry(ctx.fault).is_some_and(|p| unsafe { p.read() } & COW != 0)
            && self.private_write(ctx.fault).is_ok()
    }

    // Validate every fragment before copying, including the second page of
    // a straddling message. No app can change its mappings during the copy.
    fn transfer(&self, addr: usize, bytes: &mut [u8], out: bool) -> Result<(), i64> {
        let end = addr.checked_add(bytes.len()).ok_or(-14i64)?;
        if addr < BASE || end > END {
            return Err(-14);
        }
        let mut pieces = [(ptr::null_mut::<u8>(), 0usize); 2];
        let mut cursor = addr;
        for piece in &mut pieces {
            if cursor == end {
                break;
            }
            let pte = unsafe { self.entry(cursor).ok_or(-14i64)?.read() };
            let mask = if out { 7 } else { 5 };
            if pte & mask != mask {
                return Err(-14);
            }
            let off = cursor % PAGE;
            let n = (end - cursor).min(PAGE - off);
            *piece = (
                ((pte & 0x000f_ffff_ffff_f000) + limine::hhdm_offset() + off as u64) as *mut u8,
                n,
            );
            cursor += n;
        }
        if cursor != end {
            return Err(-14);
        }
        let mut pos = 0;
        for (page, n) in pieces {
            if n == 0 {
                break;
            }
            unsafe {
                if out {
                    ptr::copy_nonoverlapping(bytes.as_ptr().add(pos), page, n);
                } else {
                    ptr::copy_nonoverlapping(page, bytes.as_mut_ptr().add(pos), n);
                }
            }
            pos += n;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Message {
    len: usize,
    bytes: [u8; MAX_MESSAGE],
}

struct Service {
    pages: Pages,
    entry: u64,
    saved: Option<Context>,
    inbox: VecDeque<Message>,
    waiting: bool,
    events: u32,
    event_wait: Option<(u32, u64)>,
    grant: bool,
    affinity: u32,
    last_cpu: usize,
}

impl Service {
    // Coalesce repeated notifications. Observing an interest consumes
    // only those bits, leaving unrelated notifications pending.
    fn events(&mut self, mask: u32, deadline: u64, peer_alive: bool) -> Option<i64> {
        let ready = self.events & mask;
        if ready != 0 {
            self.events &= !ready;
            Some(ready.into())
        } else if !peer_alive {
            Some(-32)
        } else if deadline == 0 {
            Some(-11)
        } else if timer::ticks() >= deadline {
            Some(-110)
        } else {
            None
        }
    }

    fn placement(&mut self, number: u64, arg: u64) -> i64 {
        match number {
            97 => self.affinity.into(),
            98 => {
                let Ok(allowed) = crate::smp::affinity(arg) else { return -22 };
                self.affinity = allowed;
                0
            }
            99 => self.last_cpu as i64,
            _ => -38,
        }
    }

    fn dispatch(&mut self) -> u64 {
        if self.affinity & 1 != 0 { return self.slice(); }
        Self::batch([Some(self)]).0[0].unwrap()
    }

    /// Only transfer services, never foreground Rc, device, stream or FS references.
    fn batch<const N: usize>(actors: [Option<&mut Self>; N]) -> ([Option<u64>; N], u32) {
        crate::smp::scoped(actors, |s| s.affinity, Self::slice)
    }

    /// Only the exclusive holder of this service may install its CR3.
    /// Returns to the worker root before publishing the context or a failure.
    fn slice(&mut self) -> u64 {
        self.last_cpu = crate::cpu::slot();
        assert_ne!(self.affinity & (1 << self.last_cpu), 0);
        let resume = self.saved.is_some();
        let frame = self.saved.get_or_insert_with(|| Context {
            fx: [0; 832], user: UserFrame::default(), fault: 0,
        });
        let root = self.pages.root.physical() as u64;
        unsafe { captured(self.entry, END as u64 - 8, root, frame, resume, &mut 0) }
    }

    fn load(index: usize) -> Result<Self, &'static str> {
        Self::from_bytes(limine::module_bytes(index).ok_or("missing service ELF")?)
    }

    fn from_bytes(bytes:&[u8]) -> Result<Self,&'static str>{
        let image = Image::parse(bytes)?;
        let mut pages = Pages::new()?;
        pages.load(&image)?;
        let mut inbox = VecDeque::new();
        inbox
            .try_reserve_exact(CAPACITY)
            .map_err(|_| "no queue memory")?;
        Ok(Self {
            pages,
            entry: image.entry,
            saved: None,
            inbox,
            waiting: false,
            events: 0,
            event_wait: None,
            grant: false,
            affinity: crate::smp::online_mask(),
            last_cpu: 0,
        })
    }

    fn receive(&mut self, addr: usize, size: usize, peer_alive: bool, block: bool) -> i64 {
        let Some(mut message) = self.inbox.front().copied() else {
            if !peer_alive {
                return 0;
            }
            self.waiting = block;
            return -11;
        };
        if message.len > size {
            return -28;
        }
        let Some(last) = addr.checked_add(message.len - 1) else { return -14 };
        for p in [addr, last] {
            if let Err(e) = self.pages.private_write(p) { return e; }
        }
        if let Err(e) = self
            .pages
            .transfer(addr, &mut message.bytes[..message.len], true)
        {
            return e;
        }
        self.inbox.pop_front();
        message.len as i64
    }
}

#[cfg(feature="installed-system")]
#[path="foreground.rs"]
pub(crate) mod foreground;

struct Pair {
    services: [Option<Service>; 2],
    shared: Option<Frame>,
    children: [Child; 2],
    next_pid: i64,
}

#[derive(Default)]
struct Child {
    pid: i64,
    live: Option<Service>,
    status: Option<i64>,
    waiting: bool,
}

impl Child {
    fn exit(&mut self, status: i64) {
        self.live = None;
        self.status = Some(status);
    }

    fn tick(&mut self, parent: usize) {
        let Some(child) = self.live.as_mut() else { return };
        if child.dispatch() != SLICE { self.exit(256); return; }
        let ctx = child.saved.as_mut().unwrap();
        if child.pages.resolve(ctx) { return; }
        let f = &mut ctx.user.regs;
        let status = match f.vector {
            32 | 242 => return,
            256 if f.rax == 1 => (f.rdi & 255) as i64,
            256 => {
                f.rax = match f.rax {
                    0 => 1,
                    17 => self.pid,
                    86 => parent as i64 + 1,
                    97 => child.affinity.into(),
                    99 => child.last_cpu as i64,
                    _ => -38,
                } as u64;
                return;
            }
            v => 256 + v as i64,
        };
        self.exit(status);
    }
}

impl Pair {
    fn call(&mut self, i: usize) -> i64 {
        let endpoint = 1 + i as u64;
        let peer = 1 - i;
        let peer_alive = self.services[peer].is_some();
        let me = self.services[i].as_mut().unwrap();
        let f = me.saved.as_ref().unwrap().user.regs;
        match f.rax {
            0 => 1,
            17 => endpoint as i64,
            97..=99 => me.placement(f.rax, f.rdi),
            86 => 0,
            87 => {
                if self.children[i].pid != 0 { return -11; }
                let Ok(pages) = me.pages.fork() else { return -12 };
                let mut saved = me.saved.unwrap();
                saved.user.regs.rax = 0;
                let pid = self.next_pid;
                self.next_pid += 1;
                self.children[i] = Child {
                    pid,
                    live: Some(Service { pages, entry: me.entry, saved: Some(saved),
                        inbox: VecDeque::new(), waiting: false, grant: false,
                        events: 0, event_wait: None,
                        affinity: me.affinity, last_cpu: me.last_cpu }),
                    ..Child::default()
                };
                pid
            }
            88 | 89 => {
                let child = &mut self.children[i];
                if child.pid == 0 || f.rdi != child.pid as u64 { return -10; }
                if f.rax == 88 && f.rsi > 1 { return -22; }
                if f.rax == 89 {
                    if child.live.is_none() { return -3; }
                    if !matches!(f.rsi, 9 | 15) { return -22; }
                    child.exit(128 + f.rsi as i64);
                    return 0;
                }
                if let Some(code) = child.status {
                    *child = Child::default();
                    return code;
                }
                child.waiting = f.rsi == 0;
                -11
            }
            70 => endpoint as i64,
            71..=74 | 100..=102 if f.rdi != endpoint => -9,
            100 | 101 => {
                let Ok(mask) = u32::try_from(f.rsi) else { return -22 };
                if mask == 0 { return -22; }
                if f.rax == 100 {
                    let Some(other) = self.services[peer].as_mut() else { return -32 };
                    other.events |= mask;
                    return 0;
                }
                if let Some(value) = me.events(mask, f.rdx, peer_alive) { return value; }
                me.event_wait = Some((mask, f.rdx));
                -11
            }
            102 if i != 0 => -13,
            102 => {
                let Some(frame) = self.shared.take() else { return -9 };
                for service in self.services.iter_mut().flatten() {
                    service.pages.revoke(&frame);
                    service.grant = false;
                }
                0
            }
            71 => {
                if !peer_alive {
                    return -32;
                }
                let len = f.rdx as usize;
                if !(1..=MAX_MESSAGE).contains(&len) {
                    return -22;
                }
                let mut msg = Message {
                    len,
                    bytes: [0; MAX_MESSAGE],
                };
                if let Err(e) = me
                    .pages
                    .transfer(f.rsi as usize, &mut msg.bytes[..len], false)
                {
                    return e;
                }
                let other = self.services[peer].as_mut().unwrap();
                if other.inbox.len() == CAPACITY {
                    return -11;
                }
                other.inbox.push_back(msg);
                len as i64
            }
            72 => {
                if f.rdx > MAX_MESSAGE as u64 || f.r10 > 1 {
                    return -22;
                }
                me.receive(f.rsi as usize, f.rdx as usize, peer_alive, f.r10 != 0)
            }
            73 if i != 0 => -13,
            73 => {
                if self.shared.is_some() {
                    return -16;
                }
                if !peer_alive {
                    return -32;
                }
                let Some(frame) = Frame::allocate() else {
                    return -12;
                };
                if me.pages.map(SHARED, &frame, NX | 2).is_err() {
                    return -16;
                }
                self.shared = Some(frame);
                self.services[peer].as_mut().unwrap().grant = true;
                SHARED as i64
            }
            74 => {
                if !me.grant {
                    return -13;
                }
                let frame = self.shared.as_ref().unwrap();
                if me.pages.map(SHARED, frame, NX).is_err() {
                    return -16;
                }
                SHARED as i64
            }
            _ => -38,
        }
    }

    fn finish(&mut self, i: usize, status: u64) {
        self.children[i] = Child::default();
        self.services[i] = None;
        log::serial_puts("[ipc] service=");
        log::serial_put_dec((i + 1) as u64);
        log::serial_puts(" status=");
        log::serial_put_dec(status);
        log::serial_puts("\n");
    }

    fn run(&mut self) {
        let deadline = timer::ticks() + 3000;
        let mut placements = 0u32;
        let mut parallel = 0u64;
        while self.services.iter().any(Option::is_some) {
            let mut ready = [false; 2];
            for i in 0..2 {
                let peer_alive = self.services[1 - i].is_some();
                let Some(service) = self.services[i].as_mut() else {
                    continue;
                };
                let child = &mut self.children[i];
                child.tick(i);
                if child.waiting {
                    let Some(status) = child.status else { continue };
                    service.saved.as_mut().unwrap().user.regs.rax = status as u64;
                    *child = Child::default();
                }
                if service.waiting {
                    if service.inbox.is_empty() && peer_alive {
                        continue;
                    }
                    let f = service.saved.as_ref().unwrap().user.regs;
                    service.waiting = false;
                    let result = service.receive(f.rsi as usize, f.rdx as usize, peer_alive, false);
                    service.saved.as_mut().unwrap().user.regs.rax = result as u64;
                }
                if let Some((mask, until)) = service.event_wait {
                    let Some(value) = service.events(mask, until, peer_alive) else { continue };
                    service.event_wait = None;
                    service.saved.as_mut().unwrap().user.regs.rax = value as u64;
                }
                ready[i] = true;
            }
            if timer::ticks() < deadline && !ready.contains(&true)
                && self.children.iter().any(|c| c.live.is_some()) { continue; }
            if timer::ticks() < deadline && !ready.contains(&true)
                && self.services.iter().flatten().any(|s| s.event_wait.is_some_and(|(_, t)| t < deadline)) {
                // Only a timer can make progress until a parked peer wakes.
                // BSP boot broker, kernel root, interrupts on and no locks.
                unsafe { core::arch::asm!("hlt", options(nostack)) };
                continue;
            }
            if !ready.contains(&true) || timer::ticks() >= deadline {
                log::serial_puts("[ipc] deadlock or service timeout; terminating pair\n");
                return;
            }
            let mut results = [0; 2];
            if ready == [true, true] {
                let [a, b] = &mut self.services;
                let (values, mask) = Service::batch([a.as_mut(), b.as_mut()]);
                placements |= if crate::smp::online_mask() == 1 { 1 } else { mask & !1 };
                parallel += u64::from(mask.count_ones() == 2);
                results = values.map(Option::unwrap);
            } else {
                let i = usize::from(ready[1]);
                results[i] = self.services[i].as_mut().unwrap().dispatch();
            }
            // Deterministic broker order, with both page tables now inactive.
            for (i, status) in results.into_iter().enumerate() {
                if !ready[i] { continue; }
                if status != SLICE {
                    self.finish(i, status);
                    continue;
                }
                let service = self.services[i].as_mut().unwrap();
                let ctx = service.saved.as_ref().unwrap();
                match ctx.user.regs.vector {
                    32 | 242 => {}
                    14 if service.pages.resolve(ctx) => {}
                    256 if ctx.user.regs.rax == 1 => {
                        let status = ctx.user.regs.rdi & 255;
                        self.finish(i, status);
                    }
                    256 => {
                        let result = self.call(i);
                        self.services[i].as_mut().unwrap().saved.as_mut().unwrap().user.regs.rax = result as u64;
                    }
                    vector => {
                        crate::crash::application(&ctx.user.regs);
                        self.finish(i, 256 + vector);
                    }
                }
            }
        }
        log::serial_puts("[ipc] parallel slices=");
        log::serial_put_dec(parallel);
        log::serial_puts(" placement mask=");
        log::serial_put_hex(placements.into());
        log::serial_puts("\n");
    }
}

/// Boot-only launcher; both modules and all grants are explicitly selected.
pub(crate) fn boot() {
    let result = (|| {
        let mut pair = Pair {
            services: [Some(Service::load(0)?), Some(Service::load(1)?)],
            shared: None,
            children: Default::default(),
            next_pid: 3,
        };
        pair.run();
        Ok::<(), &'static str>(())
    })();
    if let Err(e) = result {
        log::serial_puts("[ipc] ");
        log::serial_puts(e);
        log::serial_puts("\n");
    }
}
