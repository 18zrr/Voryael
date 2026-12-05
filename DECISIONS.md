# Zenith OS Design Decisions

## Overview
This document records key architectural and implementation decisions made during the development of Zenith OS. Each decision is documented with its rationale, alternatives considered, and current status.

## Core Technology Choices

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

### Decision 5: Custom Zenith FS Development 
- **Status**: Planned
- **Rationale**: Need for complete control over file organization, performance optimization, and data integrity features.
- **Alternatives Considered**: Existing filesystems (complex licensing, less control)
- **Implementation**: Develop custom implementation with journaling capability planned
- **Status**: Future development

### Decision 6: FAT32 Support as Fallback  
- **Status**: Planned
- **Rationale**: Compatibility for boot media and user data interchange.
- **Alternatives Considered**: Other filesystems (complexity, licensing)
- **Implementation**: Add FAT32 driver alongside Zenith FS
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
  Shared integer drawing and motion in `zenith_ui` need no GPU, scheduler change,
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
