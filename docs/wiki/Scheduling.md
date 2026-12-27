# Scheduling

## Model

`kernel/src/scheduler.rs` implements bounded EEVDF-inspired queues. A
runnable entity is eligible at or below the weighted mean virtual service.
The earliest virtual deadline wins; ties rotate. Wakeups retain debt with
bounded credit. A slot resets when its owner changes. Normal weight is
1024; native thread weights range from 64 to 4096.

In the compatibility runner, each five nice steps approximately halve
the CPU share. A new thread inherits its creator's nice value. Changing
weights preserves accrued service. A group change checks every live
target before updating any thread.

An unbrokered native launch can retain its remote queues for four PIT
ticks. Each CPU elects a successor locally. A reschedule request,
broker call, termination or exhausted allowance can shorten this
interval. Boot programs and their descendants share one 9,000-tick
deadline, configurable down to one tick with `max-run-ticks`. This
limit includes sleeping and blocked time. See the [launch contract](../../INTERFACES.md#system-call-and-interrupt-entry).

The same four-tick ceiling applies to eligible compute families after
an uncontested compute turn, and to ELF programs with multiple live
threads. A pending service request, an armed timer deadline or a late
CPU can force shorter turns. A CPU entering after a stop has been
published cannot miss it. The owner joins every participant before
changing mappings or retiring threads. The [election tests](../overhaul-progress.md#elf-waits-and-cpu-elections-on-k4f-and-k4g)
include remote endpoints, a surviving second thread and slot reuse.

Each executing CPU charges elapsed TSC residency on its own clock,
excluding native broker pauses and bounding a single charge to four
requests. Idle retries do not charge a blocked thread. The two worker
lanes on each application processor (AP) use equal local timer requests.
These units are local measurements. Native families elect one address
space per occupied CPU, then apply the local thread queue. A thread
alone on one CPU cannot exhaust its process's share on another CPU.
See the [family and process-weight tests](../overhaul-progress.md#process-trees-and-grants).
The [repeated family workload](../overhaul-progress.md#repeated-process-families)
combines shared waits, TLS, per-thread migration, COW, page protection,
message delivery and process reaping under a fixed quota.
The [trap timing study](../overhaul-progress.md#trap-accounting-cost)
compares full system calls with shorter register-only calls. Taking a
second timestamp on return keeps time spent in the handler out of the
resumed thread's service interval.

Native programs can use `vor_thread_usage(0, &usage)` for the current
thread or pass another TID from the same process. [Call 133](../native-app-abi.md)
distinguishes eight live states and a finished joinable result. Sampling
does not interrupt the peer. The counters of a finished thread remain
available until a successful join or detach.

Placement first honors the allowed CPU mask and queue depth. Each CPU
publishes its own CPUID topology. At equal loads the scheduler can use
sibling, package and hybrid class information and the caller's balanced,
performance or efficiency hint. Call 105 changes placement preference;
the system's hardware energy preference is managed separately. See
[topology and idle measurements](../overhaul-progress.md#firmware-scheduling-and-power)
and the [post-ext4 comparison](../overhaul-progress.md#paired-post-ext4-measurements).

The native boot and ELF runners first place threads with only one available
CPU. After placing flexible threads, a crowded queue and an eligible idle
CPU trigger a breadth-first search. An edge from CPU A to B means that a
thread planned for A may run on B. Each successful path fills one idle
CPU and leaves every intermediate CPU occupied. The final choice among
idle CPUs uses the thread's locality and power policy. The search uses
fixed storage for 32 CPUs, excludes active deferred I/O workers, and ends
when no augmenting path remains. Family-wide planning recomputes demand
and contention before weighted elections and register transfer.

The service planner can also move an earlier choice while all roots
are still in the broker. For instance, with one service allowed on CPUs
0/1 and two on 0/2, placing the first on 1 lets all three run together.
A service that has already won keeps its turn. Paired children compete
by their last dispatch, with the oldest going first.

Installed background groups compete by weighted service. For a single
active group, the desktop broker finishes assigning its stages to the
initially free APs before collecting results. The [timer regression](../overhaul-progress.md#installed-pipelines-and-timer-interrupts)
exercises a tick between the fifth and sixth transfers in an eight-stage
pipeline. The desktop keeps CPU 0 when remote affinity permits.
Runnable foreground jobs stay eligible across desktop service. Only a
blocked job yields its place to idle work. The [installed comparison](../overhaul-progress.md#installed-launch-latency-on-k4e)
measured a four-stage command at 2.353 ms median and 2.808 ms p95 on
four KVM vCPUs.

The earlier [32-thread filter test](../overhaul-progress.md#same-process-scaling)
keeps the work constant and times creation through the last join.
At four vCPUs, that checkpoint completed it in 32–45% of the
reference time across two host placements. Letting each thread begin
immediately gave little further improvement past four vCPUs. With
[all 31 children ready before release](../overhaul-progress.md#releasing-all-workers-together),
the eight-vCPU median fell to 15.5% of the reference on eight host
cores, including startup and join costs. Larger guests on those same
cores took longer. A separate [eight-pass test](../overhaul-progress.md#cpu-time-for-fixed-work)
measured median occupancy of 7.48 vCPUs at eight, with an increase of
12.9% in aggregate vCPU time. The independent [foreground
test](../visual-overhaul-progress.md#repeated-foreground-launches)
checked 4,096 launches and resource recovery in a single desktop session.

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
  The boot processor (BSP) advances the installed foreground job for
  up to 64 broker rounds or a timer boundary per pass. After painting, a
  runnable job competes with the heartbeat again. Input waits and waits
  for a background group allow idle. **Ctrl+Alt+Esc** cancels the job.
  **Super+L** retires the job before locking the session.
- **Heartbeat task**: polls the NIC and writes a tick marker roughly once per
  second to COM1 serial only (not to the on-screen console).
- **Idle task**: halts until an interrupt, then yields. The BSP retains
  the approximately 100 Hz input and ABI tick. Idle AP timers are stopped.

## Preemption and migration

`task.rs` keeps live stacks outside the task table. `switch_context` saves
the stack pointer and callee-saved registers. The PIT can preempt after EOI
unless the CPU is pinned. Ticket waiters and lock holders are pinned;
yielding with a pin or interrupts disabled is invalid. The timer never
suspends a broker while its foreign address space is active.

Up to 32 CPUs can participate in a scoped wave. For independent
foreground and paired service roots, `smp/work.rs`
reserves single-CPU placements before flexible work. It chooses the BSP
when eligible and available, then the least serviced eligible AP. A
returning actor prefers its previous AP within the least serviced group of
eight completions. A conflicting affinity waits for another wave. The BSP
joins all loans before servicing pipes, grants and faults.
Native and compatibility threads can move between CPUs at traps by
transferring their registers, FS base, SIMD state and CR3. AP one-shot
timers bound CPU-only loops. Several threads can run simultaneously in
one address space. Hard affinity is placed first; flexible placements
account for load, SMT siblings, CPUID hybrid class and previous CPU.
The BSP joins remote users before broker operations on mutable mappings.
APs with two 128 KiB guarded stacks can execute owned filesystem work
while excluded from new user loans. Other APs can accept background
stages. The installed console selects groups by weighted service, then
uses spare APs for additional stages. `jobs` reports peak outstanding
loans, CPU mask and cumulative service. The BSP processes returned pipe
operations in stage order. See [job control](../terminal_manual.md#background-jobs).

Paired IPC children use the same owned mailboxes as background stages.
Both original endpoints must stop for grant changes. Their children own
private address spaces and have no endpoint. A running child can therefore
overlap the next parent dispatch. The longest-waiting eligible child across
both parents goes first, with PID as a tie-breaker. Each placement updates
only the chosen child's turn. The scan is bounded by the configured
process limit and at most 32 placements per broker pass.

A cancellation sends a reschedule IPI. The AP timer still bounds execution
if the interrupt arrived before user entry. The broker collects the stopped
context, charges its CPU time and drops an outstanding request without
executing it. Interpreter and native thread groups still join for shared
memory edits. See the [verification record](../overhaul-progress.md#current-development-checkpoint).

Affinity bit *n* denotes logical CPU *n*, even if firmware skips hardware
APIC IDs. In the [two-socket SMT test](../overhaul-progress.md#current-media-and-installed-kernel),
IDs 0–5 and 8–13 mapped to logical CPUs 0–11 on both xAPIC and x2APIC.
The boot CPU is logical CPU 0.

For an earlier measured example, see [service placement](../overhaul-progress.md#message-placement).
With short, frequent messages a fixed peer cost less than moving it among
three APs on both accelerators. Keeping both services on CPU 0 was fastest
on KVM; on TCG the fixed AP was faster. The current dispatcher spends
up to 64 pause iterations checking for immediate follow-up work after
publishing completion. `kstats` reports total remote loans and how often
the submitter skipped a wake IPI. See the [paired measurements and
allocation stress](../overhaul-progress.md#short-cpu-handoffs-and-sustained-allocation).

Use `tasks` for BSP task residency and `kstats` for AP work, interrupts,
process ownership, peak batch size and heartbeat stalls. The [native
ABI](../native-app-abi.md) documents join, wake, weight and affinity calls.

See [Kernel](Kernel.md) and [Interrupts](Interrupts.md).
