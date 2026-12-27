# Architecture

Voryael uses a monolithic x86_64 kernel with modular supporting crates.

## Layers

| Layer | Location | Responsibility |
|---|---|---|
| Boot | `boot/`, `kernel/src/arch/x86_64/` | Limine handoff, long-mode trampoline, descriptors |
| Kernel | `kernel/src/` | Paging, interrupts, scheduler, compositor/window manager, consoles, hardware probing, syscall setup |
| Filesystems | `filesystem/storage/` | FAT32, NTFS, [native ext4/JBD2](../filesystem-overhaul-progress.md), VFS and account traits |
| Drivers | `drivers/` | Framework, example devices and `network/wlan` station and firmware library |
| Networking | `kernel/src/net*`, `e1000.rs`, `wifi/` | Native Ethernet and Intel Gen3, per-NIC smoltcp state and process-owned streams; [verification](../wifi.md) |
| GUI | `gui/voryael-ui/` | Software `Surface`/theme model; the live desktop is kernel-side |
| Setup | `installer/slint/`, `kernel/src/setup/` | Compiled Chromium OOBE bindings, framebuffer UI, privileged deployment and separate installed enrollment |
| Userland | `userland/` | Native apps, Browser port, ABI headers, libraries and host harnesses |
| Tooling | `tools/` | Image and filesystem generators |

## Workspace

All crates are members of the root `Cargo.toml` workspace. The release profile
uses size optimisation and `panic = "abort"`.

The kernel uses `voryael-storage` for storage. Small objects use slabs over
coalescing arenas. Large allocations use guarded virtual mappings.
Physical frames and device mappings have separate owners.

## Boot and kernel split

The assembly entry point owns `_start` in the legacy/PVH path and
`limine_start` in the native Limine path. Rust `kernel_main` establishes
memory and CPU-local state before drivers. The BSP coordinates the desktop,
accounts and mount registry. Filesystem work can hold an independently
locked mount lease on any idle AP with both storage stacks. Threads in the same or independent user
address spaces can run simultaneously; a stopped thread can migrate
with its FS and SIMD state.
See [ownership rules](../../ARCHITECTURE.md#kernel-components) and the
[locking contract](../../INTERFACES.md#lock-order-and-memory-ownership).

## Design properties

- **Independent**: no Linux kernel or existing OS is used; Limine is the only
  external bootloader component.
- **`no_std` libraries**: filesystem, GUI, and application libraries use
  `extern crate alloc` with explicit imports.
- **Modular**: components communicate through small traits (`BlockDevice`,
  `FileSystem`, `Driver`) or plain Rust APIs.
- **Image layouts**: developer disks carry a prepared ext4 profile and
  separate external filesystem fixtures. The installer leaves the ext4
  slots blank until authorization. Live starts with a temporary profile.

See [Boot Process](Boot-Process.md) and [Kernel](Kernel.md) for details.
