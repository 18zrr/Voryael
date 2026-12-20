# Voryael Interfaces

## Overview
This document specifies the interfaces between various components of Voryael. These interfaces define contracts, data structures, and protocols that ensure modularity and maintainability.

## Kernel Interface Contracts

The [desktop record contract](docs/desktop-style.md) defines ZP v9
(237 bytes, 196-byte v8 prefix plus 41 local dock bytes), VT2 (79 bytes)
and unchanged seven-tile VI1 icon exchange.
Earlier profile formats and VT1 themes remain readable. Notification
destinations are selected by native source, never parsed from message text.
The dock and Launchpad share stable app IDs. The foreground broker supplies
the ID with a committed modal frame and clears it on dismissal. There is no
new user ABI, external dock daemon or application-controlled window handle.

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
`installed safe browser-app zenapp-document ax211-fw`. Both may append one
`disk=ata`, `disk=nvme@BB:DD.F/1` or `disk=ahci@BB:DD.F/0` (ICH9 port 0).
An explicit unavailable route cannot fall back to ATA. Both require valid
enrollment or the verified first-run state below.
Successful login selects exactly the validated private partition (UUID-bound
ext4 on the Pulsar development ISO, v5 on earlier media). The general
developer boot rules below apply to the separately built Live kernel.

`net` and `net list` report the selected route, per-interface MAC, link,
lease count, addresses, gateway, DNS and counters. Interface numbers are
stable for one boot. `net up|down|dhcp ID`, `net priority ID N` and
`net static ID IP/PREFIX GW DNS` change runtime policy (owner only on an
installed system). `wifi` controls the station through trusted UI prompts;
credentials are never command arguments. Installer Ethernet starts
automatically. Both installer and OOBE support optional Wi-Fi and offline use.
See the [command guide](docs/terminal_manual.md).

Application streams keep eight TCP and eight DNS slots per process. Handles
include a kernel-only interface index. A deferred connect may change route
before SYN, with a 15 s deadline; DNS queries expire after 10 s. Connected
streams do not move between addresses. The ABI remains IPv4, independent
of the NIC's IPv6 link-local address. No raw DMA or radio access is granted.

`ble` reports
USB controller state and advertising-report count; `ble scan` requests one
bounded passive scan only when a single controller is ready.

With no `disk=` argument, the primary ATA master is the filesystem target.
`disk=ata` selects it explicitly. `disk=nvme@00:04.0/1`, for example,
selects PCI segment zero, hexadecimal bus `00`, device `04`, function `0`,
decimal namespace `1`. Unknown, duplicate or unavailable selections leave
storage unavailable. The selected namespace must have 512-byte logical
blocks without metadata. Voryael FS v5 starts at LBA 4096 on either target.
Blank media remain blank. `noxhci` disables xHCI for boot diagnostics.

Each ATA `WRITE SECTORS` command transfers one 512-byte sector. Only a
single enabled primary IDE function may qualify for wider transfers:
PIIX3 (`8086:7010`, bus 0, function 1, compatibility mode, I/O and
primary IDETIM decode enabled) with the CPUID hypervisor bit set.
It receives 128 dword writes per sector. Otherwise the driver issues
256 word writes. Select once at boot. An error never triggers a second
attempt at a different width. This leaves LBA28 bounds, installer
`READ MULTIPLE` checks and the order and count of journal barriers intact.

An explicit `disk=` plus `volume=fat32-ro|fat32-rw|ntfs-ro|ext4-ro`
selects a whole foreign volume instead of the normal layout. `part=N`
selects a one-based GPT entry. Filesystem paths and flushes are relative
to that bounded device; `rw` for FAT32 requires the private redo trailer.
See [Filesystems](docs/wiki/Filesystems.md) for admission and shell access.

`AccountVolume` is internal to the trusted kernel. Its IDs are opaque and
mount-local. `contents`, `read_range`, `space` and atomic `create_with_data`
avoid exposing backend structures to apps. Foreground jobs and Browser
retain ABI v1 with additive calls. `DurableDevice::barrier` requires stable completion of all
earlier writes. `FileSystem::unmount` consumes the owner and reports failure.

Only `ext4-qualification` builds without accounts accept `volume=ext4-qa`
with one explicit `disk=` and `ext4-uuid=` (32 hexadecimal digits) on a
32 MiB test export. Pulsar ext4 installs accept 393,216 through 104,857,600
512-byte sectors. Let `E = floor(sectors / 2048) - 192` in MiB. GPT 3
starts at sector 4096. GPT 4 has 16 MiB plus `floor(E / 2)` MiB if two
accounts exist in automatic mode; GPT 3 has 16 MiB plus the remaining
extra space. Manual mode sets GPT 4 to 16 through 16+E MiB for two users.
The slots are contiguous. GPT 5 is the ESP (69632 + 2048×E, 288768 sectors) and
GPT 6 is the system root (358400 + 2048×E, 32768 sectors). The backup
table and header use the actual last 33 sectors, including on fractional
MiB targets. The original 192 MiB geometry corresponds to `E = 0`.
At LBA 2048 `VROOTEXT` is followed by a 16-byte filesystem UUID, a 32-byte
SHA-256 of `/etc/accounts` and zero padding. The root-owned 512-byte file
has `VACCEXT4` magic and profile UUIDs at 208 and 224, then the system UUID
at 240. A missing second user has an empty second slot.

New media publishes `VINITEXT` with the same locator shape and a root-owned
`VOOBE001` record, zero credential slots and a `SET1` extension at 256.
Bytes 200–207 store Colemak, Spanish, profile count, UTC hour offset +12,
date region, 12-hour flag, accessibility bits and installer link status.
260 is hostname length (≤28), bytes 261–288 the hostname, 289 automatic
Ethernet, 290 accent, 291 wallpaper and 304–307 the LE second slot MiB.
Pending bytes 308–511 are zero or contain `VWT1` (308–311), a random 16-byte
salt, one 138-byte encrypted Wi-Fi record at 328–465, then zeros. Ready
records clear that range. The transfer key is Argon2id v19 (19 MiB, t=2,
p=1, 32 bytes) over a separately confirmed passphrase and that salt.
`/profile/wifi.profiles` uses the login password and the account domain
followed by the account salt, independently of the stored login verifier.
Both envelopes are a 24-byte random nonce, XChaCha20-Poly1305 ciphertext
and 16-byte tag. AAD is `Voryael/wifi/install/1` for transfer or
`Voryael/wifi/account/1` for storage. Each plaintext record is mode
(0=open, 2=PSK, 3=SAE), SSID length and secret length (one byte each),
then zero-padded 32- and 63-byte fields. Account storage permits 0–8
records. The most recently saved entry is last.
Legacy ready records without `SET1` retain automatic geometry.
LBA 4031 holds `VENROLL1`, root UUID, pending and ready hashes, zero padding
and SHA-256 over bytes 0–479 during enrollment. After a cut, only the matching
ready record can finish publication; recovery requires login. LBA 4032
temporarily holds `VCOPY001`, template and target/plan hashes for copy retry.
Neither overlaps the package banks, system receipt or boot ticket.

Both installed Limine entries carry the same `disk=` selector: `ata`
(primary master), `nvme@BB:SS.F/1` (namespace 1) or `ahci@BB:SS.F/0`
(ICH9 port 0). An explicit PCI device must remain at its assigned address.
There is no fallback to another disk or to v5. See
[qualification details](docs/filesystem-overhaul-progress.md) and
[offline trial restrictions](docs/updater.md).

### System call and interrupt entry

`syscalls::install` programs one gate per CPU. The trusted launcher selects
the [ABI personality and grants](docs/native-app-abi.md), not the user call
number. `SYSCALL` uses vector 256 internally. The full syscall path and user
IRQ return both consume a 176-byte `UserFrame`. The preceding 64-byte-aligned, 832-byte
state area uses standard XSAVE x87/SSE, optionally YMM, or FXSAVE fallback.
The broker-only fault address follows the saved frame in `ipc::Context`;
it is never part of the assembly stack. Kernel GS offsets: slot 0, RSP0 8,
saved RSP 16, CR3 24, user RSP 32, XCR0 mask 40, kernel FX 48, scalar v1
gate 560, fast-query count 568. `SWAPGS` occurs exactly once each way.
Only BSP v1 queries 0, 4 and 17 can return through the integer fast path.
That path builds only the five-word IRET frame and checks both return
addresses before bypassing the full register save.

IRQ owners acknowledge their own controller before switching. AP vector 242
does not advance the global PIT tick. Only the BSP services devices and
publishes shared PTE changes. A range shootdown requires a page-aligned
start, 1–512 pages and enabled interrupts; all APs acknowledge the ticket
before the old backing can be released. A remote user slice returns with
its own fault address before the BSP resolves it.

### Lock order and memory ownership

1. Pin before obtaining a ticket. For an IRQ-shared lock mask local IRQs
   **before** queuing; release before restoring IF. Guards cannot migrate.
   Never yield, park a waiter or switch stacks with a live guard.
2. The BSP submits a batch with IRQs enabled, then joins all scoped loans
   before filesystem, stream, account or pipeline callbacks. The Browser
   registry lock does not span user execution. Scheduler metadata excludes
   live stack bytes. Process, driver and statistics snapshots are copied
   before presentation.
3. Keep mount → selected block device → controller order. Device ownership
   precedes remapping; remapping may allocate table frames. Frame banks,
   heap, MMIO cursor and CF8/CFC transaction are leaf locks: no callback or
   recursive allocation. IRQ handlers signal completion, not storage work.
4. A counted `Frame` must outlive its aliases. Share only stopped, protected
   private mappings. Native `Extent`s are exclusive; a supervisor window
   pointer is neither a physical address nor DMA input. Bounds-check all
   fragments before copy, and commit lazy output pages before consuming a
   stream or window event. No pending profile read retains a user pointer.
5. Hold at most one frame bank lock. Release, share and exclusive tests
   follow the token, even on a different CPU. A bank may cache a failed
   order only after an unrestricted search. Final release clears that
   hint. When a 64 KiB extent would cross the global 1,024-page reserve,
   roll back the tree change before unlocking. Zero newly owned frames
   after leaving the bank and before exposure.

### DMA and block completion

`devices` reports built-in inventory, vectors, master transitions, NVMe
counts and translation state. One qualified segment-zero Intel remapper
supports up to 15 requester domains and 512 subordinate table pages.
The IOVA equals the page's physical address, with no blanket identity
mapping. Grant full pages only after checking alignment, range and overlap.
Stop controller access before revoking; invalidate before releasing. If
ownership is uncertain, retain DMA buffers or halt on remapper timeout.
IVRS and unsupported combinations explicitly report no OS DMA isolation.
There is no interrupt remapping, PASID, ATS or loadable driver protocol.

`BlockDevice::read_blocks(first, out)` checks the complete sector range
before transfer. A failed operation may have filled a prefix; callers must
discard it. NVMe read completion is keyed by CID, not submission order.
The two in-flight slots have separate 8 KiB page pairs. Writes and flushes
serialize. Timeout offlines that controller; a `disk=` selection never
redirects I/O to an alternative device.

### Crash journal

The optional VM sink is a private, file-backed `ivshmem-plain` revision 1
BAR2 with `VCRASH01` at byte 0. Supply a separate file per VM (`share=on`);
the host owns persistence. See `tools/test_core.py::crash_tests` for exact
QEMU arguments. No credentials, general registers, panic arguments or
user memory are collected. The default sink is bounded COM1.

Two little-endian 256-byte slots start at offsets 256 and 512. Words 0–5:
sequence, vector (256 = Rust panic), kernel RIP or source line, CS plus
low 16 error bits shifted by 16, masked RFLAGS and ticks. Bytes 48–67 hold
the ELF build ID. Words 9–20: up to twelve breadcrumbs; words 21–28: up to
eight verified kernel PCs. Unused bytes are zero. Bytes 248–251 hold
CRC-32/ISO-HDLC of bytes 0–247. Publish `DONE` at 252 last. Use the highest
valid sequence, ignoring torn records. CRC detects damage, not forgery.
The panic path never mounts a disk, allocates memory or waits for host fsync.
Trace words encode tick (bits 29–63), value (13–28), CPU (8–12), event
(0–7). `kstats` reports these plus per-CPU counters and process leases.
Event IDs 1–10 are boot, online, route, switch, fault, shootdown, barrier,
stall, allocation failure and slow lock. The 128-entry ring overwrites old
records. The last twelve available words go to serial and the optional
journal. Stack walking stops at the current stack page, a non-increasing
frame pointer or an address outside kernel text.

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
| `tile next`, `tile prev`, `tile margin N` | Select a workspace or change outer spacing (0–48 logical pixels). |
| `gpu intel-info 00:02.0`, `gpu intel-blt 00:02.0` | Experimental, exact Intel `8086:9bc4` only. Inherited plane inspection and a separately boot-gated (`intel-blt-test`) offscreen diagnostic. |

## Version Compatibility
- Interfaces are versioned for backward compatibility
- Breaking changes require explicit major version increments  
- All interfaces must be documented and tested

This interface specification ensures that components of Voryael can be developed, tested, and maintained independently while maintaining system coherence.

## Desktop preferences and measurements

Default-style saves retain the existing 17-byte ZP v5 encoding. ZP v6
appends a 15-byte validated style record. ZP v7 appends another 42 bytes.
See [field order and VT1/VI1 exchange](docs/desktop-style.md).
VirtIO input accepts normalized type-B multitouch slots (maximum 16)
with 0–32767 axes. `gpu blit`, `gpu verify`, `gpu 2d` select, sample and
leave the optional VirGL presenter; the window ABI is unchanged.
The shell command `frames` reports nearest-rank p50/p95/p99 duration for up
to 128 scene renders in 10 ms PIT ticks, followed by existing frame counters.
Cursor-only updates are excluded from the duration samples.
