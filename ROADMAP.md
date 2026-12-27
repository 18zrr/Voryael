# Voryael Development Roadmap

## Pulsar kernel

Follow the [current checkpoint record](docs/overhaul-progress.md#advanced-kernel-overhaul).
Each stage requires a build, applicable tests and boot evidence.

1. [DONE] Architectural audit, snapshot and pre-change benchmarks.
2. [DONE] Ownership, interrupt ordering, synchronization and test gates.
3. [DONE] Per-CPU entry, topology, interrupt controllers and extended state in QEMU.
4. [DONE] Scoped SMP, simultaneous threads in one address space,
   affinity, stopped-thread migration and acknowledged shootdowns in QEMU.
   Overlapping CPU masks now use augmenting paths before user dispatch.
   AP table allocation and partial CPU admission have QEMU coverage.
5. [PARTIAL] Weighted residency, timer preemption, joins, FIFO waits,
   process leases, supervised children and independently scheduled installed
   pipelines. Paired service children share an oldest-eligible dispatch
   order across parents. Unbrokered native queues, eligible compute
   families and multithreaded ELF groups can elect locally for up to
   four ticks. Installed pipeline tests force a timer boundary during
    dispatch and check both foreground and background progress. APs park;
    the BSP keeps the ABI tick and publishes work.
    Native per-thread snapshots and final join accounting have KVM and
    TCG coverage, including delayed wait admission.
   Independent admission and migration outside these bounded intervals remain open.
6. [DONE] Banked multi-region buddy allocation, slabs, shared zeros, demand faults,
   bounded COW and reclamation with pressure tests. [PARTIAL] Optional
   encrypted anonymous paging with abandoned-file reclamation, automatic
    zero-page reclamation and explicit refresh of profile views. Dense
    fault handling preserves the 64 KiB limit with a pager. Compaction,
   persistent shared file paging and broader pressure policy remain open.
7. [PARTIAL] IPC, events, shared-page revocation, cancellable profile
   reads, pipes, poll, epoll, timerfd, private ELF `/tmp`, shared anonymous
   and RAM-file pages, `memfd` seals, signal stacks, non-PI robust futexes
   and requeue across aliases. `select`, masked waits, synchronous signal
    receipt, queued realtime signals, `SA_SIGINFO` snapshots, thread-style
    `clone3`, priority controls, `FUTEX_WAKE_OP` and `futex_waitv` are covered by isolated
   ELF fixtures. General POSIX process creation, execution, reaping,
   cross-process signals and job control remain open.
8. [PARTIAL] Controller drain and quarantine, i440FX Ethernet hotplug,
   DMA grants and QEMU Q35 Intel VT-d and AMD-Vi. Qualify more platforms.
9. [PARTIAL] KASLR, user ASLR, guarded stacks, W^X, SMEP/SMAP, clocks,
    power button, S0 idle, USB wake after reconnect, restart and S5.
    Verify real sensors, controller recovery, power consumption and HWP.
   Firmware S3/S4 needs controller support and a resume trampoline.
10. [DONE] Grouped JBD2 I/O, streaming NVMe transfers, desktop/network
    integration, counters, watchdog and VM crash journal. [TODO] General
    asynchronous block completion beyond the bounded NVMe batches.
11. [DONE] QEMU stress and firmware matrix, before/after benchmarks and
    dual-archived development images. [UNTESTED] Physical deployment.
12. [WIP] Background pipelines now compete by weighted service. Installed
    launcher, tiling, overview and panel layout run in a private process.
    Move more shell, window and compositor work into independent processes.
    The BSP still brokers grants, makes placement decisions and handles
    rendering, input and administrative commands.

## Advanced Afterglow

- [DONE] Native dynamic dock, live editing, grouped Explorer windows and
  per-app actions. See the [dock record](docs/visual-overhaul-progress.md#pulsar-native-dock).
- [PARTIAL] One selected output at a time, Browser-only live client
  previews. Extending these requires more output and surface ownership
  work. Further qualify motion tails and physical GPUs.
- [PARTIAL] Two panels, three widget slots and four theme slots. Broader
  panel composition, free naming, font coverage and scaling are open.
- [TODO] Extend native dialogs and application coverage, measure frame-time
  tails at high resolutions and qualify more real display/input hardware.
   Audio and brightness still require usable driver services.

## Pulsar setup

- [DONE] Standalone installation, first-run enrollment and restart to normal
  login on disposable QEMU disks. See the [verification record](docs/filesystem-overhaul-progress.md).
- [PARTIAL] Qualify more controllers, devices and display/input combinations.
  General partition editing and recovery after partial formatting remain open.
- [PARTIAL] Masked Wi-Fi credentials and encrypted profile transfer are
  implemented. Verify the complete installer handoff with an associated AP.
- [TODO] Verify VirtualBox and VMware UEFI, then qualify real firmware and
  storage barriers separately. Expand locale coverage and time-zone rules.

## Pulsar native storage

- [DONE] Clean ext4 inspection, copy-only profile export and disposable
  BIOS/UEFI account installation with JBD2 and independent offline checks.
- [DONE] Qualify a separate system root for authentication and signed
  package banks, offline conversion of stock images, Linux mount and
  journal replay, and boot rollback on a migrated copy.
- [PARTIAL] Qualify additional geometries, physical flush behavior, mixed
  failure recovery and desktop workloads. Extend migration to enrolled
  update and package state, and cover persistent logs and bundled apps.
- [DONE] Use native ext4 exclusively for system and account storage, Live
  sessions, Try and developer images. Keep conversion in a separate historical
  checkout and retain previous installers. Test USB selection and removal.
- [PARTIAL] Validate more recovery scenarios and larger desktop workloads.
  [Detailed ledger](docs/filesystem-overhaul-progress.md).

## Desktop integration

See [verification and gaps](docs/visual-overhaul-progress.md). Extend the
foreground ABI with isolated, revocable window buffers before exposing
third-party widget or thumbnail APIs. [TODO] Independent per-output spaces,
multiple panel/widget instances, physical contact input, compositor frame
pacing, measured GPU effects and broader theme exchange.
Resolve top-edge badge overlap and keep the panel tray on one output in
mixed-scale layouts. Profile overview dismissal and full-scene tail latency
against the [Pulsar measurements](docs/visual-overhaul-progress.md#measurements).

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

The [original eight-CPU stage](docs/overhaul-progress.md#stage-core-architecture)
predates the [Pulsar kernel](#pulsar-kernel). Next: profile short handoffs
and anonymous first touches, qualify additional remappers, and establish
concurrent shared-root fault and broker ownership before extending parallelism.
Dynamic IPC peer discovery and physical-machine validation remain open.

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
- [x] Local APIC worker and remote user timers; PIT preemption on the BSP
- [x] Native anonymous demand faults and private service COW
- [ ] General file-backed demand paging

## Phase 3: Core System Components (Mostly completed)
### Milestone 3.1: Filesystem
- [x] Native ext4: JBD2 replay, extents, 64-bit sizes, sparse files
- [x] Unix `rwx` permissions with `chmod`/`chown` and nested directories
- [x] Read-only FAT32, NTFS and ext4 drivers
- [x] Common VFS trait
- [x] Kernel VFS mount table, path and write checks, explicit GPT selection
- [x] Bounded FAT32 root-file edits on provisioned images
- [ ] Persistent snapshots and broader foreign-format support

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
- [x] Validate e1000, e1000e and VirtIO-Net RX/TX with live QEMU traffic

### Native wireless networking
The [Gen3 port](docs/wifi.md) targets the Dell AX211 first. Qualify
physical DMA/ALIVE, SKU/NVM regulatory channels,
scan, authenticated TX/RX and per-key packet counters. Verify wrong-password
refusal, reconnect, hidden networks, DNS/DHCP/HTTPS and Servo with Ethernet
detached, then coexistence. SAE and PMF require separate interop gates.
Qualify AX210 and SO/HR AX201 independently. Suspend/resume requires an OS
sleep path. The isolated TAP bridge passed host-only and guest-to-guest
checks. Qualify an external LAN bridge and other hypervisors separately.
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
- [x] Native Slint offline installer with target identification, optional
  full blank check and mandatory payload readback
- [x] Separate installer kernel, offline BIOS/GPT/ESP payload, disk-only
  first run and later login on QEMU ATA, NVMe and ICH9 AHCI
- [x] Published v0.7.0 ext4 variable GPT layout, expanding private profiles and
  offline updater support for 192 MiB–50 GiB blank ATA targets
- [x] Private ext4 profiles, Argon2id verification and native Disks inspection
- [x] Explicit USB installer preference save/load on a dedicated marked image
- [x] Development installer: new blank disks through 2 TiB, checked
  installation areas, ext4 lazy initialization and batched readback.
  See [benchmarks and safety checks](docs/filesystem-overhaul-progress.md#installer-performance).
- [ ] Physical storage and firmware verification, large populated profiles,
  large-image update trials, account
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
  CMOS clock, a scheduler, native ext4 and a mount table for
  FAT32 (bounded writes), NTFS and ext4 (read-only subsets).
- [DONE] v0.7.1 locked workspace build and all-target check passed;
  169 tests passed plus the separately invoked FAT power-cut test.
  See the [current media and test results](docs/filesystem-overhaul-progress.md#current-verification).

## Next Steps
1. Generalise paging and add APIC-based preemption.
2. Verify USB input/hotplug and NVMe on physical hardware; EHCI remains open.
3. Extend syscall-driven userland processes.
4. Validate the physical Intel path before expanding graphics coverage.
5. Qualify physical Ethernet and Intel Wi-Fi after the QEMU Ethernet tests.
