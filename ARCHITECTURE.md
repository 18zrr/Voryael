# Voryael Architecture

## Overview
Voryael is a custom operating system built from the ground up with a monolithic kernel architecture. It's designed to be completely independent of existing Linux distributions or systems.

## Components

### Desktop scene and state

`gui/voryael-ui/src/dock/` implements the freestanding Noctalia-derived
snapshot and layout, animation math and bounded configuration. One native
`kernel/src/wm/dock/` instance follows a selected logical output. It resolves
catalog IDs against the window stack and active foreground surface before
painting. The stable rest row determines drag insertion and reserved space;
the sampled row drives both hit tests and paint. `start_menu.rs` shares pin
order. Explorer owns a separate navigation, transfer, tab and draft state
per window. The focused Explorer occupies the existing shell-facing state;
other states are parked by window slot and exchanged on focus.

A foreground surface commit gives the modal job the active indicator and
settles any outgoing Launchpad or focus transition in that frame. The
broker can then block for input. Dismissal restores focus from the retained
window stack. The overview resolves its covered dock before revealing the
workspace, avoiding a second slide over the returning desktop.

The dock restores a bounded, pre-overlay underlay for isolated motion.
Client damage, scene motion, incompatible overlays or a missed allocation
fall back to the full compositor. The icon cache contains only rasterized
marks. A separate `GlassCache` compares live backdrop pixels before reuse.
Browser previews read its committed frame directly. Lock and logout revoke
the overlay, caches, captures and animation state.

The compositor in `kernel/src/wm.rs` resolves `voryael_ui::design::Appearance`
once per style change. `wm/editor.rs` owns the temporary preview, `wm/prefs.rs`
the profile transaction, and `wm/panel.rs` the secondary bar and three widget
slots. The same logical rectangles drive painting, pointer hit tests and work
area reservations. Monitor supplies cached volume samples to the desktop.
Explorer advances a queued paste one file transaction at a time.
The graphical shell dispatches tab changes to `task.rs`, which owns the
command buffers. `framebuffer.rs` keeps per-tab grids, cursors and scrollback.

### Installed foreground processes

The installed kernel carries a read-only archive of system-package ELF
files. They execute at CPL3 with independent page tables. The BSP issues
up to four runnable stages on distinct eligible CPUs, joins the batch, then
processes effects in pipeline order. An empty/full pipe parks the reader/writer
until its peer makes progress. A suspended
Browser retains its own saved register/FPU frame across foreground launches.
Disk access, display and networking remain in the kernel; document snapshots,
copied pixels, terminal endpoints and socket descriptors are scoped to a
launch. The [ABI and limits](docs/native-app-abi.md#installed-foreground-abi-v1)
are independent of both the boot service pair and the Linux ELF experiment.

### Installer and installed sessions

The ISO's `installer-media` kernel branches before filesystem mounts,
app launch and the desktop scheduler. Setup polls Ethernet for DHCP while
showing the wizard; installation is independent of the network. Its offline payload is
a 192 MiB GPT template built in private regular files. `partition::install`
maps it onto a blank 192 MiB–50 GiB disk using two small GPT buffers.
It expands the profile slots, shifts the ESP and root, and regenerates
both GPT checksums. Setup checks the entire disk before writing and
flushes data before publishing first-run eligibility. `setup/deploy.rs`
checks the embedded template digest, identity, exact layout and write
authorization. `setup/first_run.rs` replaces the pending record once using
JBD2 and an independent enrollment receipt. The installed kernel validates
the layout against capacity and the account-bound split. The separate
`installed-system` kernel accepts only its installed boot configuration.
It authenticates before mounting a user's private volume or starting any
interactive task. Disks reads identity and GPT metadata; native applications
never receive a disk handle. See [layout, trust boundaries and test
commands](docs/overhaul-progress.md#stage-installer-media-accounts-and-disks).

### Voryael Kernel

PCI enumeration discovers up to eight Ethernet controllers and one selected
Gen3 radio before the setup/installed split. `net::Manager` owns one smoltcp
interface and socket set per registered NIC. VirtIO 1 split rings and
8254x/82574L descriptor rings are polled. `net::poll` services Intel firmware
before taking the socket lock. MSI vector 82 signals progress; firmware,
authentication and recoveries stay in BSP context. A radio enters the
registry after firmware initialization and exposes Ethernet frames only
after association and required key installation. On loss, the manager
withdraws the affected addresses, routes and DNS servers and aborts its TCP
streams. Existing application descriptors remain scoped to their NIC.

The heap is 160 MiB for installed kernels, 128 MiB otherwise. Checked,
page-aligned contiguous allocations in the kernel mapping back the NIC
rings, firmware and packet buffers. Drivers stop bus mastering before
releasing device-owned queues. No Linux networking or compatibility layer
runs in Voryael. See [the port and hardware gates](docs/wifi.md).

xHCI services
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
- **Pulsar development installer**: standard ext4 system and account volumes with checksummed internal JBD2
- **Earlier installed profiles and developer disk fixtures**: Voryael FS v5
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
provisioned volume. NTFS and external ext4 have read-only block adapters. See the
[mount contract and format limits](docs/wiki/Filesystems.md).

`AccountVolume` extends `FileSystem` for trusted desktop and application
brokers. `PrivateProfile` owns a UUID-checked ext4 mount and exposes only
its account subtree. The kernel supplies identity, time, bounded I/O and
controller flushes. The native `no_std` core implements standard on-disk
metadata, a bounded clean cache and full-data JBD2 with immediate
checkpointing. Failed writes and syncs retire the writer; unmount consumes
the mount before shutdown of its controller. `SystemRoot` confines UID 0
to fixed system paths. The login broker reads `/etc/accounts` from this
mount; the updater stores signed banks in `/var/packages`. Neither system
path is exposed in the desktop namespace. Independent dual receipts
select the active package bank; the host boot update publishes an entire
verified disk candidate. See [recovery order](docs/filesystem-overhaul-progress.md#journal-cache-and-recovery).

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
`kernel/src/block.rs` routes the fixed filesystem regions to ATA, the
selected NVMe namespace or ICH9 AHCI port 0. `kernel/src/ahci.rs` maps
BAR5, submits a single DMA command at a time and requires FLUSH CACHE EXT.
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
- **Voryael Installer**: `compile_oobe.py` lowers Chromium OOBE screen,
  step, event and localization bindings to Rust. Slint renders the native
  port of the adaptive and loading dialogs on both boot paths. A single
  BSP event loop services native keyboard/pointer input,
  PIT timers and software-renderer damage on the Limine framebuffer. See
  [platform, storage and licensing boundaries](installer/slint/README.md).
  Try Voryael drops setup and starts the desktop on a fresh RAM volume.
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

### Platform ownership and SMP

On a normal Limine boot, `acpi/madt.rs` checks enabled local APIC/x2APIC
records in a checksummed MADT. `smp.rs` matches UIDs and APIC IDs against
the Limine MP response and releases up to 31 APs. Each CPU owns a GDT,
TSS, IDT, GS save area, 64 KiB privilege stack and 16 KiB emergency IST1
stack. APs switch to the private kernel CR3 and two guarded 32 KiB worker
stacks. One publication freezes the dense logical CPU set after startup.
`nosmp`, safe graphics, recovery and PVH retain a BSP-only path. AP
startup and TLB acknowledgement timeouts are fatal: memory cannot safely
be handed back with an unresolved reference.

Platform order is ACPI → local APIC and MP → IOAPIC or PIC → PCI scan →
remapping policy → wireless, USB and Ethernet discovery. This precedes
installer dispatch. Device messages target the BSP. APIC vectors 240–242
implement wake, range invalidation and local quantum. A masked timer and
`sti; hlt` park an idle AP. The BSP retains PIT mode 2 for input and ABI
ticks. `timer.rs` separately selects invariant TSC with a known CPUID ratio,
validated 64-bit HPET or PIT, and anchors realtime to the RTC. ACPI fixed
events are handled outside interrupt context with the unsaved-draft check.
SMBIOS inventory describes design capacity and nominal temperature. The
optional Intel digital sensor reports thermal **margin**, not temperature.

`smp/work.rs` lends one exclusive `Send` actor to each available CPU, choosing
the least-used eligible AP by completed slices. A placement conflict waits
for a later wave. Release/acquire publication and completion bracket the
entire loan. User slices stop on a trap and return on kernel CR3. Capture
copies from the private RSP0 stack into the same owned buffer consumed by
the previous IRET. No worker retains that pointer. Native and compatibility
threads can migrate at those boundaries with FS and extended state. Only
one thread per shared root executes at a time. PTE changes, faults, signal
delivery, device and account operations and non-`Send` endpoints belong to
the BSP. Monitor reports BSP task residency; use `kstats` for AP activity.

`scheduler.rs` charges bounded, weight-scaled service to the outgoing
entity. Tasks at or below runnable weighted-mean service are eligible;
earliest virtual deadline wins with rotating ties. Wakeups retain debt but
do not accumulate unlimited credit. Desktop and thread schedulers measure
residency on their owning CPU. Native broker pauses are excluded. The two
worker lanes use equal local timer requests. Ineligible or sleeping tasks
are not chosen to fill idle time.

### Mapping and physical ownership

The Limine handoff root is still in use by starting APs. The BSP builds
its own supervisor root, omits the low identity map, makes the direct map NX
and splits its large leaves over kernel text and rodata to remove write
aliases. RX code, read-only data, writable requests and RW data have separate
ELF loads. CR0.WP is on, SMEP/SMAP depend on CPUID, and user copies use
validated supervisor aliases. PGE, PCIDE and FSGSBASE stay off. Slot 507
holds the native alias, 508 uncached MMIO and 509 the APIC and worker stacks.

Direct PVH entry has its own boot contract. `startup.s` switches to a
512 KiB stack in the linked image's BSS. `page_table.rs` retains the low
4 GiB identity map and prepares one absent leaf at virtual 4 GiB, backed
by a linked, aligned page on the first fault. This text-only probe has
no Limine memory map, AP handoff or general frame pool.

The BSP starts COM1, discovers the display through the entry mapping and
selects one on-screen console. VGA text at physical `0xb8000` is the
fallback when no linear framebuffer was found. Graphical boots use the
recovery renderer or the current Terminal tab. Console output never
needs the framebuffer mapping lock to decide which display is active.

`memory::Layout` sizes metadata from disjoint whole-page Limine intervals.
`paging.rs` permanently excludes that prefix from its largest span. Each
physical 4 MiB zone has an order-0..10 buddy tree and byte reference counts.
The cap is 16,384 zones (at most 64 GiB); holes and fragmentation reduce
usable capacity. Logs separate metadata, unmanaged and available pages.
`paging/pool.rs` divides the zone metadata across 32 cache-line-aligned
banks. A CPU tries its own bank first and can fall back to every other
bank, respecting the device's last addressable byte. A token records the
bank, local zone, page and order. The bank lock owns the tree and reference
counts, while one atomic page count enforces the native-window reserve
across banks. The heap is separate: reclaimable slabs
serve 16–512 byte classes over a coalescing first-fit allocator.

`Frame` owns a zeroed 4 KiB page. Service fork shares private pages read-only;
write faults copy or promote the last owner. `Extent` owns 16 contiguous
frames for the virtually linear 512 MiB native window. A live bitmap per
extent lets stack release, unmap and discard return empty runs. Reserve
every needed run before publishing changes. Clear new bytes before exposure.
Leave 4 MiB for other frame consumers. V1 anonymous reads can alias immutable
zeros; fault-around stops at a protection change, private page or hole.
Retire user and supervisor translations before freeing a backing run. Large
local retirements reload CR3; a parallel main-stack clear additionally
requires an acknowledged shared-range shootdown. No swap or heap expansion.

### Device and storage ownership

`pci/registry.rs` records 64 built-in device identities, starts, mastering
and vector state. Owners probe, service and stop hardware outside its lock.
On the qualified Q35 topology, `pci/iommu.rs` installs one legacy VT-d root
with a domain per DMA requester. Only issued pages have identity IOVAs.
Mappings are revoked and invalidated before buffers return to an allocator.
`devices` distinguishes active translation from an unisolated platform.
See [DMA and failure contracts](INTERFACES.md#dma-and-block-completion).

Aligned ext4 reads use bounded sector batches. NVMe can overlap two reads,
each with separate PRP pages and command identity. Writes and barriers
remain ordered. Mount ownership, JBD2 replay and the ext4 installation
format are independent of this optimization. Power-off and restart stop
networking, detach/flush filesystems and quiesce NVMe, AHCI and xHCI before
firmware power control.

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
data access to the designated page. `diagnostics/trace.rs` keeps 128 numeric
events and cache-line separated counters. The heartbeat watchdog records
a 500-tick stall without attempting recovery in an IRQ. With an explicitly
provisioned file-backed ivshmem page, `crash/store.rs` rotates two validated
records without filesystem I/O. See [the record layout](INTERFACES.md#crash-journal).

### Aurora runtime accounting and native desktop

The preemptible scheduler attributes timestamp-counter deltas to the outgoing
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
physical extents to the kernel; see [Browser](docs/browser-port.md).
`process::Lease` tracks native and foreground jobs by non-recycled PID,
owner, parent and state. A partial launch drops its leases. The boot pair
uses a separate two-endpoint namespace with one waitable child per parent.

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

### Scrollable desktop

The hosted-testable no_std UI crate owns signed strip geometry, workspace
compaction, style decoding, spring integration and backdrop filtering.
The existing cooperative WM binds these to stable window slots and the
stacking order. Layout groups are separate from focus order. Each tiled
window keeps the original floating rectangle. Minimized windows retain their
workspace. Foreground ABI surfaces still follow the existing exclusive path.
Authentication constructs a fresh wallpaper outside the desktop scene.
The installed lock can reuse the empty presentation allocation and drops
blur caches before running Argon2id. `kernel/src/touch.rs` polls optional
VirtIO contact reports in the cooperative shell. Input and GPU devices
use separate queues with shared PCI validation. The VirGL path uploads
damaged logical pixels and scales to the output resource. CPU scene data
remains available to the fallback presenter.
See [integration notes](docs/visual-overhaul-progress.md).
