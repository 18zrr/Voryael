//! Real x86-64 page-table management.
//!
//! PVH/Multiboot2 maps 0–4 GiB and reserves the next PDPT slot for the
//! demand probe. Native Limine boots install a private root in `protect`.

use crate::diagnostics;
pub(crate) mod protect;

#[repr(C, align(4096))]
struct PageTable([u64; 512]);

const PRESENT: u64 = 1 << 0;
const WRITABLE: u64 = 1 << 1;
const LARGE_PAGE: u64 = 1 << 7;

static mut PML4: PageTable = PageTable([0; 512]);
static mut PDPT: PageTable = PageTable([0; 512]);
static mut PD0: PageTable = PageTable([0; 512]);
static mut PD1: PageTable = PageTable([0; 512]);
static mut PD2: PageTable = PageTable([0; 512]);
static mut PD3: PageTable = PageTable([0; 512]);

// The fault must not evict a live 2 MiB identity mapping. A virtual probe
// at 4 GiB needs no physical RAM there: DEMAND_PAGE lives in the loaded BSS.
pub(crate) const DEMAND_VIRT: usize = 1 << 32;
static mut DEMAND_PD: PageTable = PageTable([0; 512]);
static mut DEMAND_PT: PageTable = PageTable([0; 512]);
static mut DEMAND_PAGE: PageTable = PageTable([0; 512]);

/// Legacy tables are linked at their physical load addresses.
#[inline]
fn phys_of(table: *const PageTable) -> u64 {
    table as u64
}

#[allow(static_mut_refs)]
pub fn init() {
    // Keep Limine's root until the CPU owns its GDT and high stack.
    if crate::limine::is_active() {
        diagnostics::debug("using Limine-provided page tables and HHDM");
        return;
    }

    // SAFETY: single-CPU bootstrap, interrupts off. The legacy loader
    // zeroed these BSS tables; they are inactive until the final CR3 load.
    unsafe {
        let pdpt_phys = phys_of(&raw const PDPT);
        PML4.0[0] = pdpt_phys | PRESENT | WRITABLE;

        // Identity page directories: physical 0-4 GiB.
        for (pd_index, pd) in [&mut PD0, &mut PD1, &mut PD2, &mut PD3]
            .into_iter().enumerate()
        {
            PDPT.0[pd_index] = phys_of(pd) | PRESENT | WRITABLE;
            for entry in 0..512 {
                let physical = (pd_index as u64 * 512 + entry as u64) * 0x200_000;
                pd.0[entry] = physical | PRESENT | WRITABLE | LARGE_PAGE;
            }
        }

        // Legacy: higher half aliases physical 0.
        PML4.0[511] = pdpt_phys | PRESENT | WRITABLE;

        let cr3 = phys_of(&raw const PML4);
        core::arch::asm!("mov cr3, {}", in(reg) cr3, options(nostack));
    }

    diagnostics::debug("kernel page tables installed");
}

/// Prepare a 4 KiB page mapping whose first page is initially not present.
pub fn init_demand_page() {
    if crate::limine::is_active() {
        return;
    }

    // SAFETY: publish the unused slot last, before enabling interrupts.
    // Both child tables are zeroed BSS. Leave the first PTE non-present.
    unsafe {
        DEMAND_PD.0[0] = phys_of(&raw const DEMAND_PT) | PRESENT | WRITABLE;
        PDPT.0[DEMAND_VIRT >> 30] = phys_of(&raw const DEMAND_PD) | PRESENT | WRITABLE;
        reload_cr3();
    }

    diagnostics::debug("4 KiB demand page prepared above the identity map");
}

/// Handle a page fault for the demand-paged region. Returns true when handled.
pub fn handle_fault(address: usize, error: u64) -> bool {
    if crate::limine::is_active() || error & !2 != 0
        || !(DEMAND_VIRT..DEMAND_VIRT + 4096).contains(&address) {
        return false;
    }

    // SAFETY: legacy BSP trap with IRQs masked, exclusively mapping the
    // reserved page. No ordinary kernel address aliases this virtual slot.
    unsafe {
        if DEMAND_PT.0[0] & PRESENT != 0 { return false; }
        DEMAND_PT.0[0] = phys_of(&raw const DEMAND_PAGE) | PRESENT | WRITABLE;
        reload_cr3();
    }
    diagnostics::debug("page fault recovered: demand page mapped");
    true
}

#[inline]
fn reload_cr3() {
    let value: u64;
    unsafe {
        core::arch::asm!("mov {}, cr3", out(reg) value, options(nomem, nostack));
        core::arch::asm!("mov cr3, {}", in(reg) value, options(nostack));
    }
}

/// Read CR2 (the faulting virtual address).
pub fn fault_address() -> usize {
    let value: usize;
    unsafe {
        core::arch::asm!("mov {}, cr2", out(reg) value, options(nomem, nostack));
    }
    value
}
