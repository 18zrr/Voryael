# Drivers

`kernel/src/` owns hardware access. Host-testable protocol code, including
the [RustOS station port](../../LICENSES/RustOS.md), also lives in `drivers/`.

## Working hardware paths

| Device | Module | Verified behaviour |
|---|---|---|
| PCI | `pci.rs` | Config-space enumeration via `0xCF8`/`0xCFC`; finds QEMU devices |
| ATA, AHCI, NVMe | `ata.rs`, `ahci.rs`, `nvme.rs`, `block/nvme_window.rs` | QEMU ATA PIO including LBA48, ICH9 AHCI DMA and selected NVMe namespace. Up to eight disjoint NVMe transfers can overlap. All must complete before a flush. |
| ACPI | `acpi.rs`, `acpi/` | MADT, HPET, DMAR/IVRS discovery, fixed power button and S5 in QEMU |
| E1000 / E1000e | `e1000.rs` | [DONE] QEMU 82540EM and 82574L RX/TX, DHCP, link recovery and Browser HTTPS; 82544GC and 82545EM DHCP and ping |
| VirtIO-Net | `net/virtio.rs` | [DONE] Modern PCI split queues, DHCP, static IPv4, TCP/UDP, link recovery and Browser HTTPS in QEMU |
| Intel Gen3 Wi-Fi | `wifi/iwl/`, `drivers/network/wlan/` | [PARTIAL] Offline firmware, station protocol and profile tests. Physical AX211, AX210 and SO/HR AX201 unverified. |
| USB (UHCI) | `usb.rs` | PIIX boot keyboards and mice, port reset, 16-deep HID batches, replacement during enumeration and PS/2 fallback in QEMU |
| USB (xHCI) | `xhci.rs`, `xhci/` | QEMU keyboard, mouse, hotplug, hub keyboard, bulk-only media, optical ISO read, [persistent Live profiles](Filesystems.md#live-profiles), MSI-X, MSI and polling |
| NVIDIA | `nvidia.rs` | PCI/BAR/MMIO boot-register probing |
| PS/2 keyboard | `keyboard.rs` | IRQ1 scancode set 1, ASCII translation, raw-scancode ring; drives the shell and Start menu |
| PS/2 mouse | `mouse.rs` | IRQ12 three-byte packet decoding, 3 buttons, clamping, 128-event queue; drives the window manager |
| USB HID mouse | `usb.rs` + `mouse.rs` | Boot-protocol reports (3 buttons, X/Y) into the same queue; verified on BIOS, UEFI and ISO |

## Driver framework

Controllers retain their DMA memory until a confirmed stop, bus-master
disable and transaction drain. A changed endpoint or failed stop can leave
the controller quarantined until restart. On supported i440FX guests,
the PIIX4 GPE handler defers PCI Ethernet hotplug to task context. The
Q35 tests cover DMA translation; root-bus hotplug there is unsupported.
See the [device tests](../overhaul-progress.md#device-ownership-and-memory-pressure).

`drivers/src/lib.rs` defines `Driver`, `DeviceId`, `DeviceInfo`-style stats, and a
`DriverManager`. Example network devices in the framework are separate from
the native NIC registry. The kernel's `pci/registry.rs` grows with the
detected functions. `devices` reports bus-master transitions, starts,
vectors and MMIO usage. `pci` rescans the bus. Drivers own their queues
and shutdown; no dynamic modules are loaded. The [QEMU inventory
test](../overhaul-progress.md#pci-inventory-and-dma-domains) checked 66
recognized functions and 18 Ethernet adapters.

`[ata] PIIX3 primary: 32-bit PIO writes` reports that boot-time PCI
discovery selected the wider emulated data port. Other ATA PIO configurations
use 16-bit writes. Both transfer a complete 512-byte sector per write command.
See [selection requirements](../../INTERFACES.md#boot-storage-selection) and the [installed
ext4 measurements](../overhaul-progress.md#installed-ext4-transactions).

`devices` distinguishes active VT-d or AMD-Vi from an unisolated configuration.
The tested Q35 remappers use a domain per requester and explicit page
grants. An identity IOVA does not grant access to the rest of RAM. DMA
owners must stop hardware and revoke mappings before releasing memory.
Unsupported topologies use the explicit fallback. Translated VirtIO
requires `ACCESS_PLATFORM`. See the
[DMA contract](../../INTERFACES.md#dma-and-block-completion).

## Power and sensors

The [firmware tests](../overhaul-progress.md#power-topology-and-failure-recovery)
use PC and Q35 guests. The kernel checks the fixed ACPI register bank,
chipset decoder and supported AML before using firmware power controls.
The fixed power button and S5 work on the tested profiles. `suspend`
keeps RAM, storage and wake input powered in S0. The installed owner
must authenticate after wake. A failed drain can leave the affected
device quarantined until restart.

`acpi` lists supported AML objects and a separate SMBIOS inventory.
Values marked `firmware` can be constants. `ec-read` opts into a
restricted EC read path with matching namespace and table declarations.
The tests cover synthetic sensor values and failed transactions.
Physical sensors, Intel HWP control and firmware S3/S4 remain unverified.

## Limitations

- [Network compatibility and troubleshooting](../wifi.md). Applications
  have IPv4 streams. VMXNET3 is detected but has no driver.
- EHCI, UAS and general hub trees are unsupported. UHCI supports root-port
  hotplug. xHCI bulk storage is limited to LUN zero.
- Live persistence requires a prepared USB disk, 512-byte sectors and a
  working synchronization command. Disconnecting the device revokes access
  until reboot. Physical bridge behavior remains [UNTESTED].
- VirtIO-GPU supports native scanout and tested accelerated submissions.
  `nvidia.rs` only probes. The main compositor paints in software.

See [Filesystems](Filesystems.md) for storage-backed drivers' consumers.
