//! Intel VT-d legacy second-level translation. One root, a context table
//! per bus and a private domain per requester. IOVA == physical address but
//! only issued pages are present. No bypass context, ATS or interrupt remap.
use super::device::{map, wait, Bar, Function, Result};
use crate::{diagnostics as log, limine, paging::Frame, sync::SpinLock};
use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};

static UNIT: SpinLock<Option<Unit>> = SpinLock::new(None);
static BASE: SpinLock<Option<super::dmar::Description>> = SpinLock::new(None);
const TE: u32 = 1 << 31;
const SRTP: u32 = 1 << 30;

pub(crate) fn discover(dmar: Option<&[u8]>, ivrs: bool) {
    if ivrs {
        log::serial_puts("[dma] AMD IVRS; no OS DMA isolation\n");
    } else if let Some(base) = dmar.and_then(super::dmar::unit) {
        *BASE.lock() = Some(base);
    } else {
        log::serial_puts("[dma] no supported DMAR; no OS DMA isolation\n");
    }
}

pub(crate) fn init() {
    let Some(base) = BASE.lock().take() else { return };
    // Only the emulated Q35 root with native, page-owned DMA paths has
    // been qualified. Never take over an unknown firmware DMA topology.
    let mut supported = super::read(0, 0, 0, 0) == 0x29c0_8086
        && core::arch::x86_64::__cpuid(1).ecx & (1 << 31) != 0;
    super::enumerate(|b, s, f, ids, class| {
        if !base.covers(b,s,f) || class >> 8 == 0x0c0300 || class >> 16 == 0x0280
            // ivshmem is a CPU-accessed aperture, not a VirtIO DMA queue.
            || (ids as u16 == 0x1af4 && ids != 0x1110_1af4 && class >> 16 != 0x0200) {
            supported = false;
        }
    });
    if !supported {
        log::serial_puts("[dma] unsupported platform or DMA path; no OS DMA isolation\n");
        return;
    }
    match Unit::start(base.base) {
        Ok(unit) => {
            *UNIT.lock() = Some(unit);
            log::serial_puts("[dma] VT-d translation active, per-requester domains\n");
        }
        Err(e) => {
            log::serial_puts("[dma] no OS DMA isolation: ");
            log::serial_puts(e);
            log::serial_puts("\n");
        }
    }
}

struct Unit {
    regs: Bar,
    iotlb: usize,
    levels: usize,
    root: Frame,
    tables: Vec<Frame>,
    domains: usize,
    pages: usize,
    revoked: usize,
}

// SAFETY: entries are in naturally aligned 4 KiB frames kept alive by
// UNIT, never accessible through a DMA leaf. Only this lock mutates them.
fn entry(base: usize, n: usize) -> *mut u64 {
    assert!(n < 512);
    (base + limine::hhdm_offset() as usize + n * 8) as *mut u64
}
fn load(p: *mut u64) -> usize { unsafe { p.read_volatile() as usize } }
fn store(p: *mut u64, v: usize) {
    unsafe {
        p.write_volatile(v as u64);
        core::arch::x86_64::_mm_clflush(p.cast());
    }
}

fn zero_table() -> Result<Frame> {
    let frame = Frame::allocate().ok_or("no VT-d frame")?;
    // ECAP.C may be clear even on a coherent x86 guest. Flush every line
    // before publishing the table, and every changed entry thereafter.
    for i in (0..4096).step_by(64) {
        unsafe { core::arch::x86_64::_mm_clflush(frame.pointer().add(i)) };
    }
    fence(Ordering::SeqCst);
    Ok(frame)
}

impl Unit {
    fn start(base: u64) -> Result<Self> {
        // DMAR grants this aligned register page; all extended offsets are
        // checked against the mapped extent before installing the root.
        let regs = unsafe { map(base, 4096) }?;
        let cap = regs.get(8);
        let ext = regs.get(16);
        if regs.get(0x1c) & (TE | 1 << 26 | 1 << 25) != 0 {
            return Err("firmware owns remapper");
        }
        let levels = if cap & 0x400 != 0 { 4 } else if cap & 0x200 != 0 { 3 }
            else { return Err("unsupported VT-d address width") };
        let iotlb = ((ext as usize >> 8) & 1023) * 16 + 8;
        let cpu = core::arch::x86_64::__cpuid(1);
        if cpu.edx & (1 << 19) == 0 || (cpu.ebx >> 8) & 255 != 8
            || cap & 16 != 0 || iotlb < 0x88 || !regs.contains(iotlb, 8) {
            return Err("unsupported VT-d coherency or register set");
        }
        let root = zero_table()?;
        let unit = Self { regs, iotlb, levels, root, tables: Vec::new(), domains: 0,
                          pages: 0, revoked: 0 };
        fence(Ordering::SeqCst);
        regs.put64(0x20, unit.root.physical() as u64);
        regs.put(0x18, SRTP);
        // Once published, a table can never go back to the allocator on
        // uncertain completion. Halt rather than continue without ownership.
        wait(50, || regs.get(0x1c) & SRTP != 0).expect("VT-d root timeout");
        unit.invalidate(true);
        regs.put(0x18, TE);
        wait(50, || regs.get(0x1c) & TE != 0).expect("VT-d enable timeout");
        Ok(unit)
    }

    fn invalidate(&self, context: bool) {
        fence(Ordering::SeqCst);
        if context {
            self.regs.put64(0x28, 0xa000_0000_0000_0000);
            wait(50, || self.regs.get(0x2c) & TE == 0).expect("VT-d context timeout");
        }
        self.regs.put64(self.iotlb, 0x9000_0000_0000_0000);
        wait(50, || self.regs.get(self.iotlb + 4) & TE == 0).expect("VT-d IOTLB timeout");
        fence(Ordering::SeqCst);
    }

    fn table(&mut self, p: *mut u64, flags: usize) -> Result<usize> {
        let old = load(p);
        if old & 1 != 0 { return Ok(old & !4095); }
        if self.tables.len() >= 512 { return Err("VT-d table limit"); }
        self.tables.try_reserve(1).map_err(|_| "no VT-d metadata")?;
        let frame = zero_table()?;
        let addr = frame.physical();
        self.tables.push(frame);
        fence(Ordering::Release);
        store(p, addr | flags);
        Ok(addr)
    }

    fn domain(&mut self, f: Function) -> Result<usize> {
        let bus = self.table(entry(self.root.physical(), 2 * f.0 as usize), 1)?;
        let slot = 2 * (8 * f.1 as usize + f.2 as usize);
        let ctx = entry(bus, slot);
        if load(ctx) & 1 == 0 {
            if self.domains == 15 { return Err("VT-d domain limit"); }
            // Legacy minimum is 16 domain IDs. Publish P last.
            store(entry(bus, slot + 1), ((self.domains + 1) << 8) | (self.levels - 2));
            self.table(ctx, 1)?;
            self.domains += 1;
            self.invalidate(true);
        }
        Ok(load(ctx) & !4095)
    }

    fn leaf(&mut self, mut table: usize, addr: usize) -> Result<*mut u64> {
        for level in (1..self.levels).rev() {
            let i = (addr >> (12 + 9 * level)) & 511;
            table = self.table(entry(table, i), 3)?;
        }
        Ok(entry(table, (addr >> 12) & 511))
    }
}

/// Retire before releasing the pages. Hardware is quiesced by the driver;
/// eviction is synchronous, including after a partially failed attach.
pub(super) struct Mapping { domain: usize, first: usize, end: usize }
impl Mapping {
    pub(super) fn grant(f: Function, first: usize, len: usize) -> Result<Option<Self>> {
        let mut locked = UNIT.lock();
        let Some(unit) = locked.as_mut() else { return Ok(None) };
        let end = first.checked_add(len).ok_or("DMA overflow")?;
        if first == 0 || first >= end || (first | end) & 4095 != 0
            || end > 1 << (12 + 9 * unit.levels) {
            return Err("invalid DMA extent");
        }
        let domain = unit.domain(f)?;
        // Allocate and check every intermediate table before the first leaf.
        for addr in (first..end).step_by(4096) {
            if load(unit.leaf(domain, addr)?) != 0 { return Err("overlapping DMA grant"); }
        }
        for addr in (first..end).step_by(4096) {
            store(unit.leaf(domain, addr).unwrap(), addr | 3);
            unit.pages += 1;
        }
        unit.invalidate(false);
        Ok(Some(Self { domain, first, end }))
    }
}
impl Drop for Mapping {
    fn drop(&mut self) {
        let mut locked = UNIT.lock();
        let unit = locked.as_mut().unwrap();
        for addr in (self.first..self.end).step_by(4096) {
            let p = unit.leaf(self.domain, addr).unwrap();
            assert_eq!(load(p) & !4095, addr);
            store(p, 0);
            unit.pages -= 1;
            unit.revoked += 1;
        }
        unit.invalidate(false);
    }
}

pub(crate) fn report() {
    let data = UNIT.lock().as_ref().map(|u| (u.domains, u.pages, u.revoked, u.regs.get(0x34)));
    if let Some((domains, pages, revoked, status)) = data {
        log::println(&alloc::format!(
            "[dma] VT-d domains={domains} pages={pages} revoked={revoked} FSTS={status:#x}"));
    } else {
        log::println("[dma] no OS DMA isolation");
    }
}
