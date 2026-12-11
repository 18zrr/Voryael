# Voryael Design Decisions

## Overview
This document records key architectural and implementation decisions made during the development of Voryael. Each decision is documented with its rationale, alternatives considered, and current status.

## Core Technology Choices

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
that a radio installed keys or can pass traffic. Keep Ethernet as the only
network backend until radio and security gates pass. USB HCI version and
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

### Rebirth core: keep the v1 trap stack and user contexts on the BSP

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
