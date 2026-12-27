//! PCI configuration-space enumeration (I/O ports 0xCF8/0xCFC).

use crate::diagnostics;
pub(crate) mod aperture;
mod mmio;
pub(crate) mod device;
pub(crate) mod dma;
mod dmar;
mod ivrs;
pub(crate) mod iommu;
pub(crate) mod registry;
pub(crate) mod hotplug;
mod slot;
use crate::io::{inl, inw, outl, outw};

const CONFIG_ADDRESS: u16 = 0xCF8;
const CONFIG_DATA: u16 = 0xCFC;
// Mechanism #1 is a single machine-wide selector, not a per-CPU register.
// The leaf lock covers exactly one selector + data pair, never a callback.
static CONFIG: crate::sync::SpinLock<()> = crate::sync::SpinLock::new(());

/// Read a 32-bit value from a device's configuration space.
pub fn read(bus: u8, slot: u8, function: u8, offset: u8) -> u32 {
    let address = 0x8000_0000
        | ((bus as u32) << 16)
        | ((slot as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    CONFIG.with_irqs_masked(|_| unsafe {
        outl(CONFIG_ADDRESS, address);
        inl(CONFIG_DATA)
    })
}

/// Write a 32-bit value to a device's configuration space.
pub fn write(bus: u8, slot: u8, function: u8, offset: u8, value: u32) {
    let address = 0x8000_0000
        | ((bus as u32) << 16)
        | ((slot as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    CONFIG.with_irqs_masked(|_| unsafe {
        outl(CONFIG_ADDRESS, address);
        outl(CONFIG_DATA, value);
    })
}

/// Read a 16-bit value from a device's configuration space.
pub fn read16(bus: u8, slot: u8, function: u8, offset: u8) -> u16 {
    let address = 0x8000_0000
        | ((bus as u32) << 16)
        | ((slot as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    CONFIG.with_irqs_masked(|_| unsafe {
        outl(CONFIG_ADDRESS, address);
        inw(CONFIG_DATA + (offset as u16 & 2))
    })
}

/// Write a 16-bit value to a device's configuration space.
pub fn write16(bus: u8, slot: u8, function: u8, offset: u8, value: u16) {
    let address = 0x8000_0000
        | ((bus as u32) << 16)
        | ((slot as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    CONFIG.with_irqs_masked(|_| unsafe {
        outl(CONFIG_ADDRESS, address);
        outw(CONFIG_DATA + (offset as u16 & 2), value);
    })
}

/// Visit present functions on PCI segment zero, including secondary buses.
pub(crate) fn enumerate(mut visit: impl FnMut(u8, u8, u8, u32, u32)) {
    if !registry::visit_boot(&mut visit) { enumerate_live(visit); }
}

/// Always use a fresh bus walk for IOMMU coverage and explicit rescans.
fn enumerate_live(mut visit: impl FnMut(u8, u8, u8, u32, u32)) {
    for bus in 0..=255u8 {
        for slot in 0..32u8 {
            let first = read(bus, slot, 0, 0);
            if first as u16 == 0xffff {
                continue;
            }
            visit(bus, slot, 0, first, read(bus, slot, 0, 8));
            if read(bus, slot, 0, 0x0c) & (1 << 23) != 0 {
                for function in 1..8 {
                    let ids = read(bus, slot, function, 0);
                    if ids as u16 != 0xffff {
                        visit(bus, slot, function, ids, read(bus, slot, function, 8));
                    }
                }
            }
        }
    }
}

/// Record boot-time device ownership before drivers begin issuing commands.
pub(crate) fn init() {
    inventory(true);
    registry::set_bootstrap(true);
}

/// Once startup is complete, future probes must account for hotplug.
pub(crate) fn end_discovery() {
    registry::set_bootstrap(false);
}

/// A shell rescan reports all functions without reconfiguring active devices.
pub fn scan() {
    inventory(false);
}

fn inventory(boot: bool) {
    let mut count = 0u32;
    let mut primary_ide = None;
    let mut ambiguous_ide = false;
    enumerate_live(|bus, slot, function, ids, class_reg| {
        let dev = device::Function(bus, slot, function);
        registry::discover(dev, ids, class_reg);
        // IDE programming interface bit 0 selects native rather than
        // compatibility addressing for the primary channel.
        if boot && class_reg >> 16 == 0x0101 && class_reg & 0x100 == 0
            && read16(bus, slot, function, 4) & 1 != 0
        {
            ambiguous_ide |= primary_ide.replace(dev).is_some();
        }
        if boot && ids == 0x1110_1af4 && class_reg as u8 == 1 && read(bus, slot, function, 0x14) == 0 {
            crate::crash::store::probe(dev);
        }
        let vendor = ids as u16;
        let device = ids >> 16;
        let class = class_reg >> 24;
        count += 1;

        diagnostics::puts("[pci] ");
        diagnostics::put_hex(bus as u64);
        diagnostics::puts(":");
        diagnostics::put_hex(slot as u64);
        diagnostics::puts(".");
        diagnostics::put_hex(function as u64);
        diagnostics::puts(" vendor=");
        diagnostics::put_hex(vendor as u64);
        diagnostics::puts(" device=");
        diagnostics::put_hex(device as u64);
        diagnostics::puts(" class=");
        diagnostics::put_hex(class as u64);
        diagnostics::puts("\n");
    });

    diagnostics::puts("[pci] devices found: ");
    diagnostics::put_hex(count as u64);
    diagnostics::puts("\n");
    if boot {
        crate::ata::configure_primary(primary_ide.filter(|_| !ambiguous_ide));
    }
}
