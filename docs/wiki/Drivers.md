# Drivers

`kernel/src/` owns hardware access. Host-testable protocol code, including
the [RustOS station port](../../LICENSES/RustOS.md), also lives in `drivers/`.

## Working hardware paths

| Device | Module | Verified behaviour |
|---|---|---|
| PCI | `pci.rs` | Config-space enumeration via `0xCF8`/`0xCFC`; finds QEMU devices |
| ATA, AHCI, NVMe | `ata.rs`, `ahci.rs`, `nvme.rs` | QEMU ATA PIO, ICH9 AHCI and selected NVMe namespace; NVMe supports two outstanding reads and ordered writes/flushes |
| ACPI | `acpi.rs`, `acpi/` | MADT, HPET, DMAR/IVRS discovery, fixed power button and S5 in QEMU |
| E1000 / E1000e | `e1000.rs` | [DONE] QEMU 82540EM and 82574L RX/TX, DHCP, link recovery and Browser HTTPS; 82544GC and 82545EM DHCP and ping |
| VirtIO-Net | `net/virtio.rs` | [DONE] Modern PCI split queues, DHCP, static IPv4, TCP/UDP, link recovery and Browser HTTPS in QEMU |
| Intel Gen3 Wi-Fi | `wifi/iwl/`, `drivers/network/wlan/` | [PARTIAL] Offline firmware, station protocol and profile tests. Physical AX211, AX210 and SO/HR AX201 unverified. |
| USB (UHCI) | `usb.rs` | Host/port reset, endpoint-0 control transfers, HID boot-protocol mouse enumeration and interrupt-IN polling; drives the window manager |
| USB (xHCI) | `xhci.rs`, `xhci/` | QEMU keyboard, mouse, hotplug, hub keyboard, bulk-only media, optical ISO read, MSI-X, MSI and polling |
| NVIDIA | `nvidia.rs` | PCI/BAR/MMIO boot-register probing |
| PS/2 keyboard | `keyboard.rs` | IRQ1 scancode set 1, ASCII translation, raw-scancode ring; drives the shell and Start menu |
| PS/2 mouse | `mouse.rs` | IRQ12 three-byte packet decoding, 3 buttons, clamping, 128-event queue; drives the window manager |
| USB HID mouse | `usb.rs` + `mouse.rs` | Boot-protocol reports (3 buttons, X/Y) into the same queue; verified on BIOS, UEFI and ISO |

## Driver framework

`drivers/src/lib.rs` defines `Driver`, `DeviceId`, `DeviceInfo`-style stats, and a
`DriverManager`. Example network devices in the framework are separate from
the native NIC registry. The kernel's built-in `pci/registry.rs` records
up to 64 functions, bus-master transitions, starts and vectors. Drivers
own their queues and shutdown; no dynamic modules are loaded.

`[ata] PIIX3 primary: 32-bit PIO writes` reports that boot-time PCI
discovery selected the wider emulated data port. Other ATA PIO configurations
use 16-bit writes. Both transfer a complete 512-byte sector per write command.
See [selection requirements](../../INTERFACES.md#boot-storage-selection) and the [installed
ext4 measurements](../overhaul-progress.md#installed-ext4-transactions).

`devices` distinguishes active VT-d from an unisolated configuration.
The tested Q35 remapper uses a domain per requester and explicit page
grants. An identity IOVA does not grant access to the rest of RAM. DMA
owners must stop hardware and revoke mappings before releasing memory.
Unsupported topologies and AMD IVRS use the explicit fallback. See the
[DMA contract](../../INTERFACES.md#dma-and-block-completion).

## Limitations

- [Network compatibility and troubleshooting](../wifi.md). Applications
  have IPv4 streams. VMXNET3 is detected but has no driver.
- EHCI, UAS and general hub trees are unsupported. UHCI supports root-port
  hotplug. xHCI bulk storage is limited to LUN zero.
- No native GPU driver; `nvidia.rs` only probes. Compositing is software.

See [Filesystems](Filesystems.md) for storage-backed drivers' consumers.
