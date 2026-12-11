# Voryael Architecture

## Overview
Voryael is a custom operating system built from the ground up with a monolithic kernel architecture. It's designed to be completely independent of existing Linux distributions or systems.

## Components

### Installed foreground processes

The installed kernel carries a read-only archive of system-package ELF
files. They execute with private page tables at CPL3 on the BSP. The broker
round-robins up to four processes per pipeline on traps/ticks; an empty/full
pipe parks the reader/writer until its peer makes progress. A suspended
Browser retains its own saved register/FPU frame across foreground launches.
Disk access, display and networking remain in the kernel; document snapshots,
copied pixels, terminal endpoints and socket descriptors are scoped to a
launch. The [ABI and limits](docs/native-app-abi.md#installed-foreground-abi-v1)
are independent of both the boot service pair and the Linux ELF experiment.

### Installer and installed sessions

The ISO's `installer-media` kernel branches before networking, filesystem
mounts, app launch and the desktop scheduler. Its trusted offline payload is
a GPT disk image built in private regular files. Installation verifies the
target and flushes data before publishing credentials. The separate
`installed-system` kernel accepts only its installed boot configuration.
It authenticates before mounting a user's private volume or starting any
interactive task. Disks reads identity and GPT metadata; native applications
never receive a disk handle. See [layout, trust boundaries and test
commands](docs/overhaul-progress.md#stage-installer-media-accounts-and-disks).

### Voryael Kernel

Wireless inventory runs after PCI scan and before the setup/installed split.
Only e1000 feeds smoltcp. The AX211 CSR probe and firmware envelope parser
cannot publish a network interface. The WPA2 protocol code lives in the
workspace driver library and does not run on the boot path. xHCI services
Bluetooth USB commands on EP0 and events on interrupt IN in BSP task context;
each slot owns its scan state, timeout and DMA buffer until detach. See
[radio transport and current limits](docs/wifi.md).

- **Language**: Rust (with inline assembly where needed)
- **Architecture**: x86_64
- **Type**: Monolithic kernel 
- **Memory Management**: Custom allocator with paging support
- **Scheduling**: BSP desktop scheduler, PIT-preempted native user contexts,
  and local-APIC-preempted kernel workers on secondary CPUs

### Filesystem
- **Primary FS**: Voryael FS - a custom filesystem implementation
- **Compatibility**: FAT32 and other common formats for compatibility

Voryael FS mounts the same v5 volumes. The superblock and extent signatures,
legacy journal fields, device offsets and file layouts remain unchanged. The desktop
reads `desktop.prefs` when `voryael.prefs` does not exist and writes only the
new path on an explicit settings save.

`kernel/src/fs.rs` owns a serialized mount table over partition-relative
512-byte `BlockDevice`s. Native storage uses a write-through sector cache;
ordered device flushes delimit the redo commit, home writes and journal clear.
New v5 transactions verify the header, destination list and every payload
byte before replay. FAT32 can use the same journal only on an explicitly
provisioned volume. NTFS and ext4 have read-only block adapters. See the
[mount contract and format limits](docs/wiki/Filesystems.md).

### PCI, USB and block I/O

The BSP owns the xHCI and NVMe queues. `kernel/src/pci/device.rs` sizes an
assigned memory BAR0 with address decoding disabled and restores it before
mapping it in a supervisor-only uncached window. Both drivers use zeroed,
page-aligned physical frames for DMA. A controller without 64-bit addressing
must receive frames below 4 GiB. One MSI-X table entry in BAR0 or one MSI
targets the BSP; the interrupt handler counts and acknowledges the message.
Drivers consume completions in task context, including when only polling is
available. No IOMMU translation or device IRQ distribution to APs is assumed.

`kernel/src/xhci/` handles root ports, a single external USB2 hub level,
boot HID input, and bulk-only storage. General USB block access is read-only;
installer-media alone has a fixed-sector USB preference writer.
`kernel/src/block.rs` routes
the fixed filesystem regions to ATA or the explicitly selected NVMe namespace.
Boot never formats a disk. A transport timeout stops the controller and
retains its DMA pages; an uncertain write is never retried on another target.
See the [hardware ledger](docs/overhaul-progress.md#stage-xhci-and-nvme).

### Voryael Graphics and UI
- **Name**: Voryael UI
- **Design**: [Voryael Design Language](docs/DESIGN_LANGUAGE.md), Afterglow dark theme
- **Rendering**: Framebuffer graphics initially, Vulkan support planned

### Applications and tools
- **Primary**: Custom applications written in Rust or C
- **Compatibility Layer**: Future support for Linux applications via Proton/Wine
- **Voryael Installer**: the dedicated ISO kernel embeds the Archinstall-ZFS
  Slint views. A single BSP event loop services native keyboard/pointer input,
  PIT timers and software-renderer damage on the Limine framebuffer. See
  [platform, storage and licensing boundaries](docs/eclipse-installer.md).
- **Voryael SDK**: the freestanding native v1 app header and example.
- **Voryael Updater**: a host manager verifies and stages a whole candidate VM
  disk. The installed kernel can independently review the signed release;
  promotion atomically replaces the stopped image after a successful trial.
- **Voryael Packages**: the installed kernel verifies bounded catalogs into
  alternating storage banks. Owner-only commits publish read-only package
  files without modifying either private profile. Signing is a host tool.
  See [update formats and operator steps](docs/updater.md).

## System Structure

```
voryael/
├── ARCHITECTURE.md         # This file  
├── ROADMAP.md              # Development roadmap 
├── DEVELOPMENT_RULES.md    # Coding standards and rules
├── INTERFACES.md           # Component interfaces
├── STATUS.md               # Current status of development
├── DECISIONS.md            # Design decisions log
├── boot/                   # Bootloader configuration  
│   └── limine.cfg          # Limine bootloader config
├── kernel/                 # Kernel source code  
│   ├── src/
│   │   ├── lib.rs          # Main entry point and initialization 
│   │   ├── memory.rs       # Memory management
│   │   ├── paging.rs       # Paging implementation
│   │   ├── interrupt.rs    # Interrupt handling
│   │   └── diagnostics.rs  # Diagnostic/logging functions
│   └── Cargo.toml          # Kernel build configuration  
├── drivers/                # Hardware driver implementations
├── filesystem/
│   └── voryael-fs/          # Custom filesystem code
├── userland/               # User-space applications and tools
├── libraries/              # Shared libraries
├── gui/
│   └── voryael-ui/          # Graphical environment
├── tools/                  # Development tools
├── tests/                  # Test suite
└── docs/                   # Documentation  
```

## Kernel Components

### SMP and physical memory

On a normal Limine boot, `acpi/madt.rs` checks enabled local APIC/x2APIC
records in a checksummed MADT. `smp.rs` matches UIDs and APIC IDs against
the Limine MP response and releases up to seven APs. Each switches to the
kernel CR3 and a private 32 KiB supervisor/NX worker stack with an absent
guard page. APs load the kernel IDT with a matching GDT code selector.
Legacy device IRQs stay on the BSP; wake, invalidate and timer interrupts
use local APIC vectors 240–242. `nosmp`, safe graphics, recovery and PVH
keep the single-CPU scheduler.

Each AP can switch between two resident kernel workers on a local timer
interrupt. An idle worker sleeps with interrupts enabled. The BSP can
dispatch a native main-stack clear; each participant claims disjoint pages,
and the BSP waits for completion before publishing the user PTEs. Desktop
tasks, device drivers and native threads do not migrate to APs. The Monitor
continues to measure BSP task residency only.

`paging.rs` takes up to 1,024 reclaimable 4 KiB frames from the largest
usable Limine span; only the remaining, nonoverlapping part is offered to
the contiguous v1 native runtime. Allocation masks local IRQs and takes
the bitmap lock; zeroing occurs after the frame is exclusively owned.
Independent page tables for `ipc-pair` come from this same bitmap. User
CR3s are BSP-only. For the shared kernel test mapping the BSP publishes a
PTE, invalidates locally, sends IPIs and waits for acknowledgements before
releasing backing. This is a single-address protocol for that window, not
a general migratable user address-space manager.

### Fault reporting

Unexpected kernel traps and Rust panics bypass the console, heap and
filesystem. One CPU emits a bounded COM1 record; another CPU observing
the fatal flag in interrupt context halts. A trap records vector, masked
error/flags, CS and a kernel-text RIP when available. Rust panics record
the source basename and line, not formatted panic arguments. Up to eight
kernel code addresses are recovered from frame pointers within the current
mapped stack page. No GPR payload, CR2, user stack, heap or FPU bytes are
printed. An unavailable or damaged frame chain may produce an empty trace.
`readelf -n kernel.bin` identifies the matching linked kernel; pass the
recorded PCs to `addr2line -f -e kernel.bin` offline. Release builds may
resolve function names without line information.

A user fault has its own record and terminates only that process. The
legacy PVH demand fault remains recoverable only for a not-present kernel
data access to the designated page. No crash report is written to disk.

### Aurora runtime accounting and native desktop

The cooperative scheduler attributes timestamp-counter deltas to the outgoing
task on the boot CPU; a snapshot includes the current unfinished slice. Voryael
Monitor compares consecutive snapshots at a configured interval. Interrupt
and switch overhead are attributed to the interrupted/current task. These
are residency estimates, not instruction counts or per-core hardware counters.
The globally locked free-list allocator reports occupied bytes, including
padding. Disk statistics are read from mounted metadata without a disk scan.

Settings and Monitor are kernel-hosted clients of the compositor. Shared
chart rendering is in `voryael_ui::chart`; see the
[Aurora plan](docs/aurora-development.md) for desktop ABI dependencies.

In opt-in `voryael-app` mode (`zenapp` is an alias), a static ELF starts at CPL3 before the compositor is
initialized, using the runner's dedicated page tables and kernel trap stack.
Syscalls copy bounded buffers via the runner's mapping checks. Notification
history is a fixed-size kernel service shared with the later Control Center;
it does not require a framebuffer during posting. See the
[application ABI](docs/native-app-abi.md) for the supported interface.

On the graphical Live ISO, the desktop can launch the bundled Servo ELF at
CPL3. The window manager owns navigation controls and brokers input, framebuffer
copies, explicitly selected local documents and profile/download access. The
guest process owns DOM, script, layout and painting. Closing it returns its
physical reservation to the kernel; see [Browser](docs/browser-port.md).

### Memory Management 
The kernel implements basic memory management including:
- Physical and virtual memory mapping
- Page table structures for x86_64 architecture  
- Heap allocation system

### Interrupt Handling
Supports:
- IDT (Interrupt Descriptor Table) setup
- Exception handling (0-31 interrupts)
- Basic interrupt controller support  

### Process Management  
Initial implementation includes:
- Simple process structure with states
- Basic scheduler framework 
- PID management

### Diagnostics System
Provides logging capabilities for kernel debugging and monitoring.

### Graphics presentation

The native compositor keeps its logical ARGB scene and cursor underlay in
RAM. Firmware presentation clips and copies into the boot framebuffer;
the opt-in secondary VirtIO backend maps logical damage into scanout pixels
and submits `TRANSFER_TO_HOST_2D` followed by `RESOURCE_FLUSH`. A single
BSP-owned split queue serializes fenced requests. Output reconfiguration
resets the device before reusing backing storage and rebuilds compositor
geometry after releasing the queue lock. The session lock returns to the
firmware console. A separate VirGL readback exercise owns its own context
and target; applications do not share kernel DMA memory. Tiling is a WM
geometry policy and uses the existing animation and input paths.

## Development Environment 

- **Target Architecture**: x86_64
- **Primary Language**: Rust
- **Bootloader**: Limine (UEFI compatible)  
- **Testing Platform**: QEMU virtual machine
- **Build System**: Cargo

This architecture provides a solid foundation for building the Voryael kernel while maintaining modularity and extensibility.
