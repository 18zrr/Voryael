# Status

Current development identity is **Voryael v0.7.0 — Pulsar**.

[DONE] The [kernel matrix](../overhaul-progress.md#pulsar-kernel-checkpoints)
passed direct PVH text boot, BIOS and OVMF, 1–32 virtual CPUs, native and
compatibility thread migration, frame reclamation, interrupt routing and
crash recovery checks. The locked workspace passed 185 tests; the opt-in
FAT recovery case passed separately. See [current installation and Live
media](../filesystem-overhaul-progress.md#pulsar-kernel-media).

[PARTIAL] The [matched KVM comparison](../overhaul-progress.md#current-kvm-results)
shows lower costs for scalar calls, the standard spawn/join test, IPC
and the full map/use/discard cycle. First access and voluntary yields
were slower. See [thread stack costs](../overhaul-progress.md#thread-creation-and-stack-size),
[installed process setup](../overhaul-progress.md#installed-process-setup),
[service placement](../overhaul-progress.md#message-placement),
[TCG scaling and idle time](../overhaul-progress.md#current-tcg-scaling),
[installed ext4](../overhaul-progress.md#installed-ext4-transactions) and
[desktop measurements](../overhaul-progress.md#current-installed-desktop).

[PARTIAL] Independent foreground processes run concurrently. Threads in
one address space take turns. Intel VT-d is qualified on a limited QEMU
Q35 configuration; AMD IVRS is detected without enabling translation.
Physical SMP, DMA isolation and power management remain [UNTESTED].

[DONE] QEMU VirtIO-Net, E1000 and E1000e: DHCP, link recovery, TCP/UDP
and Browser HTTPS. [PARTIAL] Intel Wi-Fi station port, masked joins and
encrypted profiles. [BLOCKED] Physical radio acceptance needs a dedicated
boot or assigned adapter. See the [network ledger](../wifi.md).

[DONE] [Settings → Dock](../desktop_manual.md#dock), shared Launchpad pins,
Explorer groups, adaptive glass and motion profiles passed [installed QEMU
checks](../visual-overhaul-progress.md#pulsar-native-dock). Browser supplies
live preview pixels; other window cards show placement and state.

See the [desktop verification record](../visual-overhaul-progress.md) for
the desktop baseline, hardware boundaries and performance measurements.
The [filesystem transition](../filesystem-overhaul-progress.md) records
the current ext4 development installer ISO, checksums and remaining release gates.
The [standalone installer](../../README.md#install-voryael) prepares a
blank disk; installed first boot creates the accounts. QEMU coverage
includes primary ATA, ICH9 AHCI port 0 and NVMe namespace 1.
[BUG] An initial OVMF/KVM NVMe boot failed before kernel entry.
Fresh installations passed with multi-thread TCG and with KVM host CPU
affinity. See the [disk-only probes](../filesystem-overhaul-progress.md#nvme-firmware-investigation).
Physical devices, VirtualBox and VMware remain [UNTESTED].

Published release: **[Voryael v0.6.0 — Eclipse](https://github.com/18zrr/Voryael/releases/tag/v0.6.0)**.
The previous release is ZenithOS v0.5.0 — Nebula.
See [release identity](Release-Identity.md) and the root `STATUS.md` for
current metadata. The [Voryael rebrand ledger](../overhaul-progress.md) covers
the current branch. Verification records below describe earlier development.

The Nebula graphical Live ISO includes the [native Servo Browser](../browser-port.md),
verified in QEMU using guest networking, desktop input and saved files.
All 52 workspace tests passed. Both published disk images booted to `zenith>`.
See the [release verification record](../../STATUS.md).

## Historical baseline: v0.1.x

This page reflects the verified state after the unreleased desktop update
(compositing window manager and PS/2 + USB HID mouse input), on top of the
v0.1.0 baseline. For the authoritative release summary, see
[Release Notes](Release-Notes.md).

## Verified build and boot

```
cargo build --workspace   → clean build
cargo test --workspace    → 26 tests / 40 suites / 0 failures
Boot paths: PVH direct load (text), Limine BIOS image, Limine UEFI image (+OVMF), bootable ISO
```

The BIOS image, UEFI image and ISO reach the graphical desktop and log
`[wm] compositor 1024x768, mouse=1` on COM1. A USB HID mouse attached with
`-usb -device usb-mouse` enumerates and drives the cursor on all three paths.
The direct PVH load reaches the interactive text shell but has no linear
framebuffer. UEFI was verified with 512 MiB of guest RAM; at 128 MiB the Limine
loader runs out of high memory before the kernel starts. The ISO is padded to
16 MiB so SeaBIOS/QEMU can read it reliably.

## Subsystems that work

- **Boot**: 64-bit long-mode trampoline, Limine native protocol with HHDM,
  Multiboot2 fallback, four boot paths. See [Boot Process](Boot-Process.md).
- **Kernel**: 4-level paging with a verified 4 KiB demand-page recovery test,
  48-entry IDT, PIC, 100 Hz PIT, all 32 exceptions named with register dumps,
  PS/2 keyboard, PS/2 and USB HID mouse, CMOS clock, syscall MSR setup. See
  [Kernel](Kernel.md).
- **Console**: COM1 serial, 80×25 VGA text console with scrolling, and a
  1024×768 framebuffer console with cell clearing and line scrolling. See
  [Graphics](Graphics.md).
- **Desktop**: a software compositor with a cached wallpaper and full-screen
  RAM frame, a window manager (focus/raise, drag, resize, minimise, maximise,
  close), configurable dock and status bar, searchable Launchpad, and seven
  window kinds (Terminal, Monitor, Settings, About, Browser, Explorer and
  Control Center). See
  [Graphics](Graphics.md).
- **Input**: PS/2 keyboard, IRQ12 PS/2 mouse and polled USB HID boot-protocol
  mouse, all with a queued event stream. Typing goes to the focused window; the
  Start menu owns the keyboard while open. The System Monitor shows the active
  pointing-device source.
- **Scheduler**: cooperative tasks with per-task stacks, shell and heartbeat.
  See [Scheduling](Scheduling.md).
- **Filesystems**: Zenith FS v5 with journaling replay, extents, 64-bit/sparse
  files, `rwx` permissions, nested directories, and persistence across reboots;
  read-only FAT32, NTFS, and ext4 drivers. See [Filesystems](Filesystems.md).
- **Drivers**: PCI enumeration, ATA PIO read/write, ACPI RSDP, e1000
  MAC/link/TX, UHCI with HID boot-mouse enumeration/polling, NVIDIA probing,
  PS/2 mouse. See [Drivers](Drivers.md).
- **Userland**: seven `no_std` application libraries with host demo binaries;
  the terminal has real command parsing. See [Userland](Userland.md).

## Not working / experimental

- e1000 **RX**: written but no packet ever received in QEMU; end-to-end
  networking unproven (ARP/ICMP/DHCP/UDP/TCP frame construction and TX work).
- USB **scope**: UHCI only. EHCI/xHCI are not initialised, there is no hotplug
  or USB keyboard support, and only one HID boot-protocol mouse is handled.
- **APIC preemption**: scheduling is cooperative only.
- **General demand paging**: one test region is recovered; no general page
  allocator or arbitrary fault recovery.
- **VFS mount table**: the `FileSystem` trait exists; mounting is manual.
- **Zenith UI crate**: provides a host-side `Surface`/theme model; the live
  desktop is the kernel compositor in `wm.rs`, not this crate.
- **Userland processes**: apps run as host harnesses; no syscall-driven model.
- **Native GPU driver**: none; `nvidia.rs` only probes. Composition is software
  at 1024×768 with no HiDPI, multi-monitor, snapping or Alt-Tab.

## Known limitations

- Built from a host static library because `x86_64-unknown-none` cannot be
  installed here (`rustup` unavailable).
- Foreign filesystems are read-only; Zenith FS has a single journal mode and
  no directory ACLs beyond `rwx`.
- No login/authentication; the kernel runs as root.
- No Linux compatibility layer (an OS-scale effort, out of scope).
- The graphical desktop requires a Limine framebuffer; PVH direct load is
  text-only.

See [Roadmap](Roadmap.md) for planned work.
