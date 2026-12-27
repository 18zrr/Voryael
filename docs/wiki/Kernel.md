# Kernel

The kernel lives in `kernel/src/` as a `no_std` static library linked with the
assembly entry points.

## Source map

| Module | Purpose |
|---|---|
| `lib.rs`, `bytes.rs` | Entry point, subsystem initialisation, panic handler and freestanding memory operations |
| `diagnostics.rs`, `diagnostics/trace.rs`, `crash/` | Serial/VGA/framebuffer, counters, numeric traces, watchdog, optional VM crash journal |
| `allocator.rs`, `allocator/` | Bootstrap pool, CPU-local arenas, guarded mappings and reclamation |
| `memory.rs`, `paging/`, `page_table/` | Physical layout, buddy zones, counted frames, protected kernel root |
| `cpu.rs`, `smp/` | Per-CPU entry state, worker mappings, scoped AP execution and typed deferred requests |
| `interrupt.rs`, `interrupt/ioapic.rs` | [Per-CPU IDT admission](Interrupts.md#idt), PIC, IOAPIC, exception and IRQ routing |
| `timer.rs` | PIT tick, monotonic and wall clocks |
| `keyboard.rs` | PS/2 scancodes, input buffer, raw scancode channel |
| `mouse.rs` | Shared PS/2/USB mouse state, packet decoding, 128-event queue |
| `rtc.rs` | CMOS real-time clock |
| `start_menu.rs` | Start menu state, search filter and selection |
| `wm.rs`, `native/scene.rs` | Compositor, window manager, taskbar, input and installed layout process broker |
| `scheduler.rs`, `task.rs`, `wait.rs` | [Affinity placement and weighted selection](Scheduling.md#model), preemptible desktop, shell, heartbeat, FIFO waiters |
| `process.rs`, `process_table.rs`, `native/` | Process leases, family scheduling, thread groups, faults, TLS, IPC, grants and ABI brokers |
| `native/service_loan.rs`, `native/ipc.rs`, `native/background.rs` | Exclusive service transfer, competing child dispatch, installed pipeline scheduling and cancellation |
| `native/select.rs`, `native/epoll.rs`, `native/timerfd.rs`, `native/pipes.rs` | ELF readiness, descriptor timers, blocking I/O and revocation |
| `native/temporary.rs`, `native/shared_file.rs`, `wait.rs` | ELF temporary inodes, shared page pins, alias-aware wake and virtual address revocation |
| `io.rs` | Port I/O helpers |
| `pci.rs`, `pci/` | Serialized PCI config, built-in driver inventory, DMA, VT-d and AMD-Vi |
| `block.rs`, `ata.rs`, `ahci.rs`, `nvme.rs` | Selected disk, sector transfers, barriers and shutdown |
| `acpi.rs`, `acpi/` | Topology, timers, remapping discovery, firmware inventory and power |
| `e1000.rs`, `net/virtio.rs` | Per-controller Ethernet MAC/link and RX/TX queues |
| `net.rs`, `net/` | Per-interface smoltcp, routing, DHCP, DNS, process streams and diagnostics |
| `wifi.rs`, `wifi/iwl/` | Wireless inventory, Intel Gen3 firmware, station management and recovery |
| `usb.rs`, `xhci/` | UHCI and xHCI input, xHCI hubs and storage |
| `nvidia.rs` | GPU detection and MMIO probing |
| `fs.rs`, `fs/live.rs`, `setup/` | VFS, ext4/JBD2 system and profile mounts, external media, installation and login |
| `framebuffer.rs` / `font.rs` / `vga.rs` | Graphics and consoles |
| `limine.rs` | Native Limine request responses |

## Console

`diagnostics::puts` writes to COM1 serial and to the active console.
The BSP selects VGA text only if no linear framebuffer was found. With
a framebuffer, recovery draws its own text; the desktop console uses
antialiased 10×20 glyphs blended into the compositor.
After boot, `boot_complete()` switches the screen to the compositor in `wm.rs`;
the shell text is drawn inside the Terminal window rather than directly to the
framebuffer.

## Exceptions and interrupts

The [IDT](Interrupts.md) covers exceptions, legacy IRQs, device messages
and SMP. Invalid user accesses terminate the offending process. Fatal
kernel exceptions use bounded, redacted serial reporting and a separate
double-fault stack. Use `kstats` and `devices` in the system console.
`kstats` omits CPUs whose counters are all zero. Check the `[smp] online=`
boot line for the number of online CPUs. See [reading a panic record](Troubleshooting.md#kernel-panic-or-stalled-desktop).

## Syscalls

`syscalls.rs` installs one entry per CPU. The launcher selects the
[ABI and grants](../native-app-abi.md). Native v1, paired services,
foreground programs and the isolated ELF compatibility runner have
different capabilities. Browser and the installed applications use the
native ABI. Eligible v1 queries 0, 4, 17 and 24 and the ELF personality's
`gettid` use a per-CPU scalar return. The 4,096-trap budget spans both
assembly and Rust paths.

The [ELF compatibility runner](../native-app-abi.md#separate-elf-compatibility-experiment)
can wait on 1–128 futex words. A wake returns one original vector index,
even through an alias or after requeue. A launch also has one bounded
queue for realtime signals and payloads (`max-signals`, default 128).
The kernel supplies sender credentials. A failed `rt_sigtimedwait`
copy leaves the event queued. These calls cannot address other launches.
`SA_SIGINFO` handlers receive a snapshot of the interrupted registers
and signal mask. The kernel restores its private saved state on return.
The native `wait_u32` checks the word first, then rejects elapsed tick
deadlines before publishing the waiter.

The [native memory interface](../native-app-abi.md) uses hardware dirty
bits to distinguish sequential writes from sparse stores. With at least
32 MiB free, a dense stream can populate up to 256 KiB per fault. An
active swap pager limits this to 64 KiB so subsequent intervals do not
become eligible for eviction before use. Paging remains opt-in.

## Power and input

The [system console](../terminal_manual.md) exposes `cpustat`, `cpufreq`
and `suspend`. Software S0 keeps RAM and the storage controllers powered.
It flushes writable mounts, retires Ethernet, GPU and touch queues, blanks
the screen and parks ordinary tasks. A fresh Escape press or a supported
fixed power button wakes the system. Held buttons, modifiers and key
repeats stay suppressed until release. An installed session requires its
original owner to authenticate before restoring the desktop and devices.
See the [QEMU evidence](../overhaul-progress.md#sleep-authentication-and-usb).

## Known kernel gaps

- Maximum 32 online CPUs. Concurrent threads can share a root. Loan
  submission and joined broker operations still depend on the BSP.
  CPU hotplug is unavailable.
- [Optional paging](Memory-Management.md#paging-and-file-views) is limited
  to eligible private anonymous pages.
- DMA translation is qualified on selected QEMU Q35 Intel and AMD configurations.
- AML evaluation is bounded. Synthetic ACPI sensor tests do not establish
  physical EC support. Firmware S3/S4 resume is unavailable.
- Application networking is IPv4. See [tested NICs and radio limits](../wifi.md).
- UHCI and xHCI support boot HID. EHCI remains unsupported.
- The compositor is software-only. Live resolution changes require a
  supported VM adapter; see [Display Settings](Display-Settings.md).

See [Scheduling](Scheduling.md), [Interrupts](Interrupts.md), and
[Memory Management](Memory-Management.md).
