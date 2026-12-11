# Voryael Interfaces

## Overview
This document specifies the interfaces between various components of Voryael. These interfaces define contracts, data structures, and protocols that ensure modularity and maintainability.

## Kernel Interface Contracts

For the implemented native app entry point, use the
[Voryael x86_64 ABI v1](docs/native-app-abi.md). The conceptual interfaces
below are not the syscall numbers of the `zenapp` dispatcher.

The opt-in [`ipc-pair` service ABI](docs/native-app-abi.md#paired-service-entry-ipc-pair)
uses process-local endpoints and an explicit RO shared-page grant. The
existing desktop and Browser entry points do not grant these capabilities.

Authenticated installed jobs use the [foreground ABI v1](docs/native-app-abi.md#installed-foreground-abi-v1):
process-local stream pipes, an optional terminal, selected documents, RGBA
presentation and endpoint-scoped outbound TCP. Start, Explorer and the
console use the same package and grant checks.

### Boot storage selection

The [signed update ABI](docs/updater.md#on-disk-and-wire-formats) is separate
from the application ABI. System and package delegations have distinct
roles and independent sequence floors. The installed shell and Settings
share the package transaction entry point; no installer command exposes it.

`installer-media` and `installed-system` are dedicated builds. The installer
accepts `installer`, `installer ax211-fw`, `installer safe ax211-fw` or `installer diagnostics` and does
not mount a default disk. The installed build requires
`installed browser-app zenapp-document` with an optional exact `ax211-fw`
suffix for the two Intel modules, or the exact safe entry
`installed safe browser-app zenapp-document ax211-fw`. Both require login.
Successful login selects exactly the
validated private v5 partition. The general
developer boot rules below apply to the separately built Live kernel.

`net` reports wired network state and read-only Wi-Fi inventory. `ble` reports
USB controller state and advertising-report count; `ble scan` requests one
bounded passive scan only when a single controller is ready. These are
desktop controls, not app grants or installer commands. Installer `W` is
read-only, and its optional DHCP command remains wired.

With no `disk=` argument, the primary ATA master is the filesystem target.
`disk=ata` selects it explicitly. `disk=nvme@00:04.0/1`, for example,
selects PCI segment zero, hexadecimal bus `00`, device `04`, function `0`,
decimal namespace `1`. Unknown, duplicate or unavailable selections leave
storage unavailable. The selected namespace must have 512-byte logical
blocks without metadata. Voryael FS v5 starts at LBA 4096 on either target.
Blank media remain blank. `noxhci` disables xHCI for boot diagnostics.

An explicit `disk=` plus `volume=fat32-ro|fat32-rw|ntfs-ro|ext4-ro`
selects a whole foreign volume instead of the normal layout. `part=N`
selects a one-based GPT entry. Filesystem paths and flushes are relative
to that bounded device; `rw` for FAT32 requires the private redo trailer.
See [Filesystems](docs/wiki/Filesystems.md) for admission and shell access.

### System Call Interface
```
fn syscall_handler(id: u64, args: [u64; 6]) -> u64 {
    // Handle system calls from userland
    match id {
        0 => sys_read(args[0], args[1], args[2]),
        1 => sys_write(args[0], args[1], args[2]),
        2 => sys_open(args[0], args[1]),
        3 => sys_close(args[0]),
        _ => 0xFFFFFFFFFFFFFFFF // Invalid syscall
    }
}
```

### Memory Management Interface
```rust
pub struct MemoryRegion {
    pub start: usize,
    pub end: usize,
    pub flags: MemoryFlags,
}

pub enum MemoryFlags {
    Readable,
    Writable, 
    Executable,
    Present,
}
```

### Interrupt Handler Interface
```rust
pub trait InterruptHandler {
    fn handle(&mut self, interrupt_number: u8);
}
```

## Filesystem Interface

### Voryael FS Core Interface
```rust
pub struct FileSystem {
    // File system specific data
}

impl FileSystem {
    pub fn create_file(&mut self, path: &str) -> Result<FileHandle, FileSystemError>;
    pub fn read_file(&self, handle: FileHandle) -> Result<Vec<u8>, FileSystemError>;
    pub fn write_file(&mut self, handle: FileHandle, data: &[u8]) -> Result<(), FileSystemError>;
    pub fn delete_file(&mut self, path: &str) -> Result<(), FileSystemError>;
}
```

### File Handle Interface
```rust
pub struct FileHandle {
    pub inode: u64,
    pub position: usize,
    pub flags: OpenFlags,
}

#[derive(Clone)]
pub enum OpenFlags {
    Read,
    Write,
    ReadWrite,
}
```

## Driver Interface

### Device Driver Contract  
```rust
pub trait Driver {
    fn initialize(&mut self) -> Result<(), DriverError>;
    fn handle_interrupt(&mut self, irq: u8);
    fn get_device_info(&self) -> DeviceInfo;
}

pub struct DeviceInfo {
    pub device_type: DeviceType,
    pub vendor_id: u16,
    pub product_id: u16,
}
```

## Graphics Interface

### Framebuffer Interface
```rust
pub struct Framebuffer {
    pub width: usize,
    pub height: usize,
    pub pitch: usize,
    pub buffer: *mut u8,
}

impl Framebuffer {
    pub fn clear(&mut self, color: Color);
    pub fn draw_pixel(&mut self, x: usize, y: usize, color: Color);
    pub fn get_pixel(&self, x: usize, y: usize) -> Color;
}
```

## User Interface Contract

### Window Manager Interface
```rust
pub struct WindowManager {
    pub windows: Vec<Window>,
}

impl WindowManager {
    pub fn create_window(&mut self, title: &str, width: usize, height: usize) -> WindowHandle;
    pub fn render(&self);
}
```

## Communication Protocols

### Kernel-Userland Protocol
All communication between kernel and user applications occurs through:
1. System calls (via syscall interface)
2. Shared memory regions for large data transfers  
3. Message queues for asynchronous operations

### Driver Communication
Drivers communicate with the kernel via:
1. Device-specific interfaces 
2. Interrupt mechanisms for real-time events
3. Memory mapping for direct hardware access

## Error Handling Interface

All components use a standardized error type system:
```rust
pub enum VoryaelError {
    IoError(IoError),
    FileSystemError(FileSystemError),
    MemoryError(MemoryError),
    DriverError(DriverError),
    NotImplemented,
}
```

## Graphics controls

The terminal commands below are session-local. No new application syscall,
device mapping or disk record is introduced. Pointer and window positions
are logical desktop pixels; only the presenter converts to physical pixels.

| Control | Effect |
|---|---|
| `gpu status` / `gpu on` / `gpu off` | Inspect the presenter, select a secondary `1af4:1050` controller, or restore firmware graphics. Bare `gpu` keeps the existing PCI diagnostic. |
| `gpu extend`, `gpu left`, `gpu right` | Extend across firmware and selected VirtIO head; place the VirtIO head left/right. `gpu on` returns to the single VirtIO head. |
| `gpu 1x`, `gpu 2x`, `gpu primary 1x`, `gpu primary 2x` | Integer scale of VirtIO or firmware output in the extended layout. The single firmware fallback uses its boot pixel size. |
| `gpu head N` | Select an enabled VirtIO head from the bitmask in `gpu status`. |
| `gpu clear` | Test fenced VirGL clear and readback when negotiated. Guest TSC ticks include synchronous submission and completion. |
| `tile on`, `tile off`, `tile gap N`, `tile float`, `tile status` | Arrange eligible windows on each output, set gaps (0–48), or exempt the focused window. Ctrl+Alt+T toggles tiling; Ctrl+Alt+F toggles floating. Alt+Tab retains focus cycling. |
| `gpu intel-info 00:02.0`, `gpu intel-blt 00:02.0` | Experimental, exact Intel `8086:9bc4` only. Inherited plane inspection and a separately boot-gated (`intel-blt-test`) offscreen diagnostic. |

## Version Compatibility
- Interfaces are versioned for backward compatibility
- Breaking changes require explicit major version increments  
- All interfaces must be documented and tested

This interface specification ensures that components of Voryael can be developed, tested, and maintained independently while maintaining system coherence.
