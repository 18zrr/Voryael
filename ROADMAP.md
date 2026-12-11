# Voryael Development Roadmap

## Project Rebirth: Eclipse installer

The native Slint port and release candidate are in local verification. See
[Eclipse installer](docs/eclipse-installer.md) for its hardware and visual scope.

## Project Rebirth: installed applications and native SDK

The foreground ABI, application packages and [runtime subsets](docs/applications.md)
are implemented on the CPU/verified VirtIO graphics paths. The current gate
is owner review of the installed-system evidence. Background jobs, a
persistent LSP service, additional codecs and broader terminal/font coverage
are outside this gate. Intel BLT and AX211 physical tests remain deferred.

## Project Rebirth: graphics

The local VM path supports firmware/VirtIO scanout, a fenced VirGL rendering
test, a horizontal mixed-DPI desktop and optional tiling. The [stage
ledger](docs/overhaul-progress.md#stage-graphics-and-window-layouts) records
the supported topology and benchmark method. Physical Comet Lake BLT
verification and native Intel modesetting remain open; no accelerated
desktop, application GL/Vulkan API or later stage is accepted by this work.

## Project Rebirth: USB and storage hardware

The [hardware ledger](docs/overhaul-progress.md#stage-xhci-and-nvme)
records the QEMU xHCI input/hub/installer-media and NVMe persistence gates.
Physical xHCI and NVMe testing remains open. Deeper hubs, SuperSpeed hubs,
UAS, 4 KiB NVMe namespace support and runtime storage reselection are outside
the tested implementation.

## Project Rebirth: core architecture

The implemented boundary is eight logical CPUs, preemptible kernel workers,
BSP-only user contexts and two isolated boot services; see the
[core-stage ledger](docs/overhaul-progress.md#stage-core-architecture).
Still open: per-CPU TSS and emergency fault stacks for userspace migration,
general runnable queues/affinity, a multi-region frame allocator and
range-based shootdowns for address spaces that can move. Dynamic IPC peers,
revocation and physical-machine validation are beyond the tested interface.

## Project Rebirth: rebrand

The identity, build outputs and desktop preference migration are implemented
on `overhaul/rebirth`. The [progress ledger](docs/overhaul-progress.md)
records the acceptance gate and remaining limits.

## Project Rebirth: updates

Local signed VM-image trials and regular-file package transactions are
implemented. Remaining work includes unattended network discovery with a
provisioned release service, in-guest physical boot slots, and a policy for
root replacement. See [supported workflows](docs/updater.md).

This page lists planned work only. For the verified feature baseline, see
`STATUS.md` and `RELEASE_NOTES.md`. Documentation describes only implemented,
boot-verified features; items move here to the verified list only after they
are built and tested.

## Phase 1: Foundation Setup (Completed)
- [x] Initialize Git repository and directory structure
- [x] Create core documentation files
- [x] Set up development environment
- [x] Configure QEMU testing setup

## Phase 2: Boot Process (Completed)
### Milestone 2.1: Boot configuration
- [x] Configure Limine bootloader
- [x] Prepare bootable BIOS disk image, UEFI disk image and ISO
- [x] Support QEMU PVH direct load
- [x] Parse Limine framebuffer, HHDM, RSDP and memory-map requests
- [ ] Implement UEFI runtime services interface

### Milestone 2.2: Kernel initialization
- [x] 64-bit long-mode trampoline (GDT, PAE, EFER.LME, page tables)
- [x] Interrupt handling: IDT, PIC, PIT, all 32 exceptions named
- [x] Real page tables with a verified 4 KiB demand-page recovery test
- [x] Cooperative scheduler with per-task stacks
- [ ] APIC timer and preemptive scheduling
- [ ] General demand paging and arbitrary-fault recovery

## Phase 3: Core System Components (Mostly completed)
### Milestone 3.1: Filesystem
- [x] Voryael FS core: journaling replay, extents, 64-bit sizes, sparse files
- [x] Unix `rwx` permissions with `chmod`/`chown` and nested directories
- [x] Read-only FAT32, NTFS and ext4 drivers
- [x] Common VFS trait
- [x] Kernel VFS mount table, path and write checks, explicit GPT selection
- [x] Bounded FAT32 root-file edits on provisioned images; journal CRC for v5
- [ ] Persistent snapshots and broader foreign-format support (no migration approved)

### Milestone 3.2: Driver framework
- [x] Driver abstraction layer in `drivers/`
- [x] PS/2 keyboard driver (IRQ1)
- [x] PS/2 mouse driver (IRQ12) with queued events
- [x] ATA PIO storage read/write
- [x] PCI, ACPI, e1000 TX, UHCI detection, NVIDIA probing
- [x] UHCI control transfers and a HID boot-protocol mouse
- [x] xHCI boot keyboard and mouse, hotplug, USB2 hub and read-only installer media in QEMU
- [x] NVMe identify, read/write/flush, clean shutdown and bounded failure in QEMU
- [ ] EHCI initialisation and physical-machine validation
- [ ] Validate e1000 RX with live traffic

### Native wireless networking
The [radio stage](docs/overhaul-progress.md#stage-wireless-and-bluetooth)
targets the actual AX211 platform and Intel USB Bluetooth controller.
Next: dedicated passthrough, Gen3 DMA/ALIVE, SKU/NVM regulatory channels,
scan, authenticated TX/RX and per-key packet counters. Verify wrong-password
refusal, reconnect, hidden networks, DNS/DHCP/HTTPS and Servo with Ethernet
detached, then coexistence. SAE and PMF require separate interop gates.
Bluetooth needs physical advertising reports, ACL transport, secure pairing
and reconnect before any profile can be offered.

## Phase 4: User Interface (Partially completed)
### Milestone 4.1: Graphical environment
- [x] Limine VBE/GOP framebuffer, boot presets and custom boot resolution
- [x] Live resolution switching in Settings on QEMU/VirtualBox Bochs VBE
- [x] Software compositor with a cached wallpaper and full-screen RAM frame
- [x] Window manager: focus/raise, drag, resize, minimise, maximise/restore, close
- [x] Taskbar with Start button, pinned apps, running indicators and live clock
- [x] Searchable Start menu (mouse and keyboard)
- [x] Live accent colours in Settings
- [x] Alt-Tab cycling, snapping, animations and optional dynamic tiling
- [x] Horizontal firmware + VirtIO desktop at independent 1×/2× scale
- [ ] Fractional scaling and additional simultaneous VirtIO heads
- [ ] Native physical-GPU mode setting and monitor refresh-rate control

### Milestone 4.2: Applications
- [x] Kernel-side terminal shell with real command parsing
- [x] Built-in System Monitor, Settings and About windows
- [x] Native Slint offline installer with target identification and full disk readback
- [x] Separate installer kernel, offline BIOS/GPT/ESP payload and disk-only
  boot to login on a blank 192 MiB QEMU ATA disk
- [x] Per-account private v5 mounts, Argon2id verification and native Disks inspection
- [x] Explicit USB installer preference save/load on a dedicated marked image
- [ ] General-sized install targets, physical-hardware verification, account
  administration and broader language coverage
- [ ] Syscall-driven userland API and processes
- [ ] Wire the `voryael-ui` crate to the live compositor
- [ ] Run the bundled userland applications inside the OS

## Phase 5: Advanced Features (Planned)
### Milestone 5.1: Graphics support
- [x] Framebuffer graphics and CPU compositing
- [ ] Native GPU mode setting (requires proprietary GSP firmware/hardware)
- [ ] Hardware acceleration / Vulkan driver

### Milestone 5.2: Compatibility layers
- [ ] Linux compatibility layer (OS-scale effort, out of scope for now)
- [ ] Proton and Steam integration

## Current Status
- BIOS disk image, UEFI disk image (+OVMF at 512 MiB) and ISO reach the
  graphical desktop; direct PVH load reaches the text shell.
- Kernel includes paging, interrupts, PS/2 keyboard and PS/2/USB HID mouse, a
  CMOS clock, a cooperative scheduler, Voryael FS and a mount table for
  FAT32 (bounded writes), NTFS and ext4 (read-only subsets).
- Storage-stage locked workspace build passed; 53 tests passed plus the
  separately invoked FAT power-cut gate.

## Next Steps
1. Generalise paging and add APIC-based preemption.
2. Verify USB input/hotplug and NVMe on physical hardware; EHCI remains open.
3. Extend syscall-driven userland processes.
4. Validate the physical Intel path before expanding graphics coverage.
5. Validate e1000 RX with live traffic.
