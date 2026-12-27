//! Wireless discovery; Intel Gen3 transport is started on explicit demand.
use crate::{diagnostics, limine, pci, sync::SpinLock};

mod image;
mod iwl;
pub(crate) use iwl::{
    check_suspend, connect, current, disconnect, enabled, networks, poll, power, radio, report, scan, shutdown, status,
};
#[cfg(any(feature = "installer-media", feature = "installed-system"))]
pub(crate) use iwl::revision;
#[cfg(feature = "installed-system")]
pub(crate) use iwl::{forget, ssid_str as display_ssid};
pub(crate) use iwl::{network_count, power_saving, summary};

// Device-family table adapted from anyOS, copyright 2024-2026 Christian
// Moeller. See LICENSES/anyOS-MIT.txt and docs/wifi.md for the pinned source.
fn family(vendor: u16, device: u16) -> Option<&'static str> {
    Some(match (vendor, device) {
        (0x8086, 0x2723) => "Intel AX200",
        (0x8086, 0x02f0 | 0x06f0 | 0x34f0 | 0x3df0 | 0x4df0 | 0x43f0 | 0xa0f0) => {
            "Intel Qu / AX201 family"
        }
        (0x8086, 0x2725) => "Intel AX210",
        (0x8086, 0x51f0 | 0x51f1 | 0x54f0 | 0x7a70 | 0x7af0 | 0x7f70) => "Intel CNVi Gen3",
        (0x8086, 0x272b) => "Intel BE200",
        (0x8086, 0x2729 | 0x7e40) => "Intel Ma family",
        (0x8086, 0xa840) => "Intel BZ / BE201 family",
        (0x8086, 0x24fd) => "Intel AC 8265 family",
        (0x8086, 0x2526) => "Intel AC 9260",
        (0x8086, 0x9df0 | 0xa370) => "Intel AC 9560 family",
        (0x168c, 0x003e) => "Qualcomm QCA6174",
        (0x168c, 0x0042) => "Qualcomm QCA9377",
        (0x17cb, 0x1101) => "Qualcomm QCA6390",
        (0x17cb, 0x1103) => "Qualcomm WCN6855",
        _ => return None,
    })
}

#[derive(Clone, Copy)]
pub(crate) struct Inventory {
    pub(crate) adapter: &'static str,
    pub(crate) firmware: &'static str,
    pub(crate) ax211_files: &'static str,
}

static INVENTORY: SpinLock<Inventory> = SpinLock::new(Inventory {
    adapter: "No recognized PCI adapter",
    firmware: "Not supplied",
    ax211_files: "Not supplied",
});

pub(crate) fn snapshot() -> Inventory {
    *INVENTORY.lock()
}

/// Report all functions; prefer the selected AX211 platform over a family match.
pub(crate) fn init() {
    let mut info = snapshot();
    pci::enumerate(|bus, slot, function, ids, class| {
        if class >> 16 != 0x0280 {
            return;
        }
        let Some(name) = family(ids as u16, (ids >> 16) as u16) else {
            return;
        };
        diagnostics::serial_puts("[wifi] ");
        diagnostics::serial_puts(name);
        for (sep, part) in [(" at ", bus), (":", slot), (".", function)] {
            diagnostics::serial_puts(sep);
            diagnostics::serial_put_hex(part as u64);
        }
        let subsystem = pci::read(bus, slot, function, 0x2c);
        diagnostics::serial_puts(" subsystem=");
        diagnostics::serial_put_hex(subsystem as u16 as u64);
        diagnostics::serial_puts(":");
        diagnostics::serial_put_hex((subsystem >> 16) as u64);
        if ids == 0x2723_8086 {
            // AX200 is a discrete PCIe endpoint. Read both halves of a 64-bit
            // memory BAR rather than truncating an above-4-GiB assignment.
            let bar = pci::read(bus, slot, function, 0x10);
            let upper = if bar & 7 == 4 {
                pci::read(bus, slot, function, 0x14)
            } else {
                0
            };
            if matches!(bar & 7, 0 | 4) {
                diagnostics::serial_puts(" BAR0=");
                diagnostics::serial_put_hex(((upper as u64) << 32) | (bar & !15) as u64);
            }
        }
        if let Some(platform) = wlan::fw::Platform::from_pci(ids as u16, (ids >> 16) as u16) {
            diagnostics::serial_puts(" (Intel Gen3 candidate)\n");
            let func = pci::device::Function(bus, slot, function);
            let preferred = ids == 0x51f0_8086 && subsystem == 0x4090_8086;
            // This read-only inventory probe is also the mapping used
            // by the station once the user enables Wi-Fi.
            let bar = preferred.then(|| func.bar0().ok()).flatten();
            if let Some(bar) = bar {
                diagnostics::serial_puts("[wifi] AX211 CSR_HW_REV=");
                diagnostics::serial_put_hex(bar.get(0x28).into());
                diagnostics::serial_puts("\n");
            }
            iwl::candidate(func, platform, preferred, bar);
        } else {
            diagnostics::serial_puts(" (no active driver)\n");
        }
        if ids == 0x51f0_8086 && subsystem == 0x4090_8086 {
            info.adapter = "Intel AX211 (4090)";
        } else if !matches!(info.adapter, "Intel AX211 (4090)" | "Intel AX200") {
            info.adapter = name;
        }
    });
    if limine::cmdline()
        .split_ascii_whitespace()
        .any(|arg| arg == "ax200-fw")
    {
        info.firmware = match limine::module_bytes(2) {
            Some(blob) => image::check_ax200(blob).map_or_else(|e| e, |_| "API 77 image present"),
            None => "Missing boot module",
        };
    }
    let args = limine::cmdline();
    if args.split_ascii_whitespace().any(|arg| arg == "ax211-fw") {
        let index = if cfg!(feature = "installer-media") {
            1
        } else if cfg!(feature = "installed-system") {
            2
        } else {
            3
        };
        info.ax211_files = match (limine::module_bytes(index), limine::module_bytes(index + 1)) {
            (Some(ucode), Some(pnvm)) => {
                image::check_ax211(ucode, pnvm).map_or_else(|e| e, |_| "API 89 + PNVM present")
            }
            _ => "Missing boot module",
        };
        diagnostics::serial_puts("[wifi] AX211 files: ");
        diagnostics::serial_puts(info.ax211_files);
        diagnostics::serial_puts("\n");
    }
    *INVENTORY.lock() = info;
    diagnostics::serial_puts("[wifi] AX200 firmware: ");
    diagnostics::serial_puts(info.firmware);
    diagnostics::serial_puts("\n");
}
