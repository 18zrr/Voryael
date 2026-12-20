# Scheduling

## Model

`kernel/src/scheduler.rs` implements bounded EEVDF-inspired queues. A
runnable entity is eligible at or below the weighted mean virtual service.
The earliest virtual deadline wins; ties rotate. Wakeups retain debt with
bounded credit. A slot resets when its owner changes. Normal weight is
1024; native thread weights range from 64 to 4096.

The boot processor (BSP) charges elapsed TSC residency on its own clock,
excluding native broker pauses and bounding a single charge to four
requests. Idle retries do not charge a blocked thread. The two worker
lanes on each application processor (AP) use equal local timer requests.
These units are not synchronized CPU times across machines.

A [guest scheduling check](../overhaul-progress.md#current-scheduler-and-interrupt-measurements)
counted which of two continuously runnable threads ran in each of 180
PIT epochs. The 2048-weight thread saw 119–120 epochs and the 1024-weight
thread 60–61. This exercises timer preemption without explicit yields.
The [voluntary yield benchmark](../overhaul-progress.md#current-kvm-results)
measures a different cost: a rescheduling request can select its caller.
The [handoff probe](../overhaul-progress.md#first-touch-and-handoff-costs)
counts changes of owner separately and measures the same call without a peer.
The [thread lifecycle probe](../overhaul-progress.md#thread-creation-and-stack-size)
separates first use and repeated launches for four stack sizes. An
[installed process launch](../overhaul-progress.md#installed-process-setup)
also checks the selected package and builds a new address space.

## Tasks

- **Shell task**: interactive line editor over the PS/2 keyboard with commands
  `help`, `sysinfo`, `pci`, `mem`, `net`, `gpu`, `acpi`, `history`, `version`,
  `about`, `echo`, `uptime`, `clear`, and `flip`, all backed by real subsystem
  data. Backspace edits the line, Up/Down recall history, Enter runs it, and
  F12 cycles framebuffer orientation. The same loop polls USB HID reports,
  drains the shared mouse queue into the window manager, handles Start menu
  input (**F1**, typing, arrows, Enter, Esc) and pumps compositor redraws.
- **Heartbeat task**: polls the NIC and writes a tick marker roughly once per
  second to COM1 serial only (not to the on-screen console).
- **Idle task**: halts until an interrupt, then yields. The BSP retains
  the approximately 100 Hz input and ABI tick. Idle AP timers are masked.

## Preemption and migration

`task.rs` keeps live stacks outside the task table. `switch_context` saves
the stack pointer and callee-saved registers. The PIT can preempt after EOI
unless the CPU is pinned. Ticket waiters and lock holders are pinned;
yielding with a pin or interrupts disabled is invalid. The timer never
suspends a broker while its foreign address space is active.

Up to four independent service roots can run in a wave. `smp/work.rs`
chooses the BSP when eligible and available, then the eligible AP with
the fewest completed slices. A conflicting affinity waits for another
wave. The BSP joins all loans before servicing pipes, grants and faults.
Native and compatibility threads can move between CPUs at traps by
transferring their registers, FS base, SIMD state and CR3. AP one-shot
timers bound CPU-only loops. A shared root executes one thread at a time.

Affinity bit *n* denotes logical CPU *n*, even if firmware skips hardware
APIC IDs. In the [two-socket SMT test](../overhaul-progress.md#current-media-and-installed-kernel),
IDs 0–5 and 8–13 mapped to logical CPUs 0–11 on both xAPIC and x2APIC.
The boot CPU is logical CPU 0.

For a measured example, see [service placement](../overhaul-progress.md#message-placement).
With short, frequent messages a fixed peer cost less than moving it among
three APs on both accelerators. Keeping both services on CPU 0 was fastest
on KVM; on TCG the fixed AP was faster. The default balances completed
slices and does not predict message size or service time.

Use `tasks` for BSP task residency and `kstats` for AP work, interrupts,
process ownership, peak batch size and heartbeat stalls. The [native
ABI](../native-app-abi.md) documents join, wake, weight and affinity calls.

See [Kernel](Kernel.md) and [Interrupts](Interrupts.md).
