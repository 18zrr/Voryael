# Voryael Wiki

Current development identity is **Voryael v0.7.1 — Pulsar**.

Published release: **[Voryael v0.7.1 — Pulsar](https://github.com/18zrr/Voryael/releases/tag/v0.7.1)** (previous: [Voryael v0.7.0 — Pulsar](https://github.com/18zrr/Voryael/releases/tag/v0.7.0); earlier: Voryael v0.6.0 — Eclipse). Release identity is derived
from the workspace manifest and `release-codenames.txt`. See
[release identity](Release-Identity.md) for naming and artifact conventions.

Welcome to the Voryael developer wiki. Voryael is an independent x86_64
operating system written primarily in Rust, with assembly for the boot path.
It uses a custom monolithic kernel, native ext4/JBD2 storage and its own
graphical environment.

## Project status

The graphical Live ISO runs the [native Servo Browser](../browser-port.md).
The separate BIOS and UEFI disk images boot the desktop without Browser.
Type `keybinds` in Terminal for the [shortcut reference](../keybinds.txt).
See [Status](Status.md) for verification and [Release Notes](Release-Notes.md)
for changes since Aurora.

## Navigation

- [Getting Started](Getting-Started.md) — build and boot the OS.
- [Architecture](Architecture.md) — components and how they fit together.
- [Boot Process](Boot-Process.md) — Limine, trampoline, kernel entry.
- [Kernel](Kernel.md) — subsystems inside the kernel.
- [Memory Management](Memory-Management.md) — page tables and demand paging.
- [Interrupts](Interrupts.md) — IDTs, IOAPIC, PIC, clocks and faults.
- [Scheduling](Scheduling.md) — weighted queues, preemption and migration.
- [Kernel verification](../overhaul-progress.md#pulsar-kernel-checkpoints) — audit, checkpoints, compatibility and benchmarks.
- [Drivers](Drivers.md) — PCI, ATA, ACPI, Ethernet, USB, NVIDIA probing.
- [Network guide](../wifi.md) — virtual Ethernet, experimental Intel Wi-Fi,
  profile transfer, diagnostics and measured results.
- [Filesystems](Filesystems.md) — ext4/JBD2, Live persistence, FAT32, NTFS, VFS.
- [Graphics](Graphics.md) — framebuffer desktop and consoles.
- [Display Settings](Display-Settings.md) — live VM resolution, presets and refresh limits.
- [Userland](Userland.md) — application libraries and host harnesses.
- [Build System](Build-System.md) — workspace, scripts, and images.
- [Troubleshooting](Troubleshooting.md) — common boot/display issues.
- [Development Guide](Development-Guide.md) — conventions and workflow.
- [Roadmap](Roadmap.md) — planned work.
- [FAQ](FAQ.md) — short answers to common questions.

## Verification

See the [current kernel measurements](../overhaul-progress.md#pulsar-kernel-checkpoints),
[development images](../filesystem-overhaul-progress.md#pulsar-kernel-media)
and [build instructions](Build-System.md#kernel-checkpoints).

### Eclipse release baseline

```
cargo build --workspace   → clean build
cargo test --workspace --locked    → 61 tests passed
Boot paths: PVH direct load (text), Limine BIOS image, Limine UEFI image, bootable ISO
```

## Repository layout

```
boot/           Limine bootloader configurations
kernel/         Rust kernel + x86_64 assembly + linker scripts
drivers/        Driver framework, HID and networking libraries
filesystem/storage/     ext4/JBD2, FAT32, NTFS, VFS
gui/voryael-ui/  Voryael UI Surface/theme model
userland/       Native applications, Browser, SDK, libraries and host binaries
tools/          Image builders and filesystem image generators
docs/wiki/      This wiki
```

All Rust crates are members of one Cargo workspace rooted at `Cargo.toml`.
