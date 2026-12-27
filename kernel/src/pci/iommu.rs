//! Per-requester Intel VT-d and AMD-Vi translation on qualified virtual Q35.
//! Only page-owned grants have identity IOVAs. No ATS or interrupt remap.
use super::device::{map, wait, Bar, Function, Result};
use super::{dmar, ivrs};
use crate::{diagnostics as log, limine, paging::Frame, sync::SpinLock};
use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};

mod amd;
mod domain;
use domain::Domain;
static UNIT: SpinLock<Option<Unit>> = SpinLock::new(None);
static BASE: SpinLock<Option<Firmware>> = SpinLock::new(None);
const TE: u32 = 1 << 31;
const SRTP: u32 = 1 << 30;
const ADDRESS: usize = 0x000f_ffff_ffff_f000;

enum Firmware {
    Intel(dmar::Description),
    Amd(ivrs::Description),
}

pub(crate) fn discover(dmar: Option<&[u8]>, ivrs: Option<&[u8]>) {
    let desc = match (dmar, ivrs) {
        (Some(t), None) => dmar::unit(t).map(Firmware::Intel),
        (None, Some(t)) => ivrs::unit(t).map(Firmware::Amd),
        _ => None,
    };
    if desc.is_none() {
        log::serial_puts(if ivrs.is_some() {
            "[dma] unsupported AMD IVRS; no OS DMA isolation\n"
        } else {
            "[dma] no supported DMAR; no OS DMA isolation\n"
        });
    }
    *BASE.lock() = desc;
}

pub(crate) fn init() {
    let Some(base) = BASE.lock().take() else { return };
    // Only the emulated Q35 root with native, page-owned DMA paths has
    // been qualified. Never take over an unknown firmware DMA topology.
    let cpu = core::arch::x86_64::__cpuid(1);
    let mut supported = super::read(0, 0, 0, 0) == 0x29c0_8086
        && cpu.ecx & (1 << 31) != 0 && cpu.edx & (1 << 19) != 0 && (cpu.ebx >> 8) & 255 == 8;
    super::enumerate_live(|b, s, f, ids, class| {
        let covered = match &base {
            Firmware::Intel(d) => d.covers(b,s,f),
            Firmware::Amd(d) => d.covers(b,s,f),
        };
        // Secondary VirtIO graphics and input use the same checked
        // ACCESS_PLATFORM transport as Ethernet. Keep firmware VGA and
        // other VirtIO classes out of this qualification.
        let virtio = matches!((ids, class >> 16),
            (0x1000_1af4 | 0x1041_1af4, 0x0200) | (0x1050_1af4, 0x0380)
            | (0x1052_1af4, 0x0980) | (0x1110_1af4, _)); // CPU-only ivshmem
        // SeaBIOS can leave UHCI fetching the firmware frame list once
        // per millisecond. Fence that DMA *before* installing the empty
        // translation root. The input driver later resets the selected
        // controller and assigns it a new, private schedule.
        let unknown_uhci = class >> 8 == 0x0c0300
            && !(b == 0 && matches!(ids, 0x7020_8086 | 0x7112_8086)
                && Function(b,s,f).stop_and_drain().is_ok());
        if !covered || unknown_uhci || class >> 16 == 0x0280 || class >> 16 == 0x0604
            || (ids as u16 == 0x1af4 && !virtio) {
            supported = false;
        }
    });
    if !supported {
        log::serial_puts("[dma] unsupported platform or DMA path; no OS DMA isolation\n");
        return;
    }
    let result = match base {
        Firmware::Intel(d) => Unit::intel(d),
        Firmware::Amd(d) => amd::Controller::start(d).map(|(regs, controller)| Unit {
            regs, engine: Engine::Amd(controller), levels: 4, max_id: u16::MAX as usize,
            domains: Vec::new(), revoked: 0,
        }),
    };
    match result {
        Ok(unit) => {
            let intel = matches!(unit.engine, Engine::Intel { .. });
            *UNIT.lock() = Some(unit);
            log::serial_puts(if intel {
                "[dma] VT-d translation active, per-requester domains\n"
            } else {
                "[dma] AMD-Vi translation active, per-requester domains\n"
            });
        }
        Err(e) => {
            log::serial_puts("[dma] no OS DMA isolation: ");
            log::serial_puts(e);
            log::serial_puts("\n");
        }
    }
}

pub(crate) fn active() -> bool { UNIT.lock().is_some() }

enum Engine {
    Intel {
        scope: dmar::Description,
        _root: Frame,
        contexts: Frame,
        iotlb: usize,
        drain: u64,
    },
    Amd(amd::Controller),
}

struct Unit {
    regs: Bar,
    engine: Engine,
    levels: usize,
    max_id: usize,
    domains: Vec<Domain>,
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
    let frame = Frame::below((1 << 52) - 1).ok_or("no IOMMU frame")?;
    // ECAP.C may be clear even on a coherent x86 guest. Flush every line
    // before publishing the table, and every changed entry thereafter.
    for i in (0..4096).step_by(64) {
        unsafe { core::arch::x86_64::_mm_clflush(frame.pointer().add(i)) };
    }
    fence(Ordering::SeqCst);
    Ok(frame)
}

impl Unit {
    fn intel(scope: dmar::Description) -> Result<Self> {
        // DMAR grants this aligned register page; all extended offsets are
        // checked against the mapped extent before installing the root.
        let regs = unsafe { map(super::aperture::Owner::Iommu, scope.base, 4096) }?;
        let cap = regs.get(8);
        let max_id = dmar::max_id(cap).ok_or("reserved VT-d domain width")?;
        // Request read/write draining when supported (CAP.DRD/DWD).
        let drain = u64::from((regs.get(12) >> 22) & 3) << 48;
        let ext = regs.get(16);
        if regs.get(0x1c) & (TE | 1 << 26 | 1 << 25) != 0 {
            return Err("firmware owns remapper");
        }
        let levels = if cap & 0x400 != 0 { 4 } else if cap & 0x200 != 0 { 3 }
            else { return Err("unsupported VT-d address width") };
        let iotlb = ((ext as usize >> 8) & 1023) * 16 + 8;
        if cap & 16 != 0 || iotlb < 0x88 || !regs.contains(iotlb, 8) {
            return Err("unsupported VT-d coherency or register set");
        }
        let root = zero_table()?;
        let address = root.physical();
        // Only the root bus is qualified. Publish an empty context table
        // with that root, denying every requester until its first grant.
        let contexts = zero_table()?;
        store(entry(address, 0), contexts.physical() | 1);
        let engine = Engine::Intel { scope, _root: root, contexts, iotlb, drain };
        let mut unit = Self { regs, engine, levels, max_id, domains: Vec::new(), revoked: 0 };
        fence(Ordering::SeqCst);
        regs.put64(0x20, address as u64);
        regs.put(0x18, SRTP);
        // Once published, a table can never go back to the allocator on
        // uncertain completion. Halt rather than continue without ownership.
        wait(50, || regs.get(0x1c) & SRTP != 0).expect("VT-d root timeout");
        unit.invalidate(true);
        regs.put(0x18, TE);
        wait(50, || regs.get(0x1c) & TE != 0).expect("VT-d enable timeout");
        Ok(unit)
    }

    fn invalidate(&mut self, context: bool) {
        let (iotlb, drain) = match &mut self.engine {
            Engine::Intel { iotlb, drain, .. } => (*iotlb, *drain),
            Engine::Amd(controller) => return controller.invalidate(self.regs),
        };
        fence(Ordering::SeqCst);
        if context {
            self.regs.put64(0x28, 0xa000_0000_0000_0000);
            wait(50, || self.regs.get(0x2c) & TE == 0).expect("VT-d context timeout");
            assert_eq!(self.regs.get(0x2c) >> 27 & 3, 1, "VT-d context invalidation failed");
        }
        self.regs.put64(iotlb, 0x9000_0000_0000_0000 | drain);
        wait(50, || self.regs.get(iotlb + 4) & TE == 0).expect("VT-d IOTLB timeout");
        assert_eq!(self.regs.get(iotlb + 4) >> 25 & 3, 1, "VT-d IOTLB invalidation failed");
        fence(Ordering::SeqCst);
    }

    fn context(&self, f: Function) -> Result<*mut u64> {
        match &self.engine {
            Engine::Intel { scope, contexts, .. } => {
                if !scope.covers(f.0, f.1, f.2) { return Err("requester outside DMAR"); }
                Ok(entry(contexts.physical(), 2 * (8 * f.1 as usize + f.2 as usize)))
            }
            Engine::Amd(c) => c.device(f),
        }
    }

    fn grant(&mut self, f: Function, first: usize, end: usize) -> Result<()> {
        if let Some(domain) = self.domains.iter_mut().find(|d| d.device == f) {
            domain.grant(first, end)?;
            self.invalidate(false);
            return Ok(());
        }
        let ctx = self.context(f)?;
        let amd = matches!(self.engine, Engine::Amd(_));
        if load(ctx) != usize::from(amd) { return Err("IOMMU context already occupied"); }
        // Sorted nonzero IDs. A hole becomes reusable only after a complete
        // context and IOTLB invalidation with the old requester denied.
        let index = self.domains.iter().enumerate().position(|(i, d)| d.id != i + 1)
            .unwrap_or(self.domains.len());
        let id = index + 1;
        if id > self.max_id { return Err("IOMMU domain limit"); }
        self.domains.try_reserve(1).map_err(|_| "no IOMMU domain metadata")?;
        let mut domain = Domain::new(f, id, self.levels, amd)?;
        domain.grant(first, end)?;
        let root = domain.root.physical();
        self.domains.insert(index, domain);
        let (high, low) = if amd {
            (id, root | amd::translation(self.levels) | 2)
        } else {
            ((id << 8) | (self.levels - 2), root | 1)
        };
        store(ctx.wrapping_add(1), high);
        fence(Ordering::SeqCst);
        store(ctx, low);
        self.invalidate(true);
        Ok(())
    }

    fn revoke(&mut self, f: Function, first: usize, end: usize) {
        let i = self.domains.iter().position(|d| d.device == f).expect("lost DMA owner");
        self.domains[i].revoke(first, end);
        self.revoked += (end - first) / 4096;
        if self.domains[i].pages == 0 {
            let ctx = self.context(f).expect("lost DMA context");
            // Intel P=0; AMD V=1 TV=0 (a zero AMD entry can bypass).
            store(ctx, usize::from(matches!(self.engine, Engine::Amd(_))));
            self.invalidate(true);
            store(ctx.wrapping_add(1), 0);
            self.domains.remove(i);
        } else {
            self.invalidate(false);
            self.domains[i].retire();
        }
    }
}

/// Retire before releasing the pages. Hardware is quiesced by the driver;
/// eviction is synchronous, including after a partially failed attach.
pub(super) struct Mapping { device: Function, first: usize, end: usize }
impl Mapping {
    pub(super) fn grant(f: Function, first: usize, len: usize) -> Result<Option<Self>> {
        let mut locked = UNIT.lock();
        let Some(unit) = locked.as_mut() else { return Ok(None) };
        let end = first.checked_add(len).ok_or("DMA overflow")?;
        if first == 0 || first >= end || (first | end) & 4095 != 0
            || end > 1 << (12 + 9 * unit.levels) {
            return Err("invalid DMA extent");
        }
        unit.grant(f, first, end)?;
        Ok(Some(Self { device: f, first, end }))
    }
}
impl Drop for Mapping {
    fn drop(&mut self) {
        UNIT.lock().as_mut().unwrap().revoke(self.device, self.first, self.end);
    }
}

pub(crate) fn report() {
    let data = UNIT.lock().as_ref().map(|u| {
        let status = match &u.engine {
            Engine::Intel { .. } => Ok(u.regs.get(0x34)),
            Engine::Amd(c) => Err(c.status(u.regs)),
        };
        let pages: usize = u.domains.iter().map(|d| d.pages).sum();
        let tables: usize = u.domains.iter().map(Domain::tables).sum();
        (u.domains.len(), pages, u.revoked, tables, u.max_id, status)
    });
    if let Some((domains, pages, revoked, tables, limit, status)) = data {
        match status {
            Ok(fsts) => log::record(format_args!(
                "[dma] VT-d domains={domains} pages={pages} revoked={revoked} FSTS={fsts:#x} tables={tables} max_id={limit}\n"), true),
            Err((flags, events, completed)) => log::record(format_args!(
                "[dma] AMD-Vi domains={domains} pages={pages} revoked={revoked} status={flags:#x} events={events} completed={completed} tables={tables} max_id={limit}\n"), true),
        }
    } else {
        log::println("[dma] no OS DMA isolation");
    }
}
