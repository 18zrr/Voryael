# Interrupts

## IDT

`kernel/src/interrupt.rs` installs a private IDT on each CPU. The TSS
selects a private privilege stack and an independent IST1 stack for a
double fault. The active gates include:

- vectors 0–31: CPU exceptions
- vectors 32–47: legacy IRQ vectors (IOAPIC routes or remapped 8259A PIC)
- vectors 80–83: NVMe, xHCI, Intel Gen3 and Ethernet device messages.
  NVMe and xHCI signal armed waiters and can forward a wake to an AP.
  Ethernet sets a pending flag; the network stack runs outside the ISR.
- vectors 240–243: wake, TLB flush, local quantum and reschedule;
  244: generation-checked CPU sampling for `cpustat`;
  255: spurious (no EOI). Concurrent invalidation senders use distinct
   ranges and pending bits, so a coalesced interrupt can acknowledge each.

The BSP keeps the boot table. After validating a prospective AP against
the MADT and Limine lists, the BSP reserves one page above the allocator
reserve, copies all 256 gates and retains the page until reset. Only then
does it publish the AP entry point. The AP loads its IDTR through the
supervisor-only NX direct map after installing its own GDT. If allocation
fails, startup stops adding processors and uses the already admitted set.

## Routing and time

The PIC starts at 0x20 (master) and 0x28 (slave). When supported, MADT
overrides route PIT, keyboard and PS/2 mouse through the IOAPIC to the
BSP. The PIC remains a fallback (`noioapic` on development boots). The
active controller receives EOI. PIT channel 0 uses mode 2, divisor 11932,
for ABI v1's approximately 100 Hz tick. During S0 suspend the PIT runs
at 20 Hz and advances five ABI ticks per interrupt. The first interrupt
after a halt closes the processor's idle interval. The APIC quantum does not advance
that counter. Monotonic time prefers an invariant TSC with a CPUID.15H
frequency in the range 1 MHz–20 GHz, then 64-bit HPET, then the PIT.
The invariant bit alone is insufficient. RTC supplies the wall-clock
anchor. See [clock selection tests](../overhaul-progress.md#clock-selection)
for the stock QEMU results and the separate synthetic CPU model.

## Exception reporting

Unexpected kernel traps produce a bounded serial record with build ID,
vector, masked error and flags, CS and kernel code addresses when available.
Raw registers, addresses of user data and panic arguments are excluded.
See [diagnosing a panic](Troubleshooting.md#kernel-panic-or-stalled-desktop)
and the [record layout](../../INTERFACES.md#crash-journal) for the optional
operator-provisioned QEMU journal.

## Page faults

CPL3 faults capture CR2 on the executing CPU. A sole BSP lane can
resolve bounded memory faults locally. Concurrent slices join before
the broker changes PTEs, reclaims caches or performs disk I/O.
Invalid access terminates the offending process. The PVH test page is
separate from [native memory management](Memory-Management.md).

## Keyboard, mouse and timer interaction

The 100 Hz tick drives the heartbeat task and the shell's periodic checks. The
keyboard IRQ stores translated characters in a buffer and raw scancodes in a
separate 16-entry ring used by the F12 orientation toggle.

The mouse IRQ assembles three-byte PS/2 packets and pushes movement and button
events into a 128-entry queue. The xHCI driver keeps up to 16 disjoint
input buffers armed per keyboard or mouse and matches each completion by TRB.
The shell loop drains reports and feeds the
window manager, so neither the interrupt handler nor USB polling draws.

See [Scheduling](Scheduling.md) and [Graphics](Graphics.md).
