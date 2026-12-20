# Kernel

The kernel lives in `kernel/src/` as a `no_std` static library linked with the
assembly entry points.

## Source map

| Module | Purpose |
|---|---|
| `lib.rs` | Entry point, subsystem initialisation, panic handler, libc shims |
| `diagnostics.rs`, `diagnostics/trace.rs`, `crash/` | Serial/VGA/framebuffer, counters, numeric traces, watchdog, optional VM crash journal |
| `allocator.rs`, `allocator/slab.rs` | Reclaiming kernel heap for `alloc` |
| `memory.rs`, `paging/`, `page_table/` | Physical layout, buddy zones, counted frames, protected kernel root |
| `cpu.rs`, `smp/` | Per-CPU entry state, worker mappings, scoped AP execution |
| `interrupt.rs`, `interrupt/ioapic.rs` | IDTs, PIC, IOAPIC, exception and IRQ routing |
| `timer.rs` | PIT tick, monotonic and wall clocks |
| `keyboard.rs` | PS/2 scancodes, input buffer, raw scancode channel |
| `mouse.rs` | Shared PS/2/USB mouse state, packet decoding, 128-event queue |
| `rtc.rs` | CMOS real-time clock |
| `start_menu.rs` | Start menu state, search filter and selection |
| `wm.rs` | Compositor, window manager, taskbar and desktop input |
| `scheduler.rs`, `task.rs`, `wait.rs` | Weighted selection, preemptible desktop, shell, heartbeat, FIFO waiters |
| `process.rs`, `native/` | Process leases, thread groups, faults, TLS, IPC, grants and ABI brokers |
| `io.rs` | Port I/O helpers |
| `pci.rs`, `pci/` | Serialized PCI config, built-in driver inventory, DMA and VT-d |
| `block.rs`, `ata.rs`, `ahci.rs`, `nvme.rs` | Selected disk, sector transfers, barriers and shutdown |
| `acpi.rs`, `acpi/` | Topology, timers, remapping discovery, firmware inventory and power |
| `e1000.rs`, `net/virtio.rs` | Per-controller Ethernet MAC/link and RX/TX queues |
| `net.rs`, `net/` | Per-interface smoltcp, routing, DHCP, DNS, process streams and diagnostics |
| `wifi.rs`, `wifi/iwl/` | Wireless inventory, Intel Gen3 firmware, station management and recovery |
| `usb.rs`, `xhci/` | UHCI and xHCI input, xHCI hubs and storage |
| `nvidia.rs` | GPU detection and MMIO probing |
| `fs.rs`, `setup/` | VFS, ext4/JBD2 system and profile mounts, v5, external media, installation and login |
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
native ABI. Only eligible BSP v1 queries 0, 4 and 17 use the scalar return.

## Known kernel gaps

- Maximum 32 online CPUs, four simultaneous scoped actors and one
  executing thread per shared address space. No CPU hotplug or swap.
- DMA translation is qualified on a limited virtual Intel platform.
- Application networking is IPv4. See [tested NICs and radio limits](../wifi.md).
- UHCI and xHCI support boot HID. EHCI remains unsupported.
- The compositor is software-only. Live resolution changes require a
  supported VM adapter; see [Display Settings](Display-Settings.md).

See [Scheduling](Scheduling.md), [Interrupts](Interrupts.md), and
[Memory Management](Memory-Management.md).
