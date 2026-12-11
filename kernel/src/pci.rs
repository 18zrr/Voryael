//! PCI configuration-space enumeration (I/O ports 0xCF8/0xCFC).

use crate::diagnostics;
pub(crate) mod device;
use crate::io::{inl, inw, outl, outw};

const CONFIG_ADDRESS: u16 = 0xCF8;
const CONFIG_DATA: u16 = 0xCFC;

/// Read a 32-bit value from a device's configuration space.
pub fn read(bus: u8, slot: u8, function: u8, offset: u8) -> u32 {
    let address = 0x8000_0000
        | ((bus as u32) << 16)
        | ((slot as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    unsafe {
        outl(CONFIG_ADDRESS, address);
        inl(CONFIG_DATA)
    }
}

/// Write a 32-bit value to a device's configuration space.
pub fn write(bus: u8, slot: u8, function: u8, offset: u8, value: u32) {
    let address = 0x8000_0000
        | ((bus as u32) << 16)
        | ((slot as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    unsafe {
        outl(CONFIG_ADDRESS, address);
        outl(CONFIG_DATA, value);
    }
}

/// Read a 16-bit value from a device's configuration space.
pub fn read16(bus: u8, slot: u8, function: u8, offset: u8) -> u16 {
    let address = 0x8000_0000
        | ((bus as u32) << 16)
        | ((slot as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    unsafe {
        outl(CONFIG_ADDRESS, address);
        inw(CONFIG_DATA + (offset as u16 & 2))
    }
}

/// Write a 16-bit value to a device's configuration space.
pub fn write16(bus: u8, slot: u8, function: u8, offset: u8, value: u16) {
    let address = 0x8000_0000
        | ((bus as u32) << 16)
        | ((slot as u32) << 11)
        | ((function as u32) << 8)
        | (offset as u32 & 0xFC);
    unsafe {
        outl(CONFIG_ADDRESS, address);
        outw(CONFIG_DATA + (offset as u16 & 2), value);
    }
}

/// Visit present functions on PCI segment zero, including secondary buses.
pub(crate) fn enumerate(mut visit: impl FnMut(u8, u8, u8, u32, u32)) {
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

/// Report enumerated functions, including nonzero functions of integrated devices.
pub fn scan() {
    let mut count = 0u32;
    enumerate(|bus, slot, function, ids, class_reg| {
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
}
