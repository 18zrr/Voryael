# Voryael Design Decisions

## Overview
This document records key architectural and implementation decisions made during the development of Voryael. Each decision is documented with its rationale, alternatives considered, and current status.

## Bibata desktop and setup pointer

Use the single GPLv3 Bibata Modern Classic arrow, including its SVG and
license in the source bundle. Rasterize offline for the existing clipped
RGBA compositor. Neither an SVG renderer nor Xcursor is needed in Voryael.

## Core Technology Choices

### Pulsar networking: RustOS transport, Voryael socket ownership

[PARTIAL] Port [RustOS 13da151](LICENSES/RustOS.md) `wlan`, Gen3
transport and MVM command builders. Adapt its VirtIO-Net, Intel Ethernet
initialization and interface management to the existing native PCI and
smoltcp 0.12 paths. Keep one network stack and the existing process ABI.
Bound work per service cycle; firmware waits have independent TSC deadlines.
Use heap-backed contiguous DMA rather than consuming the frame reserve
needed for Browser. Allow 160 MiB in installed kernels for the compositor,
DMA, login KDF and signed review. Embedding the runtimes exceeds the old
16 MiB review image; use [24 MiB when needed](docs/updater.md#on-disk-and-wire-formats).

Pin API 72 and the matching PNVM to the supported layouts. Firmware
redistribution follows Intel's separate unchanged-binary terms. The earlier
boot-module probes are diagnostics. Never infer permission to transmit
from PCI IDs or the presence of firmware. Reject unknown RF combinations,
invalid firmware replies and channels without validated regulatory data.
Treat binary MCC zero as world domain `00` without synthesizing channels.
Without an indoor location source or AFC service, restrict 6 GHz joins to
validated very-low-power (VLP) APs on VLP-client channels, using SAE
hash-to-element and mandatory protected management frames.
Select SoC stabilization and latency-tolerance reporting (LTR) from the
PCI platform independently of RF identity. Require the v2 configuration
command and use only antenna chains supported by both firmware and NVM.
Intel split A-MSDUs start at index one. Allow a shared packet number only
for consecutive indices in the same sequence, key and TID up to LAST.
Keep robust management and non-QoS data replay state independent.
QEMU Ethernet and station protocol tests cannot qualify an AX211.

Keep profile operations in setup and authenticated desktop code. Use
RustCrypto XChaCha20-Poly1305 with fresh random nonces and distinct Argon2id
derivations. The transfer passphrase allows an offline, optional handoff
before a user account exists. Import and reseal only for the first user;
publication removes the pending envelope. This does not encrypt the volume
or guarantee erasure of old journal blocks. The combined GPLv3 kernel ships
with corresponding source, dependency archives and notices. See the
[license and modification ledger](LICENSES/RustOS.md).

Use the portable RustCrypto backends for `x86_64-unknown-none`. This
target disables SIMD, and LLVM failed to generate code for some of the
runtime-dispatched implementations. Set the target-specific flags in
`.cargo/config.toml` and the SHA-1/SHA-2 0.10 `force-soft` features in
`drivers/network/wlan/Cargo.toml`. The Limine release link uses the
existing kernel Makefile. Include the target configuration in the
corresponding source archive so both builds are reproducible.

### Pulsar dock: native port with bounded state

Port the [MIT Noctalia dock logic](LICENSES/desktop-review.md#pulsar-native-dock)
to the existing Rust compositor. Use the launcher catalog rather than
desktop-file matching. Each capture owns an application ID, not an array
offset that can change under the pointer. The eight window slots fit a
bitset; the synchronous app broker supplies only its actual displayed job.
Explorer is multi-instance; independent windows require independently owned
state. Terminal tabs, Disks, and modal foreground programs retain their own
lifetimes. Do not synthesize task windows for them.

Use integer neighboring magnification, rest-position drag boundaries and
hover latching. Adapt quality during expensive animations, then resolve the
requested material at rest. Keep composition in software and submit damaged
pixels to existing display backends. Only a client with a committed surface
can supply a live thumbnail. Avoid screen crops and persistent thumbnail
storage. Keep additional local policy out of theme files via ZP9.

### Advanced Afterglow: resolve colors and materials inside Voryael UI

Keep the freestanding Rust compositor and its existing input, scene and
damage paths. The [upstream review](LICENSES/desktop-review.md) identified
useful navigation, grouping, and control-state patterns. A second window
system would duplicate focus, input and rendering. A framebuffer-wide
filter would also recolor web content and user images. Resolve a palette on
preference changes and pass semantic colors to chrome instead. Use bounded
material caches; use only the wallpaper for terminal transparency. Lock
repaints a fresh background, independent of the last client frame.

Keep the four shell grids and scrollback buffers off the task stack.
The existing shell switches prompts only between commands. This preserves
input history without introducing concurrent execution or a new process ABI.
Theme files exchange visual choices, while local policy, extra placements,
bindings and display modes stay in the profile.

On the supported extended desktop, use the wider logical head for shared
horizontal controls (left on ties). Centering across the entire strip
could cut the clock and menus at the seam. Keep one continuous coordinate
space for dragging and intersect the reserved work area with the destination
head for snapping. Fullscreen remains exclusive, including pointer routing.

### Compile the installer views; replace the Linux controllers

For Eclipse, compile Archinstall-ZFS Slint sources into the installer kernel
using Slint's GPLv3 option and software renderer. Keep Slint state on the BSP.
Only the existing native storage controller can write an installation target;
events during a scan/copy/readback update the view or cancel before account
publication. This keeps the installed shell, login, package subsystem and
desktop independent of Slint. [Source revisions and limits](docs/eclipse-installer.md).

### Install apps with the system; execute them in private address spaces

Bundle system app bytes with the installed kernel so authentication, signed
system updates and system-only rollback work on existing disk layouts. Keep
optional external executables in signed regular-file packages. Removing a
system app changes its launch selection in the existing alternating receipts;
it never runs package hooks or extracts into a profile. No change to boot
module ordering, version, hardware target or installer desktop is necessary.

### Gate radio availability on the data path

The host's AX211 PCI/subsystem pair selects the first bring-up target.
Recognizing that pair or parsing its runtime and PNVM cannot register a
smoltcp interface. Neither file intake nor a WPA2 key-exchange test proves
that a radio installed keys or can pass traffic. In Pulsar, register the
experimental station after firmware and regulatory initialization. Require
a successful association session start, then association and any required
key installation before signaling carrier. Ethernet remains the verified
VM path. USB HCI version and
advertising reports are likewise separate from pairing and profile support.
See the [wireless stage ledger](docs/overhaul-progress.md#stage-wireless-and-bluetooth).

### Setup and login use separate kernel builds

A runtime window or an editable menu flag cannot establish installer or
login isolation. Use separate entry paths and keep the interactive Live
kernel as a developer fallback. Limit the first install layout to a
fully verified blank disk of a known size. Store the credential verifier
outside all user mounts and publish it last. Each UID owns one bounded v5
volume; legacy desktop callers keep their paths without sharing another
user's profile. An interrupted install is never silently resumed on a
possibly unrelated target.

### Rebirth hardware: keep writes on a fixed boot target

The kernel mounts existing volumes only. ATA remains the default so a new PCI
device cannot silently become the system disk; NVMe requires both a PCI
function and a namespace. A failed selection or uncertain completion must
not trigger a retry on another disk. The host can explicitly format a new
fixture file through the same v5 formatter. The original mounted-volume
manifest writer was retired with the old installer in Eclipse. USB optical media
provide a separate read-only source. See the [driver audit and QEMU
results](docs/overhaul-progress.md#stage-xhci-and-nvme).

### Pulsar kernel: make entry ownership local before moving work

The original BSP-only constraint below described the initial Rebirth stage.
Use a private GDT/TSS, IDT, GS save area and RSP0 stack per CPU. Keep
the kernel GS base out of user mode via SWAPGS and disable FSGSBASE.
Standard XSAVE for x87/SSE and optionally YMM needs at most 832 bytes;
require matching component layouts before moving contexts. Use FXSAVE
on older CPUs. Do not copy a live kernel stack or transfer a lock guard.
Keep the BSP as the single device and account broker. Boot interrupt
destinations before drivers, including setup. Serialize the CF8/CFC pair
and bound critical sections rather than serializing all PCI callbacks.

### Pulsar kernel: transfer stopped contexts, not live borrows

Use FIFO tickets and pin the CPU before taking a ticket. Mask local IRQs
before any lock shared with its handler. On a service dispatch borrow one
address space per CPU exclusively; join before changing grants, dropping
frames or copying a message. Re-entry reloads CR3 with global pages off.
Do not recover from a missing remote acknowledgement by freeing memory.
Move only owned contexts, not Browser's stream callbacks or desktop objects.
Scheduling requests use a common bounded virtual-service scale. Charge
residency on the queue owner's clock, excluding paused native brokers;
never subtract samples from different CPUs. Cap one charge at four
requests, bound sleeper credit and rotate equally eligible deadlines.
Independent foreground roots can run in waves of four. Keep one executing
thread per shared root until fault, grant and broker state can be owned
concurrently. Capture CR2 on the CPU that took the fault.

Use counted 4 KiB frames for service COW and a separate immutable zero page
for v1 lazy mappings. Preserve the linear supervisor alias for checked
ABI copies without reserving 512 MiB of contiguous RAM. Back it with
reclaimable 64 KiB runs, reserve before publication and flush before
reuse. Size the buddy trees from validated usable ranges, accounting for
metadata and holes. This trades more expensive first touches for cheaper
reservations and better behavior under memory pressure. Use
fallible, bounded queues and defer copying asynchronous results until the
requesting process supplies a valid destination. Preserve ext4's existing
barrier and account authority; never inherit a device or file grant on fork.

### Pulsar kernel: distribute whole buddy zones across frame banks

The 32-vCPU stress workload hit the worker-join timeout. A controlled
reproduction showed up to 31 pending frame tickets with the allocation
count still advancing. One descheduled ticket owner delayed every CPU.
Keep FIFO ordering within a bank, and keep the original fatal timeout:
the BSP cannot safely reclaim unacknowledged mappings or borrowed jobs.

Partition the metadata once, at whole-zone boundaries, before starting
APs. Prefer the bank matching the logical slot, without reserving any
RAM for a particular CPU. Try every bank on a miss, one lock at a time.
The physical token identifies the bank even when the last reference is
dropped elsewhere. Use an atomic free-page count to arbitrate competing
extent claims without a second lock. A DMA ceiling miss must never
suppress a subsequent unrestricted allocation. See the [reproduction
and regression check](docs/overhaul-progress.md#frame-allocator-contention).

### Pulsar kernel: limit remapping to qualified device paths

Use built-in driver ownership with inventory snapshots, not callbacks
under a registry lock. Enable legacy VT-d only with a covered emulated
Q35 bus, a single usable segment-zero unit and supported DMA paths.
Issue identity IOVAs per requester and page, flush non-coherent table
updates and synchronously invalidate before reuse. An unsupported or
firmware-owned topology cannot be assumed safe to take over. AMD IVRS
describes a different device-table and command/event-queue interface;
detect it and report no OS isolation until it has its own implementation.

NVMe can issue two reads on different PRP pairs. Match by CID, retain DMA
on uncertain completion, and serialize writes and flushes. Preserve journal
order instead of treating command submission as a durability boundary.
Guard cache fills against a newer generation while I/O was in progress.

### Pulsar kernel: verify live mappings and preserve the clock ABI

ELF permissions alone left writable direct aliases and low mappings in
the Limine handoff. Keep the handoff root for AP startup and use a
private four-level root with non-executable direct aliases, read-only
text/rodata aliases and no low identity map. Inspect guest page tables
through QMP. Use validated supervisor copies with WP and feature-gated
SMEP/SMAP. Gate scalar fast returns by personality and CPU, not call
number alone.

Reserve the direct-load stack in the PVH image and put the test fault
above the identity map. A fixed stack at 4 MiB and a probe in the 6–8 MiB
leaf both overlapped the growing executable. Removing a live leaf before
installing the IDT reset the VM. Test the direct entry independently of
Limine and require the fault, readback, prompt and scheduler statistics.

PIT mode 3 delivered about 200 ticks/s under the tested IOAPIC. Use
mode 2 for the public 100 Hz tick and select the monotonic source
independently. Mask idle AP timers. The BSP still wakes for input,
deadlines and service work. Expose firmware design and nominal values
separately from live thermal margin.

### Pulsar kernel: keep failure reporting independent of ordinary locks

Bound UART waits and pin each short BSP console record across preemption.
Bulk output releases its pin between chunks. This keeps the heartbeat
from splitting `kstats` without turning off timer IRQs. The fatal path
uses a separate writer, numeric breadcrumbs and kernel-only stack frames;
it never formats user data or calls the allocator, filesystem or driver
queues. Optional VM retention uses a pre-provisioned two-slot journal.
CRC and a final marker distinguish interrupted writes; they provide no
authentication or guarantee of host power-loss durability.

Use `virtio-scsi-pci` plus `scsi-cd` for the KVM/OVMF optical tests.
Comparisons isolated intermittent ATAPI delays before kernel entry.
Keep BIOS ATAPI, xHCI optical and native disk tests independent of the
firmware transport. See the [measurements](docs/overhaul-progress.md#pulsar-kernel-checkpoints).

### Pulsar kernel: select ATA write width from the host controller

The installed ext4 overwrite test exposed a regression with `rep outsw`.
Keeping the same command, 512-byte data phase, readiness checks and
barriers, replacing only the transfer with individual `outw` instructions
reduced the median by 19 ms on this KVM host. Reads still use `rep insw`.

Default to 16-bit writes. Pack pairs of words into `outl` only for an
unambiguous virtual PIIX3 primary channel with both PCI I/O and channel
decode enabled. Select once during boot. A shell `pci` rescan cannot
change the width or reprobe the crash journal. Do not infer the host port
width from the drive, change controller timings or replay a failed write.
The [QEMU IDE data port](https://github.com/qemu/qemu/blob/v11.1.0/hw/ide/core.c)
and [PIIX capability distinctions](https://github.com/torvalds/linux/blob/v6.14/drivers/ata/ata_piix.c)
were implementation references. No third-party code was incorporated.
See the [installed I/O comparison](docs/overhaul-progress.md#installed-ext4-transactions).

### Pulsar kernel: select one visible console at boot

QEMU tracing of a warm `cat` showed more than 15,000 accesses to the
legacy text aperture even though the desktop owned the display. Keep
COM1 as the boot log and select VGA text only in the absence of a
linear framebuffer. Cache that decision on the BSP before the first
clear. Do not query the framebuffer lock from a diagnostic writer.
Keep recovery output on its own renderer and raw serial-only diagnostics
out of Terminal. The shell retrieves an owned file preview and releases
the mount table before sanitizing or printing it. Verify the graphical
result against `echo`, and read back actual VGA cells on direct PVH.

### Rebirth core (historical): keep the v1 trap stack and user contexts on the BSP

The existing syscall return path has one TSS/RSP0 and one saved kernel
stack. Letting those contexts migrate would invalidate the desktop broker
and Servo's TLS and FX save/restore assumptions. Secondary CPUs therefore
schedule guarded kernel workers; paired CPL3 services get distinct page
tables and take PIT or syscall turns on the BSP. Prefer Limine MP startup
to a new real-mode trampoline. Keep panic output allocation-free and
symbolize against the linked ELF offline. The
[core-stage ledger](docs/overhaul-progress.md#stage-core-architecture)
records the upstream revisions, alternatives and tested limits.

### Decision 1: Rust as Primary Language
- **Status**: Implemented 
- **Rationale**: Rust provides memory safety without garbage collection, excellent performance for system programming, and strong tooling support for building reliable operating systems.
- **Alternatives Considered**: C/C++ (too error-prone), Go (garbage collection overhead)
- **Implementation**: All kernel components written in Rust
- **Status**: Active

### Decision 2: Monolithic Kernel Architecture  
- **Status**: Implemented
- **Rationale**: Simpler design for initial development, better performance due to reduced context switching and communication overhead.
- **Alternatives Considered**: Microkernel (more complex, potential performance issues)
- **Implementation**: Single kernel binary with all core services
- **Status**: Active

### Decision 3: Limine Bootloader Selection
- **Status**: Implemented  
- **Rationale**: Limine is actively maintained, well-documented, supports UEFI booting, and has a clean API for bootloader configuration.
- **Alternatives Considered**: GRUB (more complex setup), rEFInd (less community support)
- **Implementation**: Using Limine as the primary bootloader
- **Status**: Active

### Decision 4: x86_64 Architecture Target
- **Status**: Implemented
- **Rationale**: Modern hardware compatibility, good performance characteristics, wide developer tooling support.
- **Alternatives Considered**: ARM64 (limited desktop availability), i386 (deprecated)
- **Implementation**: All code compiled for x86_64 target
- **Status**: Active

## Filesystem Design Choices

### Pulsar: gate native ext4 behind independent recovery evidence

[WIP] Adapt the MIT `rust-fs-ext4` driver at `caf015b339a697936289c0b35eff540ea0c76a9b`
in one `no_std` workspace crate. Use its standard ext4 metadata and JBD2
encoding with native I/O, locks, CRC32C and runtime callbacks. Require an
internal checksummed log and immediate checkpointing rather than direct
home writes. Keep read-only inspection separate from exclusive recovery.
Constrain account mounts by GPT bounds, expected UUID, trusted identity
and verified inode ownership. Keep boot updates and package rollback
separate from filesystem replay. Use the existing 192 MiB geometry, rebuild
the test ESP at 141 MiB and place the 16 MiB system partition in GPT 6.
Keep root-owned credentials and package sets off the user volumes. Retain
dual receipt sectors so an interrupted inactive-bank write cannot select
itself. Refuse migration of enrolled or populated stores until the transfer
can preserve their trust and replay state. Preserve v5 until conversion and rollback
can be verified without losing the source. See [source comparison and gates](docs/filesystem-overhaul-progress.md).

The local Pulsar installer ISO pairs `installer-media,ext4-qualification`
with `installed-system,ext4-qualification`. Keep ISO9660 and the FAT32
ESP for boot compatibility. Ship zeroed ext4 slots so setup generates
independent filesystem identities on each confirmed install. Preserve the
previous v5 image by digest. This development build does not retire v5 or
authorize production deployment.

### Pulsar: Chromium OOBE on the native framebuffer (2026-12-20)

Reviewed Chromium `109d80b848a8da0275b1a4d8fad79452007c76cc`
(`chrome/browser/resources/chromeos/login`, `docs/login/oobe.md`) and
platform2 `6a1b89b982c5a18a11775ebfd599992ac3fa0204` (`installer`).
The Chromium BSD terms allow adaptation and redistribution alongside GPLv3
Slint with the notices retained. Source snapshots are under `target/oobe/upstream`.
Before replacing the previous wizard, the following boundaries were chosen:

| Upstream | Decision and reason |
|---|---|
| Welcome, Network, OsInstall, LocalPasswordSetup, ThemeSelection | Compile the pinned HTML/TS subset offline. Preserve `for-step`, `initializeLoginScreen`, button handlers, `setUIStep`, `userActed`, localization keys and loading states. No guest JS parser. |
| DisplayManager, MultiStepMixin, LoginScreenMixin | Port hide/show, event dispatch, step lookup, focus and reset to a single native window. Chromium WebUI bindings, Polymer, Mojo and the privileged `chrome.send` bridge do not exist on bare metal. The current Browser is a post-login client and cannot provide Ash or WebUI. |
| Adaptive/loading dialogs, buttons, i18n, accessibility, transitions | Translate slots, orientation sizing, focus rings, language bindings and motion to Slint software rendering. Replace Lottie, Google art/fonts, ChromeVox, webviews and online catalogs with local assets, native controls and bounded plain text. |
| NetworkSelectLogin, password and theme services | Replace CrosNetworkConfig, Gaia tokens and Ash PrefService with native driver status, Argon2id and Voryael preferences. Never dispatch unsupported enterprise, telemetry or Quick Start actions. |
| platform2 chromeos-install / postinst | Retain partition, copy, verify and publish phases. Its Rust CLI uses nix, subprocesses, Linux devices, cgpt, vboot and ChromeOS partition slots. Those are incompatible with Limine and the native ext4 layout. Keep native GPT, FAT32 image, JBD2, device barriers and readback. |

### Pulsar: SATA path for the native installer

Reviewed Redox `drivers/storage/ahcid` (Cargo.toml and src/main.rs, 2026-12-20).
Its daemon uses Redox syscalls, pcid, event queues and DiskScheme. No code
import. Use the existing Voryael PCI BAR and DMA page APIs for a bounded
AHCI 1.3.1 polling path, restricted to an Intel ICH9 AHCI function and
port zero. Identify, 512-byte logical sectors, LBA48 DMA and FLUSH CACHE EXT
are required. Never redirect a failed installed route to another disk.

### Pulsar: deployment and enrollment have separate commit points

The installer owns one offline, SHA-256-bound template. Blank-check and
flush before writing a retry marker. A retry rechecks the full device,
including expanded gaps, and permits only zeroes or the same routed payload.
Remove retry authority before formatting: a partially formatted filesystem
cannot be distinguished safely from newly added user data by a copy check.
The installed kernel alone exchanges the pending account file for real
credentials. An independent intent bridges JBD2 and the raw root locator;
recovery can publish the prepared result but cannot grant a session.
Use fixed-width disk selectors in both Limine entries. Offline QEMU trials
reconstruct the controller from a bounded ESP copy, never arbitrary arguments
from the boot menu. See [wire formats](INTERFACES.md).

### Pulsar: bound system updates by review media capacity

The installed kernel with the shared first-run renderer is about 15 MB.
The old 8 MiB system limit rejected a real signed test candidate. Use the
existing 32,768-sector medium minus sector zero for the complete signed
bundle in the signer, downloader, host verifier and guest. Package sets
remain bounded by their separate 480 KiB banks. No change to signed
fields, replay policy, ticket location or on-disk layout is required.

### Pulsar: expand installed ext4 storage without expanding the ISO

Use the 192 MiB image as a template and support blank ATA targets through
50 GiB. Keep the BIOS area and transaction sectors fixed. Shift the 141 MiB
ESP and 16 MiB system partition together, preserving their internal offsets.
Use whole MiB for the profile expansion, keeping the minimum second slot
blank on single-account systems. The installer and login broker share the
checked layout. The updater independently derives it and streams partition
fingerprints. Keep the namespace audit at 8,192 inodes per volume by
adjusting inode density rather than scaling the kernel heap with disk size.
The installer sector limit and its error message derive from the ext4
audit limit. At 50 GiB the block ownership map is at most 1,600 KiB.
Up to 400 groups fit seven descriptor blocks per table and need at least
one inode-table block (16 inodes) per group. The largest installed profile
has 399 groups and 6,384 inodes. This stays within LBA28 and preserves
the existing per-file limits and layout of previously installed disks.

### Rebirth storage: retain v5 and defer persistent snapshots

V5 already stages metadata and can publish replacement extents transactionally.
A write-through cache and an additional journal CRC fit the existing format.
Persistent snapshots would need versioned roots, durable ownership for shared
extents, space reservation and safe reclamation across generations. An older
v5 allocator could reuse blocks still referenced by a snapshot. RedoxFS's
rotating headers belong to a different format and do not resolve that issue.
Do not expose snapshot/restore, silently convert media or change the magic.
A future incompatible format needs explicit opt-in, an independently verified
offline backup, a separate destination and a tested route back to the original.

### Decision 5: Custom Voryael FS Development
- **Status**: Planned
- **Rationale**: Need for complete control over file organization, performance optimization, and data integrity features.
- **Alternatives Considered**: Existing filesystems (complex licensing, less control)
- **Implementation**: Develop custom implementation with journaling capability planned
- **Status**: Future development

### Decision 6: FAT32 Support as Fallback  
- **Status**: Planned
- **Rationale**: Compatibility for boot media and user data interchange.
- **Alternatives Considered**: Other filesystems (complexity, licensing)
- **Implementation**: Add FAT32 driver alongside Voryael FS
- **Status**: Future development

## Graphics Architecture Decisions

### Decision 7: Framebuffer First Approach 
- **Status**: Planned  
- **Rationale**: Start with basic graphics capabilities before implementing advanced features like Vulkan.
- **Alternatives Considered**: Direct GPU access (complexity, hardware dependency)
- **Implementation**: Basic framebuffer implementation initially
- **Status**: Future development

### Decision 8: Vulkan Support as Long-term Goal
- **Status**: Planned
- **Rationale**: Modern graphics API with good performance and cross-platform support.
- **Alternatives Considered**: OpenGL (deprecated features, older approach)  
- **Implementation**: Vulkan driver planned for later phases
- **Status**: Future development

## Security and Isolation Design

### Decision 9: Single User Account Initially 
- **Status**: Implemented
- **Rationale**: Simplified initial implementation focused on core functionality before complex security model.
- **Alternatives Considered**: Multi-user support (complexity, time investment)
- **Implementation**: Basic single user account with password login
- **Status**: Active

### Decision 10: Simple Permission Model  
- **Status**: Planned
- **Rationale**: Start simple and expand security features incrementally.
- **Alternatives Considered**: Complex ACL systems (overkill for early development)
- **Implementation**: Basic permissions model planned
- **Status**: Future development

## Development Process Decisions  

### Decision 11: Git Monorepo Structure  
- **Status**: Implemented
- **Rationale**: Simplified dependency management, easier version control across components.
- **Alternatives Considered**: Separate repositories (complex coordination)
- **Implementation**: Single repository with clearly separated directories
- **Status**: Active

### Decision 12: QEMU Testing Environment 
- **Status**: Implemented
- **Rationale**: Safe testing environment that doesn't risk host systems or require physical hardware.
- **Alternatives Considered**: Physical testing (limited, risky)
- **Implementation**: Development and automated tests in QEMU
- **Status**: Active

## Component Interactions

### Decision 13: Clear Interface Contracts 
- **Status**: Implemented  
- **Rationale**: Ensures modularity and maintainability.
- **Alternatives Considered**: Tight coupling (hard to maintain, debug)
- **Implementation**: Defined interfaces in INTERFACES.md
- **Status**: Active

## Testing Strategy

### Decision 14: Automated Test Suite 
- **Status**: Planned  
- **Rationale**: Ensures code quality and prevents regressions.
- **Alternatives Considered**: Manual testing (inconsistent, time-consuming)
- **Implementation**: Unit tests for core components
- **Status**: Future development

## Documentation Approach

### Decision 15: Comprehensive Documentation 
- **Status**: Implemented  
- **Rationale**: Critical for system maintainability and developer onboarding.
- **Alternatives Considered**: Minimal documentation (difficult to maintain)
- **Implementation**: Document all interfaces, decisions, and processes
- **Status**: Active

## Future Expansion Planning

### Decision 16: Linux Compatibility Layer Design 
- **Status**: Planned
- **Rationale**: Preparing architecture for future compatibility with existing software.
- **Alternatives Considered**: Direct Windows compatibility (complex)
- **Implementation**: System call translation layer planned
- **Status**: Future development

## Review and Update Process

### Decision 17: Regular Decision Review 
- **Status**: Active

### Decision 18: Validate the v5 directory tree at mount
- **Status**: Implemented for Aurora.
- **Decision**: Replay committed transactions first, then check block
  ownership and walk the directory tree before exposing the writable volume.
  Every live non-root inode must be reachable by exactly one entry; v5 does
  not implement hard links. A failed check leaves the volume unmounted.
- **Rationale**: The 64-inode limit makes the walk bounded. Guessing which
  name to keep or which blocks to free could discard recoverable user data.
  This needs neither an on-disk format change nor an automatic repair step.
- **Rationale**: Ensures decisions remain valid as the project evolves.
- **Alternatives Considered**: Static decision making (rigid)
- **Implementation**: Periodic review of all major design decisions
- **Status**: Active

### Decision 19: Retain the software scene and share pixel-space UI components
- **Status**: Implemented in Nebula.
- **Decision**: Keep the native compositor and its existing three RAM surfaces.
  Compose wallpaper and windows without the pointer, presenting changed spans
  for scene updates and just the old/new cursor rectangles for passive motion.
  Keep the presented image cursor-inclusive for F10 captures. Mode changes and
  display flips invalidate the full presentation.
- **Rationale**: Aurora's 1280×800 pointer benchmark spent most of a vCPU moving
  only a cursor. The retained-scene path avoids a full desktop traversal there.
  Shared integer drawing and motion in `voryael_ui` need no GPU, scheduler change,
   filesystem format change or additional full-size buffer.

### Decision 20: Port Servo at the native userspace boundary
- **Status**: The Live ISO launches the native WebView. QEMU verified
  desktop input, guest HTTP, TLS success and certificate failures, tab
  switching, resize, reopening, saved files and SQLite bookmark/history rows.
- **Decision**: Target the static `zenapp` ABI first. Keep document parsing
  outside the kernel and separate from the Linux ABI experiments. Require
  a native WebView before replacing the working companion or registering
   default handlers. See the [audit and acceptance gates](docs/browser-port.md).
- **C runtime**: Cross-build Picolibc for the guest. Route the mixed-language
  `std::alloc::System` and C allocations through one allocator so Servo's
  memory profiler and native libraries can query either kind of pointer.
- **Fonts and TLS**: Use statically linked LLVM libc++ for Servo's font
  sanitizer and FreeType for WebRender's glyph masks. Keep parsing and
  rasterization in userspace. Use AWS-LC with the guest entropy source and
  a bundled WebPKI trust store. Hyper uses Tokio `TcpStream` and Mio over
  native outbound descriptors. Park on socket interests and a wake counter;
  DNS queries use independently cancellable handles.
- **Graphics**: Use statically linked SWGL rather than a host rendering
  service. Share one context among WebViews in a painter process because
  SWGL keeps the current context and shader state process-wide.
- **Profile and GC memory**: Give SQLite positional access to bounded files
  under a separate `BrowserData` grant, with exclusive handles and rollback
  journals. Give the JS interpreter private, non-executable anonymous pages;
  its protection calls cannot modify code, heap or stack mappings.

### Decision 21: Voryael identity over the existing storage and app ABI

- **Decision**: Brand new builds as Voryael without changing the release
  series, filesystem layout or v1 binary ABI. Prefer the new desktop
  preference path and retain the legacy file for booting old media.
- **Distribution**: Name new artifacts `voryael-*`; preserve previously
  published assets and tags. Use both Limine El Torito entries for new
  Live ISOs.
- **Repository**: Keep the existing origin until separately approved.
  Configuration and the rename checklist are in [the progress ledger](docs/overhaul-progress.md).

### Decision 22: trial a copy of an installed VM; publish packages by bank

Existing single-ESP installations have no spare boot slot. Keep an
unchanged active image throughout a system trial; bind approval to the
candidate and baseline, then replace the stopped image atomically. Save
previous system files separately so recovery preserves newer user data.
Package sets fit in the reserved, initially blank account-partition
extension. Flush the inactive bank before publishing a checksummed commit
receipt. Neither procedure repartitions a user's disk. Host-only signing
and role-specific public delegation keep private keys out of the kernel.

### Decision 23: keep firmware console and native rendering independent of GPU tests

Only claim a secondary modern VirtIO GPU for scanout; keep the boot adapter
available for login, installer and recovery. Preserve the CPU scene on every
backend. A fenced VirGL resource test is a separate capability from desktop
acceleration. Intel plane inspection and the boot-gated offscreen BLT
exercise use one exact device ID; neither enables physical modesetting.

### Decision 24: retain native window ownership during desktop modernization

Keep pure layout, motion, materials and style decoding in Voryael UI. Keep
dispatch in the current compositor until userspace has an isolated graphical
shell protocol. Preview only geometry and public app identity. Use bounded
CPU filtering where no accelerated scene implementation exists. Preserve
both existing installer isolation and the installed login gate.

### Decision 25: Pulsar input, presentation and personalization

Reuse modern PCI capability validation and split queues for one optional
VirtIO multitouch device. Interpret slot/tracking reports in the no_std UI
crate, with no mouse-to-touch inference. Keep credential entry separate.
Use a persistent VirGL texture for optional final blits; keep the CPU scene
authoritative for screenshots, fallback and reproducible pixel comparisons.
Use exact backdrop comparison instead of a hash to prevent stale content.
Cache only three bounded size classes and clear them on lock.

Keep ZP v5/v6 readable. ZP v7 validates all indexed fields and bindings.
Theme and icon exchange uses separate bounded data-only records; complex
asset conversion stays in host tools. Keep existing application ABI and
filesystem versions. Stage and verify ISO copies before replacing aliases,
preserve differing builds by digest and guard published tags.
