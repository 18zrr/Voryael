//! Two explicitly launch-granted static services. Each owns its user page
//! tables. Run disjoint user slices concurrently, then join on kernel CR3
//! before the BSP broker copies data, parks a receiver or changes a grant.
//! Children have no grant or endpoint. Their owned roots may execute across
//! parent turns, independently of other children and the endpoint pair.
use super::{native_enter, native_finish, Image, NX, PAGE};
use crate::{diagnostics as log, interrupt::UserFrame, limine, paging::Frame, timer};
use crate::process::Lease;
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::{ptr, sync::atomic::{AtomicPtr, Ordering}};
#[path = "service_loan.rs"]
mod service_loan;
use service_loan::Mailbox;

const BASE: usize = super::BASE as usize;
const REGION: usize = 512 * PAGE;
pub(super) const MAX_MESSAGE: usize = 128;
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
    } else if matches!(user.regs.vector, 242 | 243) {
        crate::smp::device_eoi();
    }
    // The owner registered its local, live output before entering CPL3.
    // native_finish never returns to the interrupted RSP0 stack.
    unsafe {
        let output = &mut *CAPTURE[crate::cpu::slot()].load(Ordering::Relaxed);
        let fault = if user.regs.vector == 14 { crate::page_table::fault_address() } else { 0 };
        crate::cpu::copy_state(&mut output.fx, fx);
        output.user = *user;
        output.fault = fault;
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
        let status = native_enter(entry, sp, root, if resume { output as usize } else { 0 });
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
    stack_pt: Frame,
    base: usize,
    top: usize,
    private: Vec<(usize, Frame)>,
}

impl Pages {
    fn new(base: usize, top: usize) -> Result<Self, &'static str> {
        let frame = || Frame::allocate().ok_or("no frames");
        let (root, pdpt, pd, pt) = (frame()?, frame()?, frame()?, frame()?);
        let stack_pt = frame()?;
        assert!(base >= BASE && base.is_multiple_of(REGION) && base + REGION <= top - REGION);
        assert!(top <= 1 << 30 && (top - 18 * PAGE) / REGION == (top - 1) / REGION);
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
            // Services copy through owned frames and need no native window.
            super::window::supervisor_entries(parent, root.pointer().cast(), None);
            root.pointer().cast::<usize>().write(pdpt.physical() | 7);
            pdpt.pointer().cast::<usize>().write(pd.physical() | 7);
            pd.pointer()
                .cast::<usize>()
                .add(base >> 21)
                .write(pt.physical() | 7);
            pd.pointer().cast::<usize>().add((top - 1) >> 21).write(stack_pt.physical() | 7);
        }
        Ok(Self {
            root,
            _pdpt: pdpt,
            _pd: pd,
            pt,
            stack_pt,
            base,
            top,
            private: Vec::new(),
        })
    }

    fn shared(&self) -> usize { self.top - 18 * PAGE }

    fn entry(&self, addr: usize) -> Option<*mut u64> {
        let table = if (self.base..self.base + REGION).contains(&addr) {
            &self.pt
        } else if (self.shared()..self.top).contains(&addr) {
            &self.stack_pt
        } else { return None };
        Some(unsafe { table.pointer().cast::<u64>().add(addr % REGION / PAGE) })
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
        let pte = self.entry(self.shared()).unwrap();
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

    fn load(&mut self, img: &Image, bias: u64) -> Result<(), &'static str> {
        if img.interpreter.is_some() || img.entry == 0 {
            return Err("service requires a static executable");
        }
        for segment in img.segments() {
            let range = segment.range();
            if bias + range.start < self.base as u64 || bias + range.end > (self.base + REGION) as u64 {
                return Err("service too large");
            }
            let flags =
                (if segment.flags & 1 == 0 { NX } else { 0 }) | u64::from(segment.flags & 2);
            for address in range.step_by(PAGE) {
                segment.load_page(address, self.allocate((bias + address) as usize, flags)?)?;
            }
        }
        if img.position_independent {
            for (addr, value) in img.relative_relocations(bias)? {
                self.transfer(addr as usize, &mut value.to_le_bytes(), true)
                    .map_err(|_| "invalid service relocation")?;
            }
            for offset in img.relro()?.step_by(PAGE) {
                let pte = self.entry((bias + offset) as usize).ok_or("invalid service RELRO")?;
                unsafe { pte.write(pte.read() & !2); }
            }
        }
        // One absent guard between the grant slot and 64 KiB user stack.
        for addr in (self.top - 16 * PAGE..self.top).step_by(PAGE) {
            self.allocate(addr, NX | 2)?;
        }
        Ok(())
    }

    /// Copy only private descriptors. Grants, device rights and endpoint
    /// queues never cross this boundary. Commit the parent downgrade last.
    fn fork(&mut self) -> Result<Self, &'static str> {
        let mut child = Self::new(self.base, self.top)?;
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

    /// The broker owns this inactive page table. A running sibling can only
    /// read a shared COW frame; write faults return its root to the broker.
    /// The next CR3 installation invalidates translations.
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
        if addr < self.base || end > self.top {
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
pub(super) struct Message {
    pub(super) len: usize,
    pub(super) bytes: [u8; MAX_MESSAGE],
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
    elapsed: u64,
    migrated: bool,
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

    /// Only transfer services, never foreground pipe, device, stream or FS references.
    fn batch<const N: usize>(actors: [Option<&mut Self>; N]) -> ([Option<u64>; N], u32) {
        crate::smp::scoped(actors, |s| (s.affinity, s.last_cpu), Self::slice)
    }

    /// Only the exclusive holder of this service may install its CR3.
    /// Returns to the worker root before publishing the context or a failure.
    fn slice(&mut self) -> u64 {
        let cpu = crate::cpu::slot();
        self.migrated = self.saved.is_some() && self.last_cpu != cpu;
        self.last_cpu = cpu;
        assert_ne!(self.affinity & (1 << self.last_cpu), 0);
        let resume = self.saved.is_some();
        let frame = self.saved.get_or_insert_with(|| Context {
            fx: [0; 832], user: UserFrame::default(), fault: 0,
        });
        let root = self.pages.root.physical() as u64;
        let start = crate::task::timestamp();
        let status = unsafe { captured(self.entry, self.pages.top as u64 - 8, root, frame, resume, &mut 0) };
        self.elapsed = crate::task::timestamp().saturating_sub(start);
        status
    }

    fn load(index: usize) -> Result<Self, &'static str> {
        Self::from_bytes(limine::module_bytes(index).ok_or("missing service ELF")?)
    }

    fn from_bytes(bytes:&[u8]) -> Result<Self,&'static str>{
        use crate::random::gap;
        let image = Image::parse(bytes)?;
        // Two sparse page tables suffice even when the code and stack are
        // hundreds of MiB apart. ET_EXEC retains its original link address.
        let base = if image.position_independent {
            let align = image.load_alignment().max(REGION as u64);
            if align > 512 << 20 { return Err("service alignment too large"); }
            (super::BASE.next_multiple_of(align) + gap(256 << 20, align)) as usize
        } else { BASE };
        let (bias, _) = super::placement(&image, base as u64, (base + REGION) as u64, REGION as u64)?;
        let top = (1 << 30) - gap(128 << 20, REGION as u64) as usize
            - gap((REGION - 18 * PAGE) as u64, PAGE as u64) as usize;
        let mut pages = Pages::new(base, top)?;
        pages.load(&image, bias)?;
        Ok(Self {
            pages,
            entry: image.entry + bias,
            saved: None,
            inbox: VecDeque::new(),
            waiting: false,
            events: 0,
            event_wait: None,
            grant: false,
            affinity: crate::smp::online_mask(),
            last_cpu: 0,
            elapsed: 0,
            migrated: false,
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
#[cfg(feature = "installed-system")]
#[path = "scene.rs"]
pub(crate) mod scene;

struct Pair {
    services: [Option<Service>; 2],
    shared: Option<Frame>,
    children: [Children; 2],
    owners: [Lease; 2],
    capacity: usize,
    turn: u64,
}

#[derive(Default)]
struct Children {
    entries: Vec<Child>,
    peak: usize,
    concurrent: usize,
    remote: usize,
    parent_turns: usize,
}

struct Child {
    // Drop an outstanding root before its process lease on parent exit.
    mailbox: Mailbox,
    owner: Lease,
    live: Option<Box<Service>>,
    status: Option<i64>,
    waiting: bool,
    last_turn: u64,
}

impl Drop for Child {
    fn drop(&mut self) {
        // Parent exit and pair timeouts can bypass wait_or_signal. Account
        // for even a cancelled slice before destroying its process lease.
        if self.status.is_none() { self.exit(137); }
    }
}

impl Child {
    fn exit(&mut self, status: i64) {
        if let Some(root) = self.mailbox.cancel() {
            self.owner.account(1, root.elapsed, u64::from(root.migrated));
        }
        self.live = None;
        self.owner.exit();
        self.status = Some(status);
    }

    fn retire(&mut self, result: u64) {
        let child = self.live.as_mut().expect("completed child loan");
        let owner = &self.owner;
        owner.account(1, child.elapsed, u64::from(child.migrated));
        if result != SLICE { self.exit(result as i64); return; }
        let ctx = child.saved.as_mut().unwrap();
        if child.pages.resolve(ctx) { return; }
        let f = &mut ctx.user.regs;
        let status = match f.vector {
            32 | 242 | 243 => return,
            256 if f.rax == 1 => (f.rdi & 255) as i64,
            256 => {
                f.rax = match f.rax {
                    0 => 1,
                    17 => owner.id() as i64,
                    86 => owner.info().parent as i64,
                    103 => owner.info().group as i64,
                    104 => owner.info().session as i64,
                    97 => child.affinity.into(),
                    98 => match crate::smp::affinity(f.rdi) {
                        Ok(mask) => { child.affinity = mask; 0 }
                        Err(e) => e,
                    },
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

impl Children {
    fn fork(&mut self, parent: &Lease, service: &mut Service, turn: u64) -> i64 {
        if self.entries.try_reserve(1).is_err() { return -12; }
        let Ok(owner) = parent.fork() else { return -11 };
        let Some(mailbox) = Mailbox::new() else { return -12 };
        let Ok(pages) = service.pages.fork() else { return -12 };
        let mut saved = service.saved.unwrap();
        saved.user.regs.rax = 0;
        let pid = owner.id() as i64;
        let Ok(child) = super::zen_threads::boxed(Service {
            pages, entry: service.entry, saved: Some(saved), inbox: VecDeque::new(),
            waiting: false, grant: false, events: 0, event_wait: None,
            affinity: service.affinity, last_cpu: service.last_cpu, elapsed: 0, migrated: false,
        }) else { return -12 };
        self.entries.push(Child { mailbox, owner, live: Some(child), status: None,
            waiting: false, last_turn: turn });
        self.peak = self.peak.max(self.entries.len());
        pid
    }

    fn wait_or_signal(&mut self, call: u64, pid: u64, arg: u64) -> i64 {
        let Ok(i) = self.entries.binary_search_by_key(&pid, |c| u64::from(c.owner.id())) else {
            return -10;
        };
        let child = &mut self.entries[i];
        if call == 89 {
            if child.status.is_some() { return -3; }
            if !matches!(arg, 9 | 15) { return -22; }
            child.exit(128 + arg as i64);
            return 0;
        }
        if arg > 1 { return -22; }
        if let Some(code) = child.status {
            self.entries.remove(i);
            return code;
        }
        child.waiting = arg == 0;
        -11
    }

    fn collect(&mut self) {
        for child in &mut self.entries {
            if let Some((root, status)) = child.mailbox.collect() {
                child.live = Some(root);
                child.retire(status);
            }
        }
    }

    fn in_flight(&self) -> bool {
        self.entries.iter().any(|e| e.live.is_none() && e.status.is_none())
    }

    fn resume(&mut self, service: &mut Service) -> bool {
        let Some(i) = self.entries.iter().position(|c| c.waiting) else { return true };
        let Some(code) = self.entries[i].status else { return false };
        service.saved.as_mut().unwrap().user.regs.rax = code as u64;
        self.entries.remove(i);
        true
    }
}

impl Pair {
    /// All children compete in one election, including siblings of a
    /// different endpoint pinned to the same CPU. Always dispatch the
    /// oldest eligible child first. A placement on another CPU must not
    /// reset its position. New forks enter behind existing waiters.
    fn advance_children(&mut self) -> bool {
        use crate::scheduler::{Load, Policy, Wave};
        if self.children.iter().all(|c| c.entries.is_empty()) { return false; }
        for children in &mut self.children { children.collect(); }
        let mut wave = Wave::new(crate::smp::available_mask());
        let mut load = Load::default();
        let mut order = [(0usize, 0usize); crate::cpu::LIMIT];
        let mut count = 0;
        let mut last = None;
        // Each pass consumes a CPU. Earlier winners can move without
        // losing their place in the dispatch order.
        while wave.free() != 0 {
            let mut reserved = 0;
            let mut oldest = None;
            for (p, children) in self.children.iter().enumerate() {
                for (i, child) in children.entries.iter().enumerate() {
                    let Some(service) = &child.live else { continue };
                    if service.affinity & wave.eligible() == 0 { continue; }
                    let key = (child.last_turn, child.owner.id(), p, i);
                    if last.is_some_and(|previous| key <= previous) { continue; }
                    let mask = service.affinity & wave.free();
                    if mask.is_power_of_two() { reserved |= mask; }
                    if oldest.is_none_or(|other| key < other) { oldest = Some(key); }
                }
            }
            last = oldest;
            let Some((_, _, p, i)) = oldest else { break };
            order[count] = (p, i);
            let mask = self.children[p].entries[i].live.as_ref().unwrap().affinity;
            assert!(wave.admit(count, mask, |slot, mut free| {
                let (p, i) = order[slot];
                let service = self.children[p].entries[i].live.as_ref().unwrap();
                if free & !reserved != 0 { free &= !reserved; }
                if free & !1 != 0 { free &= !1; }
                crate::smp::LAYOUT.place(&mut load, free, service.last_cpu, Policy::Balanced)
            }));
            count += 1;
        }
        let mut local = None;
        let mut dispatched = [0; 2];
        for (slot, &(p, i)) in order[..count].iter().enumerate() {
            let children = &mut self.children[p];
            let child = &mut children.entries[i];
            let cpu = wave.cpu(slot).unwrap();
            if cpu == 0 {
                local = Some((p, i));
            } else if child.mailbox.submit(cpu, &mut child.live) {
                children.remote += 1;
            } else {
                continue;
            }
            self.turn += 1;
            child.last_turn = self.turn;
            dispatched[p] += 1;
        }
        for (c, n) in self.children.iter_mut().zip(dispatched) {
            c.concurrent += usize::from(n > 1);
        }
        if let Some((p, i)) = local {
            let child = &mut self.children[p].entries[i];
            let result = child.live.as_mut().unwrap().slice();
            child.retire(result);
        }
        local.is_some()
    }

    fn call(&mut self, i: usize) -> i64 {
        let endpoint = 1 + i as u64;
        let peer = 1 - i;
        let peer_alive = self.services[peer].is_some();
        let me = self.services[i].as_mut().unwrap();
        let f = me.saved.as_ref().unwrap().user.regs;
        match f.rax {
            0 => 1,
            17 => self.owners[i].id() as i64,
            103 => self.owners[i].info().group as i64,
            104 => self.owners[i].info().session as i64,
            97..=99 => me.placement(f.rax, f.rdi),
            86 => 0,
            87 => self.children[i].fork(&self.owners[i], me, self.turn),
            88 | 89 => self.children[i].wait_or_signal(f.rax, f.rdi, f.rsi),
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
                if other.inbox.len() >= self.capacity {
                    return -11;
                }
                if other.inbox.try_reserve(1).is_err() { return -12; }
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
                if me.pages.map(me.pages.shared(), &frame, NX | 2).is_err() {
                    return -16;
                }
                self.shared = Some(frame);
                let address = me.pages.shared();
                self.services[peer].as_mut().unwrap().grant = true;
                address as i64
            }
            74 => {
                if !me.grant {
                    return -13;
                }
                let frame = self.shared.as_ref().unwrap();
                if me.pages.map(me.pages.shared(), frame, NX).is_err() {
                    return -16;
                }
                me.pages.shared() as i64
            }
            _ => -38,
        }
    }

    fn finish(&mut self, i: usize, status: u64) {
        self.children[i].entries.clear();
        self.services[i] = None;
        self.owners[i].exit();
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
            let completed = crate::smp::completions();
            let local_work = self.advance_children();
            for i in 0..2 {
                let peer_alive = self.services[1 - i].is_some();
                let Some(service) = self.services[i].as_mut() else {
                    continue;
                };
                let children = &mut self.children[i];
                if !children.resume(service) { continue; }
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
                if children.in_flight() { children.parent_turns += 1; }
            }
            if timer::ticks() < deadline && !ready.contains(&true) {
                if local_work { continue; }
                if self.children.iter().any(Children::in_flight) {
                    // The AP may publish before we get to HLT. Its wake
                    // follows publication and release of its busy bit.
                    let tick = timer::ticks();
                    crate::task::idle_until_event(|| Mailbox::returned()
                        || crate::smp::completions() != completed || timer::ticks() != tick);
                    continue;
                }
                // A just-collected AP can still be releasing its busy bit.
                let eligible = self.children.iter().flat_map(|c| &c.entries)
                    .filter_map(|e| e.live.as_ref()).fold(0, |mask, s| mask | s.affinity);
                if eligible != 0 {
                    crate::task::idle_until_event(|| crate::smp::available_mask() & eligible != 0
                        || timer::ticks() >= deadline);
                    continue;
                }
            }
            if timer::ticks() < deadline && !ready.contains(&true)
                && self.services.iter().flatten().any(|s| s.event_wait.is_some_and(|(_, t)| t < deadline)) {
                // Only a timer can make progress until a parked peer wakes.
                // BSP boot broker, kernel root, interrupts on and no locks.
                let tick = timer::ticks();
                crate::task::idle_until_event(|| timer::ticks() != tick);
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
                self.owners[i].account(1, service.elapsed, u64::from(service.migrated));
                let ctx = service.saved.as_ref().unwrap();
                match ctx.user.regs.vector {
                    32 | 242 | 243 => {}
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
        for children in &self.children {
            if children.peak > 0 {
                log::serial_puts("[ipc] child peak=");
                log::serial_put_dec(children.peak as u64);
                log::serial_puts(" concurrent waves=");
                log::serial_put_dec(children.concurrent as u64);
                log::serial_puts(" remote=");
                log::serial_put_dec(children.remote as u64);
                log::serial_puts(" parent turns with child loan=");
                log::serial_put_dec(children.parent_turns as u64);
                log::serial_puts("\n");
            }
        }
    }
}

/// Boot-only launcher; both modules and all grants are explicitly selected.
pub(crate) fn boot() {
    let check_frames = limine::cmdline().split_ascii_whitespace().any(|s| s == "coretest");
    if check_frames { crate::allocator::reclaim(); }
    let before = crate::paging::available();
    let result = (|| {
        let mut pair = Pair {
            services: [Some(Service::load(0)?), Some(Service::load(1)?)],
            shared: None,
            children: Default::default(),
            capacity: crate::process::limits().paired_messages,
            turn: 0,
            owners: [Lease::new("sender", 0, super::identity())?,
                     Lease::new("receiver", 0, super::identity())?],
        };
        pair.run();
        Ok::<(), &'static str>(())
    })();
    // Dropping the pair waits for each root. Also retire the last AP's
    // mailbox reference before measuring free frames or launching a job.
    crate::smp::drain();
    assert!(!Mailbox::returned());
    if check_frames {
        crate::allocator::reclaim();
        log::serial_puts("[memory] service frames before=");
        log::serial_put_dec(before as u64);
        log::serial_puts(" after=");
        log::serial_put_dec(crate::paging::available() as u64);
        log::serial_puts("\n");
    }
    if let Err(e) = result {
        log::serial_puts("[ipc] ");
        log::serial_puts(e);
        log::serial_puts("\n");
    }
}
