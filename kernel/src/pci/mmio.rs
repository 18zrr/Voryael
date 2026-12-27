//! Append-only supervisor MMIO mappings. Drivers keep copyable register views,
//! so retiring DMA never makes the virtual register address reusable.
use super::aperture::{Claim, Claims, Owner};
use super::device::Result;
use crate::{cpu, limine, paging::Frame, sync::SpinLock};
use alloc::vec::Vec;
use core::arch::{asm, x86_64::__cpuid};

const SLOT: usize = 508;
const BASE: usize = 0xffff_0000_0000_0000 | SLOT << 39;
const ADDRESS: usize = 0x000f_ffff_ffff_f000;
const SUPERVISOR: usize = 3 | (1 << 63);
const UNCACHED: usize = SUPERVISOR | 0x18;

struct Window {
    claims: Claims,
    // PDPT, directory, then one zeroed leaf per occupied 2 MiB.
    tables: Vec<Frame>,
}

static WINDOW: SpinLock<Window> = SpinLock::new(Window { claims: Claims::new(), tables: Vec::new() });

pub(super) fn counts() -> (usize, usize, usize) {
    let w = WINDOW.lock();
    let (claims, pages) = w.claims.counts();
    (claims, pages, w.tables.len())
}

/// Reuse an existing PCI BAR without size-probing a live controller.
pub(super) fn existing(owner: Owner, base: u64) -> Option<(usize, usize)> {
    WINDOW.lock().claims.find(owner, base).map(|c| (BASE + c.offset, c.len))
}

fn claim(owner: Owner, base: u64, size: u64, limit: usize) -> Result<Claim> {
    let bits = if __cpuid(0x80000000).eax >= 0x80000008 {
        __cpuid(0x80000008).eax & 255
    } else { 36 };
    let c = Claim::new(owner, base, size, limit, bits)?;
    if cpu::slot() != 0 || !limine::permits_mmio(c) { return Err("unavailable MMIO range"); }
    Ok(c)
}

/// Check every decoder before allowing the BSP to enable the entire card.
pub(super) fn available(owner: Owner, base: u64, size: u64) -> bool {
    claim(owner, base, size, size as usize)
        .and_then(|c| WINDOW.lock().claims.check(c)).is_ok()
}

/// Caller has identified the owner and verified its firmware or device
/// registers. Never accept physical addresses supplied by a user process.
pub(super) unsafe fn map(owner: Owner, base: u64, size: u64, limit: usize) -> Result<(usize, usize)> {
    let c = claim(owner, base, size, limit)?;
    let Window { claims, tables } = &mut *WINDOW.lock();
    let offset = claims.install(c, |offset, len| {
        // SAFETY: BSP kernel root, disjoint, previously non-present leaves.
        unsafe { publish(tables, offset, base as usize, len) }
    })?;
    Ok((BASE + offset, c.len))
}

/// Install an extent only after every table allocation has succeeded.
/// The hardware can set A/D bits on live tables, so access individual
/// entries through raw pointers, never a reference spanning a table.
unsafe fn publish(tables: &mut Vec<Frame>, offset: usize, phys: usize, len: usize) -> Result<()> {
    let (cr3, cr4): (usize, usize);
    asm!("mov {}, cr3", "mov {}, cr4", out(reg) cr3, out(reg) cr4, options(nostack));
    if cr4 & (1 << 12) != 0 { return Err("unsupported paging level"); }
    let root = ((cr3 & ADDRESS) + limine::hhdm_offset() as usize) as *mut usize;
    let slot = root.add(SLOT);
    let entry = slot.read_volatile();
    match tables.first() {
        Some(old) if entry & (ADDRESS | 7) == old.physical() | 3 => {}
        None if entry == 0 => {}
        _ => return Err("MMIO window occupied"),
    }

    let before = tables.len();
    let count = 2 + (offset + len).div_ceil(2 << 20);
    tables.try_reserve(count - before).map_err(|_| "no MMIO table metadata")?;
    while tables.len() < count {
        let Some(frame) = Frame::allocate() else {
            tables.truncate(before);
            return Err("no MMIO table pages");
        };
        tables.push(frame);
    }
    for delta in (0..len).step_by(4096) {
        let page = (offset + delta) / 4096;
        let leaf = tables[2 + page / 512].pointer().cast::<usize>();
        leaf.add(page % 512).write_volatile((phys + delta) | UNCACHED);
    }
    let directory = tables[1].pointer().cast::<usize>();
    for i in before.max(2)..count {
        directory.add(i - 2).write_volatile(tables[i].physical() | SUPERVISOR);
    }
    if before == 0 {
        tables[0].pointer().cast::<usize>().write_volatile(tables[1].physical() | SUPERVISOR);
        slot.write_volatile(tables[0].physical() | SUPERVISOR);
    }
    // Each translation was absent on all CPUs; x86 caches only present
    // translations. There is no old backing to shoot down or reclaim.
    Ok(())
}
