//! Two explicitly launch-granted static services. Each owns its user page
//! tables. A syscall or PIT tick returns to the BSP broker before it copies
//! data, parks a receiver, or enters another address space.
use super::{enter, native_finish, Image, NX, PAGE};
use crate::{diagnostics as log, interrupt::UserFrame, limine, paging::Frame, timer};
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::{
    mem::MaybeUninit,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};

const BASE: usize = 0x400000;
const END: usize = BASE + 512 * PAGE;
const SHARED: usize = END - 18 * PAGE;
const CAPACITY: usize = 8;
const MAX_MESSAGE: usize = 128;
const SLICE: u64 = 516;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub(super) struct Context {
    pub(super) fx: [u8; 512],
    pub(super) user: UserFrame,
}
static mut CAPTURE: MaybeUninit<Context> = MaybeUninit::uninit();
static ACTIVE: AtomicBool = AtomicBool::new(false);

pub(super) fn capturing() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub(super) fn capture(user: &UserFrame, fx: &[u8; 512]) -> ! {
    if user.regs.vector == 32 {
        timer::tick();
        unsafe {
            crate::io::outb(0x20, 0x20);
        }
    }
    // The syscall stub and PIT entry share a single BSP RSP0 stack. Copy
    // its frame into private supervisor storage before switching actors.
    unsafe {
        ptr::addr_of_mut!(CAPTURE).write(MaybeUninit::new(Context {
            fx: *fx,
            user: *user,
        }));
        native_finish(SLICE)
    }
}

struct Pages {
    root: Frame,
    _pdpt: Frame,
    _pd: Frame,
    pt: Frame,
    private: Vec<Frame>,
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

    fn allocate(&mut self, addr: usize, flags: u64) -> Result<&mut [u8; PAGE], &'static str> {
        self.private
            .try_reserve(1)
            .map_err(|_| "no frame metadata")?;
        let frame = Frame::allocate().ok_or("no frames")?;
        self.map(addr, &frame, flags)?;
        let p = frame.pointer();
        self.private.push(frame);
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
    grant: bool,
}

impl Service {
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
            grant: false,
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
}

impl Pair {
    fn call(&mut self, i: usize, ctx: &Context) -> i64 {
        let f = &ctx.user.regs;
        let endpoint = 1 + i as u64;
        let peer = 1 - i;
        let peer_alive = self.services[peer].is_some();
        let me = self.services[i].as_mut().unwrap();
        match f.rax {
            0 => 1,
            17 => endpoint as i64,
            70 => endpoint as i64,
            71..=74 if f.rdi != endpoint => -9,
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
        self.services[i] = None;
        log::serial_puts("[ipc] service=");
        log::serial_put_dec((i + 1) as u64);
        log::serial_puts(" status=");
        log::serial_put_dec(status);
        log::serial_puts("\n");
    }

    fn run(&mut self) {
        let deadline = timer::ticks() + 3000;
        while self.services.iter().any(Option::is_some) {
            let mut progress = false;
            for i in 0..2 {
                let peer_alive = self.services[1 - i].is_some();
                let Some(service) = self.services[i].as_mut() else {
                    continue;
                };
                if service.waiting {
                    if service.inbox.is_empty() && peer_alive {
                        continue;
                    }
                    let f = service.saved.as_ref().unwrap().user.regs;
                    service.waiting = false;
                    let result = service.receive(f.rsi as usize, f.rdx as usize, peer_alive, false);
                    service.saved.as_mut().unwrap().user.regs.rax = result as u64;
                }
                progress = true;
                // Assembly restores the snapshot but does not keep its address.
                let resume = service
                    .saved
                    .as_mut()
                    .map_or(0, |c| c as *mut Context as usize);
                super::USER_FS.store(0, Ordering::Relaxed);
                ACTIVE.store(true, Ordering::Relaxed);
                let status = enter(
                    (
                        service.entry,
                        END as u64 - 8,
                        service.pages.root.physical() as u64,
                    ),
                    true,
                    resume,
                    deadline,
                );
                ACTIVE.store(false, Ordering::Relaxed);
                if status != SLICE {
                    self.finish(i, status);
                    continue;
                }
                let mut ctx = unsafe { (*ptr::addr_of!(CAPTURE)).assume_init_read() };
                match ctx.user.regs.vector {
                    32 => {}
                    256 if ctx.user.regs.rax == 1 => {
                        self.finish(i, ctx.user.regs.rdi & 255);
                        continue;
                    }
                    256 => ctx.user.regs.rax = self.call(i, &ctx) as u64,
                    vector => {
                        crate::crash::application(&ctx.user.regs);
                        self.finish(i, 256 + vector);
                        continue;
                    }
                }
                self.services[i].as_mut().unwrap().saved = Some(ctx);
            }
            if !progress || timer::ticks() >= deadline {
                log::serial_puts("[ipc] deadlock or service timeout; terminating pair\n");
                return;
            }
        }
    }
}

/// Boot-only launcher; both modules and all grants are explicitly selected.
pub(crate) fn boot() {
    let result = (|| {
        let mut pair = Pair {
            services: [Some(Service::load(0)?), Some(Service::load(1)?)],
            shared: None,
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
