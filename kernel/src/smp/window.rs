//! Supervisor-only guarded stacks in an otherwise unused PML4 slot.
//! Never edit the bootloader's existing identity or HHDM aliases.
use crate::{limine, paging::PAGE_SIZE};
use core::{arch::asm, ptr};

const SLOT: usize = 509;
const BASE: usize = 0xffff_0000_0000_0000 | SLOT << 39;
pub const APIC: usize = BASE;
pub const SCRATCH: usize = BASE + PAGE_SIZE;
const STACK_PAGES: usize = 8;
const STACKS: usize = super::LIMIT * 2;
// Reserve virtual space for a 128 KiB stack on either continuation.
// AP1 always has backing. Further pairs are populated before AP startup
// according to available memory; compact lanes retain an unmapped guard.
const EXTRA: usize = if cfg!(feature = "native-run") { 24 } else { 0 };
// CPU 0 runs on the bootstrap and task stacks. Keep its two virtual slots
// empty so AP slot numbers stay identical to the logical CPU indices.
const PAGES: usize = (STACKS - 2) * STACK_PAGES + EXTRA * 2;
const LEAVES: usize = (2 + STACKS * (1 + STACK_PAGES + EXTRA)).div_ceil(512);
const _: () = assert!(LEAVES <= 512);
const NX: u64 = 1 << 63;

#[repr(C, align(4096))]
struct Table([u64; 512]);
#[repr(C, align(4096))]
struct Stacks([u8; PAGES * PAGE_SIZE]);

static mut TABLES: [Table; 2 + LEAVES] = [const { Table([0; 512]) }; 2 + LEAVES];
static mut STACKS_DATA: Stacks = Stacks([0; PAGES * PAGE_SIZE]);
#[no_mangle]
static mut core_root: u64 = 0;

fn start_page(stack: usize) -> usize {
    let ap_stack = stack - 2;
    ap_stack * STACK_PAGES + ap_stack.min(2) * EXTRA
}
fn guard(stack: usize) -> usize { 2 + stack * (1 + STACK_PAGES + EXTRA) }
pub fn top(slot: usize, lane: usize) -> usize {
    assert!((1..super::LIMIT).contains(&slot) && lane < 2);
    BASE + guard(slot * 2 + lane + 1) * PAGE_SIZE
}

#[cfg(feature = "native-run")]
fn extend(tables: &mut [Table], processors: usize) {
    use crate::paging::{self, Frame};
    use core::sync::atomic::Ordering::Release;
    // At most a pair of extensions per 64 MiB of free RAM. Never take
    // reserve pages. A partial pair is dropped without publishing a PTE.
    let pairs = (paging::available() / (64 * 1024 * 1024 / PAGE_SIZE)).max(1);
    let mut mask = 2;
    for cpu in 2..processors.min(super::LIMIT).min(pairs + 1) {
        let mut frames = arrayvec::ArrayVec::<Frame, { EXTRA * 2 }>::new();
        while let Some(frame) = Frame::private() {
            frames.push(frame);
            if frames.is_full() { break; }
        }
        if !frames.is_full() { break; }
        for (i, frame) in frames.into_iter().enumerate() {
            let pte = guard(2 * cpu + i / EXTRA) + 1 + i % EXTRA;
            // SAFETY: this is fresh private backing. The table is not
            // installed yet; these stack mappings live until reset.
            unsafe { frame.pointer().write_bytes(0, PAGE_SIZE); }
            tables[2 + pte / 512].0[pte % 512] = frame.physical() as u64 | 3 | NX;
            core::mem::forget(frame);
        }
        mask |= 1 << cpu;
    }
    DEEP.store(mask, Release);
}

#[cfg(feature = "native-run")]
static DEEP: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Online CPUs with both guarded stacks large enough for storage transactions.
#[cfg(feature = "native-run")]
pub(crate) fn io_cpus() -> u32 {
    DEEP.load(core::sync::atomic::Ordering::Acquire) & super::online_mask()
}

pub fn init(apic: u64, _processors: usize) -> bool {
    unsafe {
        let (root, cr4): (u64, u64);
        asm!("mov {}, cr3", "mov {}, cr4", out(reg) root, out(reg) cr4);
        if cr4 & (1 << 12) != 0 {
            return false;
        }
        let pml4 = ((root & 0x000f_ffff_ffff_f000) + limine::hhdm_offset()) as *mut u64;
        if ptr::read_volatile(pml4.add(SLOT)) != 0 {
            return false;
        }
        if super::read_msr(0xc0000080) & (1 << 11) == 0 {
            return false;
        }
        let tables = &mut *ptr::addr_of_mut!(TABLES);
        tables[0].0[0] = limine::physical(tables[1].0.as_ptr() as usize) | 3;
        for i in 0..LEAVES {
            tables[1].0[i] = limine::physical(tables[2 + i].0.as_ptr() as usize) | 3;
        }
        // PCD + PWT: uncached with the architectural default PAT.
        tables[2].0[0] = apic | 0x1b | NX;
        let start = ptr::addr_of!(STACKS_DATA) as usize;
        for stack in 2..STACKS {
            let pages = start_page(stack + 1) - start_page(stack);
            for page in 0..pages {
                let backing = start + (start_page(stack) + page) * PAGE_SIZE;
                let pte = guard(stack + 1) - pages + page;
                tables[2 + pte / 512].0[pte % 512] = limine::physical(backing) | 3 | NX;
            }
        }
        #[cfg(feature = "native-run")]
        extend(tables, _processors);
        ptr::write_volatile(
            pml4.add(SLOT),
            limine::physical(tables.as_ptr() as usize) | 3,
        );
        core_root = root;
        asm!("mov cr3, {}", in(reg) root, options(nostack));
    }
    true
}

pub fn scratch(physical: Option<usize>) {
    unsafe {
        ptr::write_volatile(
            ptr::addr_of_mut!(TABLES[2].0[1]),
            physical.map_or(0, |p| p as u64 | 3 | NX),
        );
    }
}
