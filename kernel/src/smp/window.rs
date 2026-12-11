//! One supervisor-only 2 MiB window in an otherwise unused PML4 slot.
//! Never edit the bootloader's existing identity or HHDM aliases.
use crate::{limine, paging::PAGE_SIZE};
use core::{arch::asm, ptr};

const SLOT: usize = 509;
const BASE: usize = 0xffff_0000_0000_0000 | SLOT << 39;
pub const APIC: usize = BASE;
pub const SCRATCH: usize = BASE + PAGE_SIZE;
const STACK_PAGES: usize = 8;
const STACKS: usize = super::LIMIT * 2;
const NX: u64 = 1 << 63;

#[repr(C, align(4096))]
struct Table([u64; 512]);
#[repr(C, align(4096))]
struct Stacks([u8; STACKS * STACK_PAGES * PAGE_SIZE]);

static mut TABLES: [Table; 3] = [const { Table([0; 512]) }; 3];
static mut STACKS_DATA: Stacks = Stacks([0; STACKS * STACK_PAGES * PAGE_SIZE]);
#[no_mangle]
static mut core_root: u64 = 0;

fn guard(stack: usize) -> usize {
    2 + stack * (1 + STACK_PAGES)
}
pub fn top(slot: usize, lane: usize) -> usize {
    BASE + (guard(slot * 2 + lane) + 1 + STACK_PAGES) * PAGE_SIZE
}

pub fn init(apic: u64) -> bool {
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
        for i in 0..2 {
            tables[i].0[0] = limine::physical(tables[i + 1].0.as_ptr() as usize) | 3;
        }
        // PCD + PWT: uncached with the architectural default PAT.
        tables[2].0[0] = apic | 0x1b | NX;
        let start = ptr::addr_of!(STACKS_DATA) as usize;
        for stack in 0..STACKS {
            for page in 0..STACK_PAGES {
                let backing = start + (stack * STACK_PAGES + page) * PAGE_SIZE;
                tables[2].0[guard(stack) + 1 + page] = limine::physical(backing) | 3 | NX;
            }
        }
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
        flush();
    }
}

pub fn flush() {
    unsafe { asm!("invlpg [{}]", in(reg) SCRATCH, options(nostack)) };
}
