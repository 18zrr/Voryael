//! Private supervisor root for the four-level Limine handoff. The loader's
//! original tables may still be in use by APs waiting in the trampoline.
use super::{PageTable, LARGE_PAGE, PRESENT, WRITABLE};
use crate::{diagnostics, limine};
use core::{arch::asm, ptr};

const NX: u64 = 1 << 63;
const ADDRESS: u64 = 0x000f_ffff_ffff_f000;
const USER: u64 = 4;
// At most 13 leaf tables for a 24 MiB image, plus the paths across a
// possible 1 GiB and 512 GiB boundary. No early heap or frame references.
static mut TABLES: [PageTable; 20] = [const { PageTable([0; 512]) }; 20];
extern "C" {
    static __text_start: u8;
    static __text_end: u8;
    static __data_start: u8;
}

unsafe fn table(entry: u64) -> *mut u64 {
    ((entry & ADDRESS) + limine::hhdm_offset()) as *mut u64
}

/// Copy the next level on first use. When splitting a huge mapping preserve
/// the cache type (the PAT bit moves from bit 12 to bit 7 at 4 KiB).
unsafe fn descend(parent: *mut u64, shift: usize, used: &mut usize) -> *mut u64 {
    let old = parent.read();
    assert_ne!(old & PRESENT, 0, "missing direct map");
    let first = ptr::addr_of_mut!(TABLES).cast::<PageTable>();
    let start = limine::physical(first as usize);
    if old & LARGE_PAGE == 0 && (start..start + *used as u64 * 4096).contains(&(old & ADDRESS)) {
        return table(old);
    }
    assert!(*used < 20, "kernel alias table budget");
    let dest = first.add(*used).cast::<u64>();
    *used += 1;
    let flags = if old & LARGE_PAGE == 0 {
        dest.copy_from_nonoverlapping(table(old), 512);
        old & !ADDRESS
    } else {
        assert!(shift == 30 || shift == 21);
        let base = old & ADDRESS & !((1 << shift) - 1);
        let mut flags = old & (!ADDRESS | (1 << 12));
        if shift == 21 {
            flags = (flags & !((1 << 12) | LARGE_PAGE)) | ((old >> 5) & LARGE_PAGE);
        }
        for i in 0..512 {
            dest.add(i).write((base + ((i as u64) << (shift - 9))) | flags);
        }
        PRESENT | WRITABLE
    };
    parent.write(limine::physical(dest as usize) | flags | NX);
    dest
}

/// SAFETY: BSP only, on the high kernel stack before any secondary CPU is
/// released. The private root is never returned to the allocator.
pub(crate) unsafe fn install() {
    let (cr3, cr4, sp): (u64, u64, u64);
    asm!("mov {}, cr3", "mov {}, cr4", "mov {}, rsp", out(reg) cr3, out(reg) cr4, out(reg) sp);
    assert!(cr4 & (1 << 12) == 0 && sp >> 47 == 0x1ffff);
    assert!(crate::native::rdmsr(0xc0000080) & (1 << 11) != 0, "NXE required");
    let root = ptr::addr_of_mut!(TABLES).cast::<u64>();
    let mut used = 1;
    // No low identity map. Only the kernel image slot can execute.
    for i in 256..512 {
        let e = table(cr3).add(i).read_volatile();
        if e & PRESENT != 0 {
            root.add(i).write((e & !USER) | if i == 511 { 0 } else { NX });
        }
    }
    let start = ptr::addr_of!(__text_start) as usize;
    let end = ptr::addr_of!(__text_end) as usize;
    let data = ptr::addr_of!(__data_start) as usize;
    let mut leaf = ptr::null_mut::<u64>();
    for addr in (start..data).step_by(4096) {
        let phys = limine::physical(addr);
        let alias = (phys + limine::hhdm_offset()) as usize;
        if addr == start || alias & 0x1f_ffff == 0 {
            leaf = root;
            for shift in [39, 30, 21] {
                leaf = descend(leaf.add((alias >> shift) & 511), shift, &mut used);
            }
        }
        let entry = leaf.add((alias >> 12) & 511);
        let old = entry.read();
        assert_eq!(old & (ADDRESS | PRESENT), phys | PRESENT);
        entry.write((old & !WRITABLE) | NX);
        let mut image = root;
        for shift in [39, 30, 21, 12] {
            let e = image.add((addr >> shift) & 511).read_volatile();
            assert_ne!(e & PRESENT, 0);
            if shift == 12 || e & LARGE_PAGE != 0 {
                assert_eq!(e & (WRITABLE | NX), if addr < end { 0 } else { NX });
                break;
            }
            image = table(e);
        }
    }
    asm!("mov cr3, {}", in(reg) limine::physical(root as usize), options(nostack));
    diagnostics::serial_puts("[memory] kernel W^X, RO aliases, NX direct map\n");
}
