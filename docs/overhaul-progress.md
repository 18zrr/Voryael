# Project Rebirth progress

## Pulsar kernel checkpoints

**Voryael v0.7.0 — Pulsar**, local `overhaul/rebirth`, starting at
`984034e` plus the uncommitted ext4, Afterglow, setup and networking tree.
All paths in this section are relative to `target/kernel-overhaul/` unless
qualified. These are development results, not release or physical-machine
claims.

**Current checkpoint: `p11-pool`.** See the [development report](#kernel-development-report),
[phase checklist](../ROADMAP.md#pulsar-kernel),
[verification matrix](#kernel-verification-matrix),
[before/after measurements](#kernel-measurements), [remaining work](#kernel-continuation)
and [boot-tested images](filesystem-overhaul-progress.md#pulsar-kernel-media).
Each numbered section describes the build at that point. In particular,
phase 11 replaces the physical reservation and queue charging described
in phases 5–6 and extends the migration boundary from phase 4.

### Kernel development report

[DONE] The local installer and Live images booted on SeaBIOS and OVMF.
Five installations reached the desktop from disk, including ATA, ICH9
AHCI and NVMe. Each installed kernel matched the installer payload. The
locked workspace build passed, with 185 tests passing and zero failures.
The one ignored FAT recovery test passed separately. The [media record](filesystem-overhaul-progress.md#pulsar-kernel-media)
identifies the exact images and both verified copies.

| Area | Result at `p11-pool` |
|---|---|
| Execution | [DONE] Brought 32 of 32 requested CPUs online, up from eight. Verified private entry state and guarded worker stacks, affinity, stopped-context migration and [weighted preemption](#current-scheduler-and-interrupt-measurements). Independent foreground stages ran in parallel. |
| Memory and isolation | [DONE] Split a contended allocator into 32 banks. The [timeout reproducer](#frame-allocator-contention) completed with the original deadline. Demand faults, service COW and pressure failures released their frames. Page-table walks verified protection of kernel text and direct aliases. |
| I/O and compatibility | [DONE] Restored early device interrupts and correct PIT delivery, protected DMA on the qualified Intel VM, batched reads and preserved ext4/JBD2 barriers. The [ABI profiles](#compatibility-and-ownership), installed applications, Ethernet, Browser, account separation and signed rollback passed the [integration tests](#current-media-and-installed-kernel). |
| Performance | [PARTIAL] Four-vCPU KVM medians: scalar calls −32.0%, paired messages −58.8%, full mapping cycle −21.6%, installed ext4 replacement −24.8%. First touch rose 75.4% and voluntary yields 42.5%. Thread creation varied with [stack size and accelerator](#thread-creation-and-stack-size). The installed static footprint grew 6,208,694 bytes. |
| Qualification | [PARTIAL] A shared address space runs one thread at a time. Brokers and device progress stay on the BSP. AMD translation and physical testing remain open. [BUG] Some KVM/OVMF storage boots stall or fail before kernel entry. See the [firmware investigation](filesystem-overhaul-progress.md#nvme-firmware-investigation) and [continuation checklist](#kernel-continuation). |

[DONE] `p11-pool/report.py` reconciled 17 sections of saved evidence
against the raw logs, disk and executable contents, CPU snapshots, timing
samples and framebuffer captures. `p11-pool/final-evidence.log` SHA-256:
`dbd208cf3a7a94f039634fca099f95c2579e9a3c7183d55a1e903816f5de2826`.
The firmware section checks the original `p11-io` failure; the allocator
control uses `p11-console`. Neither is a result for the new installer.

### 1. Audit and baseline

- [DONE] `baseline/inputs.tar` preserves working inputs before editing,
  `baseline/tree.sha256` manifest SHA256
  `7b15ffee00a7a417aee7a9cb4b360211cafc937a696a20b4b57fc11ef35fd4a9`.
  QA14 `dba24231e7cc2ba966dded10c9b1116c3042a51c84365ce16b38fc788f084d36`
  verified against both archives and its 437 project inputs and 261 crates.
  Rust 1.100.1 locked workspace build and tests passed (172, one opt-in FAT
  test also passed separately), `native-run` release link, core and native
  ELF gates passed. See `baseline/{build,test,fat,link,core,elf}.log`.
- [BUG] `baseline/hardware-qemu.log` showed xHCI polling, then SMP ready,
  then NVMe MSI-X. `tools/test_hardware.py` originally ignored `LIMINE_DIR`;
  the initial host failure is preserved in `hardware.log`. On QA14 the
  installer and installed path both polled with MSI-capable devices.
- [DONE] QA14 BIOS i440FX, TCG multi/max, 1024 MiB: requested 1/2/4/8/16/32,
  MADT matched each, online 1/2/4/8/8/8. Optical Try sessions: BIOS 8/1024,
  OVMF 4/2048, coretest successful. Do not equate this with concurrent CPL3.
  The host has 20 logical CPUs; 32 is oversubscribed.
- [DONE] `tools/bench_kernel.py baseline/native.bin baseline/bench` (supply
  absolute or repository-relative paths) captured BIOS 2 GiB TCG multi/max,
  one sample per size, in `baseline/bench/{1,4,8}/measurements.json`. Shell
  including the workload took 2.005/2.205/2.506 s. All reported 100927104
  heap bytes. In 3 s idle the distinct vCPU threads used 0.24/0.23/0.23 host
  CPU seconds in total. Record raw guest TSC deltas, not assumed GHz.
  `/proc/<tid>/stat` on this host repeated process time; use each distinct
  `/proc/<tgid>/task/<tid>/stat` instead. Older CPU costs are not comparable.

| Area reviewed | Risk and order of work |
|---|---|
| Boot and execution | `lib.rs` must publish interrupt destinations before attaching drivers. Limine MP and MADT IDs must agree. Two guarded 8-page lanes per CPU need 578 PTEs at 32 CPUs, beyond one leaf. |
| Concurrency | 105 Rust files, 337 `unsafe` occurrences and 356 lock sites at baseline. Shared CF8/CFC selectors, no preemption pin, global TSS, FX, saved RSP and CR3, single trap capture. Replace entry ownership before dispatching users on APs. |
| Scheduling and isolation | `native::trap`, not the legacy process manager, drives v1. Keep Browser, file brokers, profile and non-Send pipe ownership explicit. User or DMA addresses must never survive their frame owners. |
| Memory and durability | Largest-span selection, 1024 reclaimable frames, contiguous Browser reservation and eager anonymous clearing. Preserve validated fragments, journal barriers, pinned entries, no fallback writes, and controller shutdown order. |
| Drivers and safety | PCI BARs are permanent and DMA initially unremapped. Inspect ACPI before claiming isolation. Keep MSI/poll fallback. Both QA14 ELFs had one RWX load; separate code/data before enabling additional CPU checks. |
| Integration | Preserve 100 Hz call 4, firmware, Ethernet routing, signed update cap `(24 MiB)-512`, 160/128 MiB heaps, embedded apps, ext4 account partitions, Try, login and safe graphics. Serial crash records must not leak panic arguments. |

**Implementation review.** The [earlier core review](#stage-core-architecture)
records upstream revisions and licenses. The following comparisons informed
the [ownership rules](../INTERFACES.md#lock-order-and-memory-ownership).
The kernel overhaul added no external source or dependency.

| Reference | Choice for Pulsar |
|---|---|
| [Redox wait conditions](https://github.com/redox-os/kernel/blob/master/src/sync/wait_condition.rs) and [Hermit thread tests](https://github.com/hermit-os/kernel/blob/b000feb57e141eaf58d85aafa12ffdf43968bd60/tests/thread.rs) | Avoid allocating or retaining foreign context references while parking. Use slots in the owning group, remove timed-out waiters, and exercise wake, join and teardown through the native ABI. |
| [Theseus preemption](https://github.com/theseus-os/Theseus/tree/theseus_main/kernel/preemption) and [Asterinas TLB operations](https://github.com/asterinas/asterinas/blob/7e0f2a14ff52457620948830f3c556787a7e1063/ostd/src/mm/tlb.rs) | Theseus uses its own CPU-local macros, CPU and APIC crates; Asterinas ties invalidation to OSTD frames, IPIs and deferred release. Use Voryael's GS slot for non-transferable pins. Wait for every target's acknowledgement before reuse. |
| [Linux EEVDF](https://docs.kernel.org/scheduler/sched-eevdf.html) and [Zircon handles](https://fuchsia.dev/fuchsia-src/concepts/kernel/handles) | Use eligibility and deadlines in a bounded ready set. Keep descriptor rights local to a process and explicit across launch. No scheduler code, cross-process handle protocol or runtime dependency imported. |
| [`raw-cpuid` 11.6.0](https://docs.rs/raw-cpuid/11.6.0/raw_cpuid/) and [`buddy_system_allocator` 0.13.0](https://docs.rs/buddy_system_allocator/0.13.0/buddy_system_allocator/) | Both MIT. The former uses `bitflags`; the latter's frame sets require heap storage. Use core CPUID intrinsics and place the bounded zone metadata in validated physical RAM before starting workers. |

### 2. Ownership and boot ordering

- [DONE] `p2/{link,unit,core,hardware}.log` (`tools/check_kernel.py ... --hardware`):
  real release link, 8-thread ticket-lock host test, 1–8 vCPU core gate,
  USB optical read, HID unplug/replug and hub, real MSI-X and MSI-only
  xHCI input, polling/PS2 fallback, NVMe interrupts, barriers, reboot,
  timeout and wrong-namespace protection. Live optical boot and ATA save
  passed. Staged Live SHA256 `6045a130d2be3d15639520734beafb53eabb04c19fc656335bb7718664a6f8c2`,
  134217728 bytes, both copies and aliases checked. This is the **phase 2**
  payload, before CPU changes. `baseline/desktop.log` and `performance.log`
  used the installed QA13 snapshot; Browser sample 4.38 s, idle/pointer/
  workspace/overview costs 0.02/0.08/0.67/0.68 vCPU s per 3 s.

### 3. CPU-local state

- [DONE] `p3/{link,unit,core}.log`: BIOS multi-thread TCG max passed
  1/2/4/8/16/32 with unique APIC IDs, 512 jobs per active lane, at least
  two switches and three flushes per AP; private page fault, IPC and
  deliberate panic/exception and nosmp gates passed. `p3/max.log` and
  `p3/qemu64.log` additionally verified two threads preserving distinct
  YMM and XMM patterns respectively, across 2048 yields per thread.
- [DONE] `p3-irq/{link,unit,core,hardware}.log` passed after adding MADT
  ISA overrides and common IRQ acknowledgement. `p6/bench/4/serial`
  confirms IOAPIC PIT + PS/2, x2APIC and AVX on max.

### 4. Scoped SMP

- [DONE] `p4/{link,unit,core}.log`: CPU-local pins, guarded AP workers,
  batched parallel clearing, acknowledged shared-range TLB invalidation and
  concurrent service slices. The 1/2/4/8/16/32 CPU runs reported 0/528/
  528/528/527/528 paired slices; AP masks 2/e/fe/fffe/fffffffe (hex).
  Installed + ext4 feature check passed. The broker owns both services
  after each join, including the failing peer's final write fault.
- [PARTIAL] Scoped migration at slice boundaries only. Device work and
  conventional application thread groups remain on the BSP.

### 5. Scheduling

- [DONE] `p5/{link,unit,core,hardware,elf}.log` passed: eligibility and
  earliest virtual deadline selection on desktop, worker and ABI v1 queues,
  separate live stack storage, timer preemption outside pinned sections,
  bounded sleeper credit, 2:1 host fairness test, join cycle detection.
  Selection charges a handoff, not measured nanoseconds. Retain the 100 Hz
  BSP wake for input and public ticks. Quiescent AP timers are masked.

### 6. Memory and child lifecycle

- [DONE] Corrected a CR2 integer-width error in `p6-vm/link.log`. `p6/`
  passed link, unit, core and hardware gates, `vm-abi.log` passed v1.
  Sorted usable spans feed up to 256 physical 4 MiB buddy zones, with
  32-bit device ceilings, counted frame tokens, and a distinct contiguous
  native reservation. Small kernel allocations use 16–512 byte slabs and
  return empty pages. Host tests check holes, coalescing, data and alignment.
  Maximum reported 262144 free frames on the 2 GiB bench guest.
- [DONE] Demand-zero anonymous reservations, immutable shared zero page,
  private writes including validated broker copies. `p6-cow/` passed
  link, unit, six-size core gate with fork/write/wait/reap, permission
  denial and termination. Children inherit private mappings only. Allocation
  failure is local to the operation or faulting service. No swap; the native
  arena still reserves physical capacity even for untouched pages.

### 7. ABI and I/O

- [DONE] `p7/{link,unit,core}.log`, `installed-check-7.log`, `poll.log`
  and `async.log` passed. Checked interest masks, timeout, invalid pointer,
  hangup with unread bytes, async denial without a profile grant, eight-ticket
  saturation, cancellation, retry after copy fault, cross-page transfer,
  UID and TCP/EOF. Browser releases its registry lock across user execution.
  Read completion advances on the BSP; device commands remain serialized.
  Baseline installed `baseline/nics.log` passed DHCP/ICMP and link recovery
  on VirtIO-Net, E1000 and E1000e.

### 8. Drivers, interrupts and DMA

- [DONE] `p8/{link,unit,core,dma,hardware}.log` and `installed-check-8.log`.
  Built-in PCI inventory records bus/device/function, master transitions,
  start counts and message vectors. Take snapshots before presenting them.
  Keep register programming, shutdown and recovery with the device owner.
  A DMA buffer owns whole pages down to its last byte of padding. Check
  address limits and continuity, quiesce the controller and retire its grant
  before handing a page back. NVMe uses PRPs for discontiguous pages.
- [DONE] Intel Q35 test: discover one usable segment-zero DMAR remapper,
  validate coverage and address width, publish and flush second-level
  tables, enable translation and issue separate requester grants. Invalidate
  the context and IOTLB synchronously. Firmware-owned units are not taken
  over. `devices` distinguishes active translation from direct addressing.
- [PARTIAL] The qualified configuration is a hypervisor Q35 with supported
  DMA paths. Maximum 15 domains and 512 subordinate table frames. Wireless,
  UHCI, unsupported VirtIO or incomplete coverage prevent activation.
  AMD IVRS discovery reports no OS DMA isolation; AMD device/command
  tables, interrupt remapping, ATS and PASID are outside this implementation.
  See [DMA ownership](../INTERFACES.md#dma-and-block-completion).

### 9. Protection, power and clocks

- [DONE] `p9/{link,unit,dma,core,hardware}.log`, `p9-elf.log`,
  `p9-abi-objects.log`: split the Limine ELF into RW/RX/R/RW segments,
  align the build note, set CR0.WP, gate SMEP and SMAP by CPUID, clear AC
  on user entry and make MMIO NX. Repaired a host-side assembly-object
  collision in simultaneous ELF and ABI tests with private `BUILD_DIR`s.
  Phase 10 also checks aliases after loading.
- [DONE] Distinguish the ABI tick from the nanosecond clock. Select invariant
  TSC only with a valid CPUID frequency ratio, otherwise a running 64-bit
  HPET or PIT fallback. RTC supplies the UTC anchor. v1 calls 95–96 and
  the ELF clock calls expose time and resolution. A failed paired RTC
  snapshot can be retried outside the masked interval.
- [DONE] Enable ACPI mode and fixed power events before checking the
  power button. Preserve the unsaved-document check and ordered shutdown.
  `p9-power/platform.log` passed PIC and IOAPIC power-off, then stopped at
  OVMF optical startup. `p10-wx/platform.log` passed all seven configurations
  at that checkpoint. The firmware issue was isolated further in phase 11.
- [PARTIAL] SMBIOS design capacity and nominal probe ratings are inventory,
  not live battery or temperature samples. A validated Intel digital sensor
  can report distance to its thermal limit. Hardware readings remain
  [UNTESTED]. Phase 11 later exercised the invariant-TSC selection
  path with a [synthetic CPU model](#clock-selection).

### 10. Storage, processes and diagnostics

- [DONE] `fs-tests2.log`: 50 filesystem tests passed, one opt-in case.
  Check whole `BlockDevice::read_blocks` ranges, batch aligned ext4 reads,
  reject stale cache fills after a generation change and preserve pinned
  entries during replacement. This checkpoint used `rep insw` / `rep outsw`
  and validated LBA28. The [installed I/O recheck](#installed-ext4-transactions)
  later replaced the write instruction. NVMe overlaps two reads using
  independent 8 KiB PRP pairs and matches completions by CID. Keep writes and barriers ordered;
  an uncertain completion offlines the namespace and retains its DMA.
  `p10-queue/{unit,link,core,dma,hardware}.log` passed.
- [DONE] QMP walks found writable or executable aliases despite the
  corrected ELF. The private Limine root omits the low identity map,
  splits direct-map leaves over the image, makes all direct aliases NX
  and removes write access to text and rodata. Keep the loader tables
  available to starting APs. `p10-wx/` passed the physical walks. The
  PVH probe uses separate tables. One entry per CPU replaces the old
  syscall dispatcher. Only BSP v1 scalar queries 0, 4 and 17 take the
  integer fast path. Browser saves the FX area and user frame separately.
- [DONE] The IOAPIC delivered about twice the expected PIT tick rate in
  mode 3. Switched to mode 2, divisor 11,932; measured against HPET and
  kept the PIT-only path (`p10-pit/{pic,ioapic}/`). See final rates below.
- [DONE] `p10-affinity/`, `p10-events/`, `p10-batch/`: change placement
  only at a stopped context, join every loan before ordered pipe callbacks
  and revoke shared pages only after both roots stop. Four distinct stages
  may run together. A 32-entry registry issues monotonic PIDs and validates
  same-owner parents. A lease ties process cleanup to the owning job,
  including partial pipeline creation. Service children have a separate
  namespace. Reuse an exclusive COW page in place. Add masked events,
  deadline waits and owner-only shared-page revocation.
- [DONE] Keyed FIFO parking, timeout removal, ELF signal masks, pending
  state, targeted delivery and trusted sigreturn. Preserve caller SIMD and
  TLS, check executable handlers/restorers, interrupt blocked waits and
  clear invalidated poll deadlines. Pipes handle short writes atomically,
  wraparound, peer close and read-before-hangup. A malformed user stack
  can no longer strand an IRQ in service.
- [DONE] `kstats` snapshots per-CPU work, scheduling, contention, faults,
  free frames and live processes. A 128-entry numeric ring records recent
  events. A missing heartbeat for 500 ticks records a stall without I/O
  in the ISR. Each CPU gets a 16 KiB emergency IST1 stack. Deliberate
  double fault, watchdog and bad user stack passed in `p10-batch/core.log`.

### 11. Integration and qualification

- [DONE] `p11-move/`: transfer a stopped native or compatibility thread's
  register frame, FS base, vector state and CR3 to an eligible AP. Capture
  CR2 there, return to the BSP for faults, signals and syscalls, and honor
  the mask again after broker re-entry. Repeated short remote syscalls
  cannot outrun every timer request. `p11-timeshare/`: charge elapsed
  queue-owner TSC residency with bounded debt and exclude native broker
  pauses. Worker lanes retain equal timer requests. In-place saved contexts
  avoid a second 1 KiB copy on switch.
- [DONE] `p11-window/`, `p11-ram/`, `p11-zones/`: replace the contiguous
  physical reservation with a 512 MiB virtual window in supervisor slot
  507. Reserve 64 KiB runs transactionally, clear through the direct map,
  track live 4 KiB pages and invalidate before returning empty runs. Keep
  at least 4 MiB for other frame clients. Cluster sequential faults up to
  64 KiB, with single-page or zero-page fallback on speculative failure.
  Precommit lazy output before consuming network data. Size buddy metadata
  from sorted usable spans, carve it out of the largest and bound it to
  16,384 zones (at most 64 GiB of full zones). Report omitted pages.
- [DONE] `p11-store/`: preserve redacted crash records across a new VM
  process with an explicitly provisioned `ivshmem-plain` file. Validate the
  last completed CRC-protected slot on the next boot. COM1 remains the
  default. See the [record layout](../INTERFACES.md#crash-journal).
- [BUG] `p11/platform.log` reproduced the 120 s OVMF timeout without a
  Voryael banner. With a 16 s shell observation window, `p11/uefi-capture`
  reached the shell 3/12 times on Q35, host performance cores 3/6, i440FX
  IDE 0/6, explicit AIO threads and io_uring each 1/6. The same Q35 disc
  via firmware VirtIO-SCSI reached it 8/8 (`p11/uefi-scsi/`). Use that
  transport for KVM/OVMF optical qualification, keeping the 120 s gate.
  Retain BIOS ATAPI, USB optical and separate native storage coverage.
  Disk-only OVMF/ATA loading can also be slow.
- [DONE] `p11-final/pipeline4.log` exposed the scheduler heartbeat splitting
  a serial statistics line. Pin bounded records across task preemption
  while leaving IRQs enabled. `p11-record/` passed the unchanged assertions.
  `p11-record/pvh/` then exposed a direct-load reset: the old 4 MiB stack
  and 6–8 MiB demand probe overlapped the growing image. `p11-boot/`
  passed after linking a 512 KiB BSS stack and faulting at virtual 4 GiB
  outside the identity map. Wait for the complete CPU record in the probe.
- [DONE] `p11-workspace/`: locked workspace build, 183 tests passed,
  zero failures, one ignored. Ran the opt-in FAT recovery case separately:
  one passed. Both `x86_64-unknown-none` release feature combinations
  (`installer-media` and `installed-system`, each with `ext4-qualification`)
  compiled with the matched Rust 1.100.1 sysroot and portable target flags.
  `p11-verify/`: release links, ten kernel algorithm tests, boots,
  deployments, benchmarks and media inspections. Manifest and unused-code
  warnings remain; Cargo also flagged `argon2` 0.6.0 for future Rust
  incompatibility in the freestanding build. Limine boot tests use the
  linked release static library; freestanding Cargo builds are separate
  compilation checks.
- [DONE] `p11-io/workspace/`: repeated the locked build, tests (183 passed,
  zero failures, one ignored), separate FAT recovery and both freestanding
  release builds after the [ATA write correction](#installed-ext4-transactions).
  Compared both boot media source archives with `p11-verify`: only ATA,
  PCI discovery, the boot-time call site, benchmark and hardware test changed.
- [DONE] `p11-console-probe/`: fixed the [visible console selection](../DECISIONS.md#pulsar-kernel-select-one-visible-console-at-boot)
  after tracing a warm file preview. `graphic/net.png` and `recovery/net.png`
  show the saved string and all MAC digits. Direct PVH `text/` verified
  scrolling and clearing through both screenshots and a 4,000-byte VGA
  memory readback. `p11-console/workspace/` passed the locked workspace
  build, 183 tests with zero failures and one ignored, the separate FAT
  recovery case and both freestanding release combinations. The timing
  fixture is now part of the source distribution and kernel QA tools.
- [DONE] `p11-pool/workspace/`: locked workspace build and tests (185
  passed, zero failed, one ignored), separate FAT recovery and both
  freestanding release feature sets passed. The manifest, unused code
  and `argon2` future-compatibility warnings noted above remain. Both
  [new images](filesystem-overhaul-progress.md#pulsar-kernel-media) and
  the two earlier versions used to reproduce the timeout are archived.

#### Frame allocator contention

[BUG] `p11-console/gate/firmware/32/serial`: on KVM Q35 with OVMF, 6 GiB
and other guests running, all 32 CPUs started, then the first `coretest`
worker join timed out. The panic at `smp.rs:0x16b` is line 363, after
the BSP's own work. The build ID matches the Live kernel. The last event
was a one-page shootdown. A standalone boot succeeding was insufficient
to qualify this case.

[DONE] `p11-pool/pressure.py` captured PIT, round, ticket and lane
counters via QMP using the same `p11-console` binary and boot disc.
`old-full/samples.jsonl` showed 31–32 outstanding tickets during much
of a successful run. `old-pinned-{one,peer}/` reproduced the panic in
two concurrent guests after placing their BSPs on host CPU 0 and all
APs on CPU 12. One failed in round two, the other in round one. In the
latter the number of completed page iterations advanced from 532 to
2,338 between ticks 76 and 320 while the BSP was already at 256. The
corresponding `next − serving` counts were 31 at both samples. No
worker could skip the next ticket, even if its owner had no host time.

[DONE] `paging/pool.rs` now distributes whole zones over 32 banks and
records the issuing bank in each token. An unrestricted miss can skip
an empty bank until a release. The native extent reserve applies once
across the whole machine. The two new host tests cover sparse bank
boundaries, restricted DMA allocation, reference saturation, remote
release, coalescence and simultaneous claims against one reserve.
`new-pinned-{one,peer}/` passed both simultaneous probes on the pilot:
32,256 frame iterations and three shootdowns per AP in each guest.
`pilot32/` passed the new `tools/test_kernel_platform.py` regression
check: repeat the full test at the shell with all 31 APs confined to
one host CPU. Assert cumulative 1,024 jobs per AP lane, six flushes,
preemption, identical free counts and zero stalls. Keep the 300-tick
join bound, full workload and fatal failure behavior.

[DONE] Repeated on `probe.bin` extracted from the **rebuilt Live ISO**.
Four simultaneous Q35/OVMF KVM guests, each with 32 vCPUs and 6 GiB,
completed 32,256 iterations, three flushes per AP and reached the shell.
`live-{one,peer}/samples.jsonl` used the failing CPU placements above.
`live-six` restricted the VM to CPUs 0,2,4,6,8,10; `live-full` used the
full host set. First observation of all jobs complete was respectively
1.641, 1.639, 0.612 and 0.409 s after sampling began at the online
banner (about 200 ms between samples). These numbers include bootstrap
work and serve as progress evidence, not precise worker timings.

[DONE] A separate comparison isolated the allocator change. In
`p11-pool/contention/trials/`, `contention.py` alternated three pairs
of SeaBIOS KVM `host` guests with 32 vCPUs and 2 GiB. Ran one guest at
a time on the same six host performance cores. This comparison starts
at **`p11-console`**, the last single-lock build. All six guests passed
the initial exhaustion and reclamation check, both rounds of 256 jobs
on each of 63 lanes, and three acknowledgements on each AP. Each guest
returned to its starting free-frame count with zero reported stalls.

| Median (range) | `p11-console` | `p11-pool` |
|---|---:|---:|
| After exhaustion report to first CPU report, ms | 1,007.465 (906.631–1,172.912) | 9.764 (9.668–10.197) |
| Entire `coretest` command, ms | 1,018.547 (917.284–1,183.614) | 21.088 (20.247–21.643) |
| Contended kernel lock acquisitions | 64,417 (64,402–64,474) | 0 (0–0) |

These are host observations of serial markers, including rendezvous,
page clearing and shootdowns. The counters cover **all** ticket locks
between the two `kstats` snapshots. The 99.0% reduction in this worker
interval is specific to the deliberately oversubscribed test. The first
harness attempt (`contention.log`) stopped before the test because
all-zero AP rows are suppressed. `contention-trials.log` checks the
online count at boot and requires all 32 activity rows after the work.

#### Compatibility and ownership

[DONE] Compared the installer source archive to `baseline/tree.sha256`.
The 25 installer files, including all 12 Chromium inputs, 18 GUI files,
34 driver-crate files, nine firmware files, four update files, 12 notices
and 19 application files matched. The only change among 115 userland
inputs was nine added SDK header lines. `Cargo.toml`, `Cargo.lock`, the
kernel manifest and codename registry also matched. These are source
comparisons; runtime checks follow in the matrix.

| Execution profile | Supported contract | Boundary |
|---|---|---|
| [Native v1](native-app-abi.md#calls), including Browser | Up to 32 threads, joins, TLS, FIFO waits, weights, affinity, demand-zero mappings, clocks and granted I/O. | One active thread per address space. BSP services grants and collects up to eight read tickets. |
| [Installed foreground](native-app-abi.md#installed-foreground-abi-v1) | Authenticated static apps, leased PIDs, selected documents, endpoint-scoped TCP, modal surface and pipes. Up to four independent stages can execute together. | Explicit launch grants, no inherited descriptors or general background jobs. |
| [Paired services](native-app-abi.md#paired-service-entry-ipc-pair) | Two separate roots, FIFO messages, events, one revocable shared page and one private COW child per parent. | Boot fixture with its own PID space. No file, network or device inheritance. |
| [ELF compatibility](native-app-abi.md#separate-elf-compatibility-experiment) | Up to 16 threads, private mappings, read-only archive files, pipes, poll, identity, clocks, futex waits and limited signals. | Eager mappings, restricted signal frames, no general `fork` or `exec`. No native subsystem requires this dispatcher. |

### Kernel verification matrix

QEMU 11.1.4, x86_64, 20 logical host CPUs. `pc` denotes i440FX.
A 32-vCPU VM oversubscribes this host.

#### Current media and installed kernel

See the [media record](filesystem-overhaul-progress.md#pulsar-kernel-media)
for hashes and the distinction between an installed disk and a Live boot.
The paths below are under `p11-pool/`. `probe.bin` (extracted first),
`native.bin` (linked by the gate) and `live.bin` (extracted for the boot
tests) match. The installed snapshot `desktop.img` is a private copy of
the pre-overhaul enrolled QA13 fixture with `::system.bin` replaced.

| Evidence | Configuration and result |
|---|---|
| `media-proof.log`, `source-check.log` | [DONE] 748 matching ZIP entries. Imported all 25 bundled QA modules, passed all 12 kernel algorithm tests and built both release feature sets from extracted sources with locked offline Cargo, local target sysroot, cached dependencies and app archive. |
| `check.log`, `gate/pvh/` | [DONE] Direct PVH demand fault, `0xdeadbeef` readback, prompt and `kstats` in VGA memory. Separate Limine release link and 12 host tests. |
| `gate/platform.log`, `gate/firmware/` | [DONE] BIOS TCG `qemu64` pc: 2 CPUs, PIC/no HPET at 384 MiB and IOAPIC at 768 MiB. KVM `host` BIOS pc 1/512 and 16/4096, BIOS Q35 8/2048, OVMF pc 4/1024, OVMF Q35 2/768 and 32/6144 (CPUs/MiB). Exhaustion/reclamation, 16 physical permission walks per VM covering both ends of all loads and their aliases, no low mappings, fixed power button and S5. |
| `gate/firmware/32/serial` | [DONE] 32 online, x2APIC, XSAVE/AVX, WP/SMEP/SMAP. 1,120 metadata pages, 1,517,959 frames, zero omitted. After a normal boot exercise, repeated with all 31 APs on host CPU 19 and BSP on CPU 0. Both samples: 1,517,959 free, zero stalls. Cumulative 1,024 jobs per AP lane, six flushes per AP. |
| `entries.py`, `entries/{state.json,cpu*,root,pdpt,pd,pt*}` | [DONE] KVM Q35 SeaBIOS 32 CPUs, 2 GiB. Stopped the guest after `coretest`, read all 32 live register sets and TSS/IDT bytes. Distinct GS, GDT, TSS, RSP0, IST1 and IDT per CPU; identical gates with IST1 only on vector 8. WP, NX, SMEP, SMAP and XSAVE mask 7 on all CPUs. One supervisor CR3; all 31 AP stack pointers in their assigned lanes. Physical table walk found 64 absent guards, 512 unique supervisor RW/NX stack pages and a retired scratch PTE. Resumed and checked the shell. |
| `gate/core.log`, `gate/crash/` | [DONE] BIOS TCG `max` 1/2/4/8/16/32 CPUs, 512 jobs/lane, three flushes/AP. Paired-service parallel slices 0/549/549/549/549/549, all APs used. Private COW, wait/reap, shared-page revocation, events, migration, TLS, AVX and `qemu64` SSE, remote faults and `nosmp` passed. Verified malformed user stack, watchdog, Rust panic, invalid opcode, double fault, journal rotation, CRC, redaction and recovery. |
| `gate/core.log` pressure cases | [DONE] Restored 58,612 free frames after three 128 MiB commit/discard passes at 384 MiB. At 256 MiB, failed locally with status 517 and restored all 25,868 frames. |
| `topology.log`, `smt/{xAPIC,x2APIC}/` | [DONE] QMP, CPUID and MADT agreed on two sockets × three cores × two SMT threads with hardware IDs 0–5, 8–13. Both ordinary `host` and `host,x2apic=off` used all 11 APs with logical mask `0xffe`, full worker counts and zero stalls. |
| `gate/dma.log`, `gate/hardware.log` | [DONE] Q35 Intel VT-d three domains, 143 pages, six revocations, `FSTS=0x0`; AMD IVRS no-isolation fallback. NVMe PRPs, IRQs, reboot, namespace refusal and timeout without redirected writes. xHCI USB CD read, HID detach/return and hub, MSI-X/MSI/polling and PS/2 fallback. Visible `cat`, PIIX3 dword writes, diagnostic rescan and forced word fallback. |
| `pipeline{1,2,4,8}.log` and `serial` | [DONE] 39 distinct installed launches at each size, including failures. Peak placements 1/2/4/4. Zero live leases and stalls. Free frames before and after 449,478 / 449,440 / 449,326 / 449,029. AP slices at four CPUs 36/36/35 and at eight 16/16/15/15/15/15/15. |
| `nics.log`, `policy.log`, `bridge.log`, `isolated.log`, `transfer.log` | [DONE] VirtIO-Net, E1000 and E1000e DHCP, ICMP and link recovery; authentication, owner policy, DNS recovery, static routing, host-only IPv4 and link-local IPv6, bridged guest IPv4. All three passed UDP and a hash-checked 4 MiB TCP echo each way. |
| `browser.log`, `failover.log`, `tls.log` | [DONE] HTTP, pointer, DOM keyboard, tabs, reload, Search, reduced motion, link failover to E1000e and return to VirtIO. Browser with the Live kernel followed a local HTTP→HTTPS redirect and rejected untrusted, wrong-name and expired certificates on each Ethernet model. |
| `setup-net.log`, `profiles.log` | [DONE] Installer DHCP, no-radio state, masked input and cancellation. A fresh test disk accepted an independently sealed VWT1 transfer, refused the wrong passphrase, honored Ethernet opt-out and passed account reseal, login and forgetting. No radio was involved. |
| `try-{bios,uefi}.log`, `corrupt.log`, `live-check.log` | [DONE] Diskless installer Try (8/4 CPUs), altered ESP refused before writing, Live desktop and ATA persistence on both firmware paths. |
| `deployment-proof.log`, `esp.log` | [DONE] Five [fresh installations](filesystem-overhaul-progress.md#installed-systems-after-frame-banking), disk-only setup and login, lock/unlock, two accounts, SDK, Code, Browser and clean profile exports. Installed kernels matched on SeaBIOS ATA, OVMF ATA including safe graphics, OVMF AHCI, and OVMF NVMe under TCG and KVM with host affinity. |
| `elf.log`, `abi.log` | [DONE] Five ELF tests and seven native v1 tests, including wait/signal/poll, missing library, isolated user fault, denied grants, cancellable profile reads, retry after copy fault, two independent TCP replies and EOF. |
| `ata.log`, `nvme.log`, `update.log` | [DONE] Guest ext4 writes, dirty remount, clean detach, `e2fsck`, UID/GID, mode and content on both buses. Verified HTTPS, interrupted download, offline staging, Settings approval, replay refusal, signed ext4 package sets, account isolation, removal, key rotation, interrupted bank writes, failed-boot isolation and rollback. |
| `disk-probes/`, `disk-{bios,tcg,uefi}.log` | [DONE] Build scripts, BIOS and UEFI development builds, KVM SeaBIOS, TCG and KVM OVMF desktop boots, v5, FAT32, NTFS and ext4 fixtures. See [disk hashes](filesystem-overhaul-progress.md#supplementary-kernel-disk-probes). |

#### Clock selection

[DONE] Stock QEMU, `p11-pool/gate/firmware/clocks/`: both KVM guests
reported an invariant TSC and zero CPUID.15H ratios. The CPL3 fixture
alternated between two CPUs 32 times, checked the executing CPU, wall,
monotonic, raw, boot and coarse clocks and rejected invalid IDs. With HPET
it measured 250.013210 ms over 25 ticks (10 ns resolution); with HPET
disabled it measured 250.000000 ms (10 ms). The three IOAPIC rate checks
in `gate/platform.log` observed 99.7, 99.6 and 100.4 Hz. Even specifying
`tsc-frequency=2400000000` left the ratios zero (`frequency.log`); KVM
changed the actual counter rate and TCG rejected `invtsc`.

[DONE] **Synthetic CPU model, separate from the stock matrix.** Reused
the exact `frequency/native.iso` and 2.4 GHz KVM counter. In this
test only, `p11-pool/clock-model.{c,py}` supplied the omitted CPUID.15H
entry for each of the two vCPUs when QEMU configured KVM. No change
to the kernel, firmware, timer interrupts or measured values. The first
fixture assumed an existing zero entry and stopped before boot
(`clock-model.log`); QEMU omits that entry. `ratio.log` and
`ratio/measurements.json` record the four corrected cases:

| CPUID frequency / invariant bit | HPET | Clock selected | Resolution | 25 ticks |
|---|---|---|---:|---:|
| 24 MHz × 100 / 1, yes | present | invariant TSC | 1 ns | 249.636109 ms |
| 24 MHz × 100 / 1, yes | absent | invariant TSC | 1 ns | 249.705194 ms |
| 24 MHz × 1,000 / 1, yes | present | HPET | 10 ns | 250.006340 ms |
| 24 MHz × 100 / 1, no | absent | PIT | 10 ms | 250.000000 ms |

The TSC cases checked elapsed time against the raw counter and the PIT
interval. Physical TSC synchronization and wall-clock accuracy remain
[UNTESTED]. The reported resolution is the API unit, not an accuracy claim.

#### Before console selection

Paths in this table are under `p11-io/`.

| Evidence | Configuration and result |
|---|---|
| `source-check.log` | [DONE] Extracted installer sources, 25 bundled QA imports, ten kernel algorithm tests and both offline freestanding release builds. The host supplied cached dependencies, matched sysroot and application archive. |
| `check.log`, `gate/{pvh,unit.log,link.log}` | [DONE] Direct PVH boot, demand fault, shell and counters; native release link and ten kernel tests. The linked binary matches the kernel on the Live ISO byte for byte. |
| `gate/platform.log`, `gate/firmware/` | [DONE] All eight configurations in the preceding build's matrix below passed again, including the 16 permission observations per boot, power button and S5. IOAPIC PIT rates 99.7, 99.6 and 100.2 Hz. At 32 CPUs / 6 GiB: x2APIC, XSAVE/AVX, WP/SMEP/SMAP, 1,120 metadata pages, 1,517,957 managed frames and zero omitted pages. |
| `gate/core.log` | [DONE] TCG 1/2/4/8/16/32 CPUs: all online, 512 jobs per active lane and three acknowledged flushes per AP. Paired-service parallel slices 0/549/550/549/549/549 with all APs used. AVX and SSE, migrated threads, remote faults, COW, wait, shared pages, events and `nosmp` passed. |
| `topology.py`, `smt/{xAPIC,x2APIC}/` | [DONE] KVM 2 GiB with two sockets × three cores × two SMT threads. Verified the shape through QMP and compared CPUID, MADT and worker reports. With both `host` and `host,x2apic=off`, APIC IDs 0–5 and 8–13 produced 12 online CPUs, dense logical AP placement mask `0xffe`, full worker counts, three shootdowns per AP and zero stalls. |
| `clock.py`, `clocks/measurements.json` | [DONE] Two KVM CPUs, 1 GiB, `host,migratable=off,invtsc=on`. CPUID reported invariant TSC but zero leaf 0x15 ratios. The kernel selected 64-bit HPET (10 ns resolution) or PIT (10 ms) with `hpet=off`. Alternating logical CPU affinity 32 times checked CPU identity, monotonic, raw, boot, coarse and RTC wall clocks and invalid IDs. 25 PIT ticks took 250.038 / 250.000 ms. [UNTESTED] A valid TSC ratio. |
| `gate/core.log`, `gate/crash/` | [DONE] After three 128 MiB commit/discard rounds, 58,610 frames restored at 384 MiB. On local status 517 at 256 MiB, all 25,866 restored. Bad stack, watchdog, Rust panic, invalid opcode, double fault, journal rotation, CRC, redaction and recovery passed. |
| `gate/dma.log`, `gate/hardware.log` | [DONE] Q35 Intel VT-d: three domains, 143 pages, six revocations, `FSTS=0x0`. AMD IVRS identified with explicit no-isolation fallback. NVMe, Ethernet, xHCI detach, hub input, MSI-X/MSI/polling, PS/2, namespace refusal and timeouts with no redirected writes passed. Also verified the packaged ATA writer, diagnostic rescan and forced word fallback. |
| `pipeline{1,2,4,8}.log` and corresponding `serial` files | [DONE] Four KVM 2 GiB installed snapshots. Each completed 39 distinct launches, including failure cleanup. Peak concurrent placements 1/2/4/4. Zero live leases and stalls. Free frames before and after: 449,503 / 449,451 / 449,323 / 449,026. At four CPUs the APs served 36/36/35 slices; at eight, 16/16/15/15/15/15/15. |
| `nics.log`, `policy.log`, `failover.log`, `browser.log` | [DONE] DHCP, ICMP and link recovery on VirtIO-Net, E1000 and E1000e. Authentication before traffic, owner policy, DNS recovery and Browser failover to E1000e and back to VirtIO. HTTP, pointer, DOM keyboard, tabs, reload, Search and reduced motion passed. |
| `try-{bios,uefi}.log`, `corrupt.log`, `live-check.log` | [DONE] Diskless installer Try (8/4 CPUs), rejection of altered ESP before writing, Live desktop and ATA persistence on both firmware paths. |
| `bios.log`, `uefi.log`, `esp.log`, `install-ahci/result.log` | [DONE] Fresh ATA and ICH9 AHCI installation, disk-only enrollment, login, owner-only unlock, private ext4 profiles, SDK, Code, Browser and OVMF ATA safe graphics. See [timings and firmware results](filesystem-overhaul-progress.md#installed-systems-after-ata-write-tuning). |
| `install-nvme-{tcg,ecores}/`, `install-nvme/` | [DONE] OVMF TCG and KVM with host affinity, four CPUs, 256 MiB NVMe, manual 64 + 32 MiB profiles, installation through Browser and offline checks. [BUG] The initial KVM disk boot failed before kernel entry. See the [firmware investigation](filesystem-overhaul-progress.md#nvme-firmware-investigation) on copies of that disk. |
| `elf.log`, `abi.log` | [DONE] Five ELF and seven v1 cases, including missing-library failure, signal and poll tests, user-fault isolation, grant denial, cancellation, collection retry, TCP and EOF. |
| `ata.log`, `nvme.log`, `update.log` | [DONE] Standalone ext4 writes, dirty remount, clean detach, `e2fsck`, ownership and data checks. Signed updates on the installed snapshot, interrupted transfer, replay checks, key rotation, failed boot and rollback passed. |
| `disk-probes/`, `disk-{bios,tcg,uefi}.log` | [DONE] Userland and kernel scripts, BIOS and UEFI development builds, KVM SeaBIOS, TCG and KVM OVMF desktop boots, v5, FAT32, NTFS and ext4 fixtures. See [disk hashes](filesystem-overhaul-progress.md#supplementary-kernel-disk-probes). |

#### Before ATA write tuning

Paths in this table are under `p11-verify/`. All requested CPUs came
online in the normal MP cases.

| Evidence | Configuration and result |
|---|---|
| `pvh/serial` | [DONE] Direct `-kernel`, 512 MiB, one recovered fault, `0xdeadbeef`, text shell and counters. No Limine pool on this path. |
| `platform.log`, `firmware/*/permissions` | [DONE] TCG `qemu64`, BIOS pc 2 CPUs: PIC/no HPET at 384 MiB and IOAPIC at 768 MiB. KVM `host`, BIOS pc 1/512 and 16/4096, BIOS Q35 8/2048, OVMF pc 4/1024, OVMF Q35 2/768 and 32/6144 (CPUs/MiB). Exhaustion/reclamation, CR0.WP, NX, both ends of all four loads and direct aliases, no low aliases, fixed power button and S5. Three measured IOAPIC rates: 99.6, 100.0 and 100.5 Hz. |
| `core.log` | [DONE] BIOS multi-thread TCG `max` 1/2/4/8/16/32. 512 jobs per active lane, three shootdown acknowledgements per AP, 549 paired parallel slices per MP case. AP placement masks `2/e/fe/fffe/fffffffe` (hex). COW, wait/reap, events, shared access denial, `nosmp`, AVX on `max` and SSE on `qemu64`, TLS, CPU migration and remote page faults. |
| `core.log`, `crash/` | [DONE] Three 128 MiB commit/discard passes at 384 MiB, 58,613 free frames before and after. At 256 MiB, local status 517 with all 25,869 restored. Bad stack status 269, heartbeat stall, panic, invalid opcode, double fault, journal rotation, CRC, redaction and recovery from damaged newest slot. |
| `dma.log`, `dma/{intel,amd}/serial` | [DONE] Q35 4/1024, NVMe concurrent reads and boundary checks, xHCI keyboard detach, E1000e DHCP. Intel VT-d: three domains, 143 mapped pages, six revocations and `FSTS=0x0`. AMD IVRS: explicit unisolated fallback. |
| `hardware.log` | [DONE] USB CD and ISO read, HID removal/return and hub input, MSI-X, MSI-only, polling and PS/2 fallback. NVMe IRQ, write, clean/cold reboot, 4 KiB namespace refusal, timeout/offline and no redirected writes. |
| `elf.log`, `abi.log` | [DONE] Five ELF and seven v1 cases, including missing library, signal/wait and poll fixtures, fault isolation, profile denial, cancellation, collection retry, two TCP responses and EOF. |
| `pipeline{1,2,4,8}.log` | [DONE] KVM 2 GiB installed snapshots, 39 launches per size including failure cleanup. Active leases returned to zero, no stalls, free frames unchanged at 449,524 / 449,458 / 449,281 / 449,054. Peak simultaneous placements 1/2/4/4. Four-CPU AP slices 36/36/35; eight-CPU 16/16/15/15/15/15/15. |
| `nics.log`, `policy.log`, `failover.log`, `browser.log` | [DONE] VirtIO-Net, E1000 and E1000e DHCP, ping and link cycling; authenticated traffic, owner-only policy, DNS timeout and recovery. Browser switched from VirtIO to E1000e after link loss and back after DHCP. HTTP, DOM input, tabs, reload, Search and reduced motion passed. |
| `bios.log`, `uefi.log`, `esp.log`, `live-check.log`, `corrupt.log`, `ata.log`, `nvme.log`, `update.log` | [DONE] Fresh installations, Live saves, corrupted payload refusal, ext4 dirty remount and clean detach, signed update and rollback. See [payload identities, timings and qualification boundaries](filesystem-overhaul-progress.md#pulsar-kernel-media). |
| `try-{bios,uefi}/serial` | [DONE] Installer **Try Voryael**, no hard disk, KVM 8/1024 SeaBIOS and 4/2048 OVMF. RAM file readback, frame exhaustion and reclamation, 512 jobs per active lane, three shootdowns per AP, zero stalls. Inspected both confirmation screens and desktops. |
| `disk-probes/` | [DONE] `build.sh`, `test_build.sh`, BIOS and UEFI development image builds, four CPUs and 1 GiB. KVM BIOS, multi-thread TCG OVMF and KVM OVMF retry reached the desktop and read all three foreign fixtures. [BUG] First KVM OVMF attempt exceeded 150 s before a kernel banner. See [disk probes](filesystem-overhaul-progress.md#supplementary-kernel-disk-probes). |

### Kernel measurements

[DONE] The reference is the preserved Pulsar working kernel, **not** the
published Eclipse release. The current comparison uses `p11-pool/`.
Earlier checkpoints below show how the ATA and console regressions were
identified. Each table compares its own matched inputs. Guest TSC units
are specific to the machine and accelerator. The samples are local
observations, not latency guarantees.

#### Current KVM results

SeaBIOS, four KVM `host` vCPUs, 2 GiB. Ran one VM at a time with the
harness and QEMU restricted to host CPUs `0,2,4,6,8,10`, one thread per
performance core. The two linked `native-run` binaries have SHA-256
`ecffc74ab5c48f5b65a483bfc653a776a615eeb8a412fd3fe3156e3cdf0a2fce`
and `a81662eb31dfedfe1fba8cea336224c5f2a9af0694567ab82ed51babca2a3a87`.
The latter matches the packaged Live kernel. `tools/bench_kernel.py`
compiled each program **once** for both sides, alternating which VM ran
first. See `p11-pool/kvm-{bench,mixed,messages}/4/measurements.json`
for the binaries' hashes and seven cold starts per side per case.

| Median guest TSC delta | Before | `p11-pool` | Change |
|---|---:|---:|---:|
| 8,192 scalar v1 version calls | 2,340,360 | 1,591,214 | −32.0% |
| 128 thread spawn / exit / join cycles | 661,606 | 596,922 | −9.8% |
| Reserve 2,048 pages | 2,890,990 | 16,576 | −99.4% |
| First read and write of every page | 2,334,108 | 4,093,886 | +75.4% |
| Discard, read zeroes, unmap | 1,518,612 | 1,257,552 | −17.2% |
| **Entire 8 MiB mapping lifecycle** | **6,748,610** | **5,290,822** | **−21.6%** |
| 4,096 voluntary yields in two threads, including spawn/join | 2,386,308 | 3,400,292 | +42.5% |
| Eight v5 profile replacements, 4 KiB each | 799,414,820 | 707,400,600 | −11.5% |
| 32 checked v5 reads, 4 KiB each | 217,506,214 | 28,561,628 | −86.9% |
| v5 writes plus reads | 1,023,116,484 | 738,263,394 | −27.8% |
| 2,048 checked 128-byte pipe write/read pairs | 2,276,054 | 1,950,778 | −14.3% |
| 1,024 eight-byte messages between services | 54,984,704 | 22,675,456 | −58.8% |
| 25 delivered PIT intervals | 671,873,938 | 671,946,250 | +0.01% |

Combined times are medians of **per-trial sums**. Message values round
down to a multiple of 65,536 units to fit two exit statuses. The profile
workload uses a fresh copy of the same formatted v5 fixture on each boot;
see [installed ext4 transactions](#installed-ext4-transactions) for JBD2.
First-touch and voluntary-yield ranges were disjoint in all seven pairs.
The slowest baseline took 2,592,100 and 2,661,404 units respectively;
the fastest current trial took 3,968,202 and 3,221,240. The whole mapping
operation was faster even comparing the slowest current trial (5,792,886)
with the fastest baseline (6,496,426).

**Cold boot without an application.** `p11-pool/cold.py` used the same
affinity, VM size and Limine configuration, seven alternating pairs,
no disk, NIC or test modules. Measured from launching QEMU to arrival
of each marker on COM1, without the workload harness's 100 ms polling.
See `cold/measurements.json` and the 14 serial transcripts.

| Median wall ms | Before | `p11-pool` |
|---|---:|---:|
| First kernel banner | 552.571 | 548.264 |
| Four CPUs online | 780.680 | 576.160 |
| Compositor | 1,262.978 | 1,253.298 |
| First shell prompt | 2,115.531 | 2,087.185 |
| Banner to prompt, paired within each boot | 1,549.861 | 1,544.899 |

The prompt arrived 1.3% earlier (ranges 2,098.117–2,135.221 and
2,074.742–2,096.492 ms). Moving SMP initialization ahead of PCI discovery
also moved its marker. The 205 ms shift in that marker does **not**
measure the time to start secondary CPUs. Both boots include the splash.

#### First-touch and handoff costs

[DONE] To investigate the two slower workloads, `p11-pool/costs.{c,py}`
ran an additional freestanding v1 executable with SHA-256
`247bc790df2260dd89225c89216f99099569ae9506ab3be9b746a8a819d9722d`.
Used the unmodified linked kernels, five alternating pairs per CPU
model and the [same host placement](#current-kvm-results). The guest
saved the values before printing. See `costs-{host,fx}/measurements.json`
and the 20 serial transcripts. Each current boot reported 13,325 calls,
512 faults on CPU 0, none on the APs, zero active leases or stalls and
the original free-frame count after exit.

**Sparse access.** Reserve 16 MiB and touch one byte every 64 KiB.
Check the initial zero and final value. A stride spans a full fault
cluster. Read each location twice in separate passes, then write each
twice in separate passes. The baseline eagerly cleared the allocation.
The current first load maps immutable zeroes; the first store must
replace a read-only translation and commit private backing. The two
passes with existing translations serve as controls.

| KVM `host`, 1,280 observations per row per side | Before median / p95 | `p11-pool` median / p95 |
|---|---:|---:|
| First load, TSC units | 576 / 894 | 1,305 / 1,438 |
| Repeat load | 80 / 86 | 48 / 52 |
| First store | 500 / 534 | 2,168 / 3,492 |
| Repeat store | 50 / 54 | 50 / 54 |

The timestamps bracket each user access, including its translation,
fault handling where applicable and measurement overhead. Store timing
does not imply global visibility. The full sparse operation, including
reservation, four passes, verification and unmap, fell from 6,235,582 to
3,834,868 median units (−38.5%). The dense 8 MiB test above interleaves
reads and writes and benefits from clustering; it is not a single-fault
benchmark. A shorter reservation trades predictable first access for
deferred clearing and allocation.

**Yield and full syscall entry.** Measured call 24 (thread ID, no queue
selection), call 25 with no peer, then two threads each issuing 2,048
yields. The paired loop includes atomic ownership markers, spawn and
join. The second CPU model masks XSAVE, AVX, AVX2, FMA and F16C on
`host`, exercising FXSAVE on the same kernel. The primary model uses
XSAVE with YMM. This is a separate comparison, not a feature change.

| Median TSC units per 4,096 calls | Before → current, `host` | Before → current, masked model |
|---|---:|---:|
| Thread ID | 1,155,432 → 1,810,686 | 1,168,406 → 1,574,868 |
| Yield alone | 1,381,392 → 2,154,544 | 1,372,188 → 1,937,506 |
| Paired yield with markers | 2,419,420 → 3,268,410 | 2,415,564 → 2,982,842 |

On `host` the marker changed owner 4,095 times per baseline run and
4,092–4,094 times now. The median within-run paired-minus-alone
difference was 247 → 286 units per request. Much of the increased
cost was already present **without** a peer, including in the full
thread-ID path. FXSAVE narrowed the gap but did not remove it. These
measurements separate common entry work from peer scheduling; they
cannot attribute the remainder to one instruction or to queue selection
alone. The faster integer-only call 0 does not represent every syscall.

#### Current scheduler and interrupt measurements

[DONE] `p11-pool/timing/4/measurements.json`, three alternating KVM
`host` pairs. The binary built from the packaged `kernel_timing.c`
had SHA-256 `66cdbe26f52e59c6d3b5b4aef99a0bf96fdc17142d307a661a6b0f0c67706d55`.
The two CPU-bound workers never yielded or slept. Exactly one worker
reported each of 180 PIT epochs per boot. Weight selection returned
`-38` before the overhaul and the workers split each run 90/90.
At weights 1024/2048, the current kernel split them 61/119, 60/120
and 61/119. No worker missed more than two consecutive epochs.

| Two user clock queries, pooled TSC units | Before median / p95 | `p11-pool` median / p95 |
|---|---:|---:|
| Straddling a tick change | 8,011 / 16,722 | 5,959 / 8,974 |
| Non-overlapping same-tick control | 694 / 736 | 604 / 650 |

These are 288 observations per row per kernel, taken with one runnable
thread before starting the share test. They measure interruption as seen
at CPL3, including syscall overhead. They do not measure an isolated ISR.

#### Kernel footprint

[DONE] Measured the actual linked ELF files with GNU `size -B` and
`nm -SC`. The installed reference is `::system.bin` extracted from the
enrolled QA13 disk, SHA-256
`65abb56a3eeafd355965782572c5938f843608df71f6897e50a0b71f1e404b88`.
The new files are the [packaged Live and installed kernels](filesystem-overhaul-progress.md#pulsar-kernel-media).

| Bytes | Before | `p11-pool` | Difference |
|---|---:|---:|---:|
| Live ELF file | 7,342,824 | 7,477,824 | +135,000 |
| Installed ELF file | 20,682,808 | 20,857,504 | +174,696 |
| Live text + data + BSS | 143,195,089 | 149,364,986 | +6,169,897 |
| Installed text + data + BSS | 187,571,566 | 193,780,260 | +6,208,694 |

Most of the increase is zero-initialized storage. In the Live image the
32 privilege stacks occupy 2 MiB and the 32 double-fault stacks 512 KiB.
Guarded worker backing grew from 512 KiB to 2 MiB. The native window's
page tables take 1,056,768 bytes and `native::SPACE` grew by 256 KiB.
These are statically sized for the CPU and address-space limits even in
a single-CPU boot. The 128 MiB Live and 160 MiB installed heap arenas
are included in the static totals. Do not add heap occupancy to them.
Buddy metadata comes from separate usable RAM: the 6 GiB OVMF guest
reserved 1,120 pages (4.375 MiB) and managed 1,517,959 frames. Its
[32-CPU exercise](#frame-allocator-contention) returned all of them.

#### Current TCG scaling

[DONE] SeaBIOS, multi-thread TCG `max`, 2 GiB. One observation per CPU
count with all 20 host CPUs available. The prompt measurement includes
the standard workload and 100 ms polling. Idle and pointer motion each
ran for three wall seconds. CPU time is the sum over distinct vCPU
threads, excluding the QEMU main loop. `baseline/{bench,bench-scale}/`
and `p11-pool/bench/` contain each `measurements.json`, console transcript
and screenshot. The benchmark executable matched across all 12 boots.

| Requested | Online before → `p11-pool` | Prompt, s | Idle, vCPU s | Motion, vCPU s |
|---:|---:|---:|---:|---:|
| 1 | 1 → 1 | 2.005 → 2.006 | 0.24 → 0.22 | 0.25 → 0.25 |
| 2 | 2 → 2 | 2.307 → 2.106 | 0.24 → 0.22 | 0.28 → 0.24 |
| 4 | 4 → 4 | 2.205 → 2.106 | 0.23 → 0.21 | 0.24 → 0.25 |
| 8 | 8 → 8 | 2.506 → 2.205 | 0.23 → 0.23 | 0.26 → 0.25 |
| 16 | 8 → 16 | 4.408 → 2.406 | 20.65 → 0.23 | 20.56 → 0.24 |
| 32 | 8 → 32 | 10.223 → 2.808 | 47.65 → 0.22 | 48.51 → 0.25 |

At 32 vCPUs the old threads beyond slot 7 used 47.23 of the 47.65
idle seconds. With all CPUs online the APs parked: the host reported
no additional AP time at its sampling resolution. The change measures
idle behavior on an oversubscribed host, not 32-way throughput. All
12 shell samples reported 100,927,104 occupied heap bytes. At four CPUs
the new guest reserved 357 pages for metadata and managed 484,155 free
frames, with zero usable pages omitted.

At four CPUs the TCG sample took 9,532,470 → 2,622,120 guest TSC units
for scalar calls, 6,327,908 → 8,179,572 for 128 thread lifecycles and
13,179,966 → 11,250,960 for the dense mapping lifecycle. In `mixed/4/`
the yield loop took 22,744,520 → 22,457,804, pipe pairs 21,648,466 →
11,103,582, v5 writes 577,921,524 → 567,179,166 and v5 reads 15,509,826
→ 12,036,886. The one- and four-CPU message floors were 65,994,752 →
57,802,752 and 65,273,856 → 65,208,320. The four-CPU difference is just
one reporting unit. These observations differ from both the [KVM
medians](#current-kvm-results) and the [earlier TCG run](#tcg-scaling).

#### Thread creation and stack size

[DONE] `p11-pool/stacks.{c,py}` separated the first thread launch from
repeated spawn/exit/join cycles. The fixture uses the same worker as
`kernel_bench.c` and checks each join result. Each boot requested
16, 4, 64 and 128 KiB stacks, then repeated in reverse order. For each
size, measured one launch separately, then 128 cycles. Five alternating
four-vCPU pairs on each accelerator, 2 GiB and the [same host cores](#current-kvm-results).
`stacks/measurements.json` records all 20 boots, with two batches per
size per boot and 1,032 verified thread lifecycles per guest. All ten
current boots reported 3,121 calls on the BSP,
no faults, stalls or outstanding leases and the original frame count.

| Requested stack | TCG median per 128 cycles, before → current | KVM median per 128 cycles, before → current |
|---|---:|---:|
| 4 KiB | 1,981,097 → 2,584,605 (+30.5%) | 411,029 → 464,363 (+13.0%) |
| 16 KiB | 2,796,246 → 3,527,767 (+26.2%) | 621,288 → 609,373 (−1.9%) |
| 64 KiB | 5,795,276 → 7,397,935 (+27.7%) | 1,579,960 → 1,349,929 (−14.6%) |
| 128 KiB | 10,198,719 → 10,862,862 (+6.5%) | 2,803,788 → 1,242,038 (−55.7%) |

These are guest TSC units. The first 16 KiB launch in TCG alone took
2,887,252 → 4,951,448 median units, versus 21,456 → 29,710 on its
second visit. The corresponding KVM values were 19,256 → 23,494 and
5,120 → 5,172. The main 128-cycle test includes its first thread, so
the TCG result is particularly sensitive to cold execution. The slowdown
also persisted in the repeated 16 KiB TCG batches. KVM's repeated
16 KiB ranges overlapped, while its 4 KiB batches were consistently
slower and its 64 and 128 KiB batches consistently faster.

The old path invalidated each user address on allocation and release.
The new path reserves the stack and TLS together, clears contiguous runs
and retires both user and broker aliases. At 32 or more mapped pages
it reloads CR3 once instead of invalidating both aliases per page.
The 128 KiB request crosses that threshold. The experiment varies stack
size, not the invalidation instruction alone.

#### Message placement

[DONE] Rechecked the earlier four-vCPU TCG slowdown with the same two
boot modules, varying just the allowed CPUs for the peer. See
`p11-pool/placement.{c,py}`, `placement/measurements.json` and the 50
boot transcripts. Each accelerator used five cold starts per case,
rotating case order and reversing accelerator order on alternate rounds.
All used 2 GiB and the [six-core host restriction](#current-kvm-results).
The first two rows used the original executable on each kernel. The last
three used the current kernel and a wrapper that sets and reads back
affinity, then checks the executing CPU **before** timing the same 512
exchanges. Service 1 stayed on CPU 0 in those controls.

| 1,024 checked messages, median TSC floor (range) | TCG `max` | KVM `host` |
|---|---:|---:|
| Before, default | 62,455,808 (61,276,160–63,635,456) | 54,591,488 (54,525,952–54,788,096) |
| `p11-pool`, default | 62,390,272 (59,768,832–66,125,824) | 22,085,632 (21,561,344–23,003,136) |
| Both on CPU 0 | 61,800,448 (59,244,544–65,601,536) | 4,456,448 (4,390,912–4,587,520) |
| Peer on CPU 1 | 54,722,560 (52,887,552–55,508,992) | 15,597,568 (15,204,352–15,990,784) |
| Peer on CPUs 1–3 | 63,438,848 (56,885,248–66,715,648) | 20,774,912 (20,643,840–21,823,488) |

Every current guest restored its free-frame count and reported zero
stalls and live processes. Remote slice counts on CPUs 1/2/3 were
343/342/342 by default, 1/1/0 with both local (before the mask took
effect), 1,029/1/0 with the peer fixed and 344/343/343 with it spread.
On TCG the two default ranges overlapped and their medians differed
by one 65,536-unit reporting step. The earlier slowdown did not recur.
KVM's default median fell 59.5%, consistent with the seven-pair result.

For these eight-byte transfers, keeping the peer on one AP instead of
rotating it reduced the median by 13.7% on TCG and 24.9% on KVM. Keeping
both local was fastest only on KVM. Avoiding remote dispatch can help
short exchanges; this does not establish a general policy for CPU-bound
services. The tests include broker work, interrupt delivery and joining
the AP. They do not measure an individual IPI.

#### Current installed desktop

[DONE] Checked private snapshots of the same enrolled QA13 disks used
for [installed ext4](#installed-ext4-transactions). The harness and one
guest at a time ran on `0,2,4,6,8,10`. For interactive measurements
`tools/test_pulsar.py` used one TCG `max` CPU, 1 GiB and 1024×768
software scanout. QMP read back a region away from the pointer, clock
and caret until the pixels changed. The 11 samples per motion include
the host command and capture overhead. See `p11-pool/{before-,}latency.log`,
`{before-,}performance.log` and `{before-,}isolated-browser.log`.

| Observation | Before | `p11-pool` |
|---|---:|---:|
| Move, median (range), ms | 17.5 (13.2–31.8) | 18.1 (17.4–27.5) |
| Resize, median (range), ms | 18.1 (17.4–36.8) | 17.9 (17.4–19.6) |
| Workspace, median (range), ms | 48.0 (46.4–53.6) | 49.3 (46.8–56.7) |
| Overview, median (range), ms | 48.7 (46.5–77.7) | 49.1 (46.7–80.2) |
| Dock to Settings, single sample | 29.6 ms | 33.8 ms |
| Launchpad to Browser page, single sample | 4.17 s | 3.97 s |
| Idle / pointer, vCPU s per 3 s | 0.03 / 0.05 | 0.02 / 0.06 |
| Workspaces / overview, vCPU s per 3 s | 0.68 / 0.66 | 0.67 / 0.67 |

Motion medians differed by at most 1.3 ms and all ranges overlapped.
The single startup samples cannot establish a trend. Both `frames`
samples reported 128 scene observations with p50/p95/p99 of 1/2/2 ticks.
Installed heap use rose by 21,528 bytes at each observation: 101,064,968
→ 101,086,496 at the desktop and 103,236,144 → 103,257,672 after motion.
See the [pixel comparison](visual-overhaul-progress.md#pulsar-kernel-regression-checks).

**Installed foreground jobs.** Four KVM `host` vCPUs, 2 GiB, two cold
boots per kernel reversing order in the second pair. Ran each command
seven times per boot. `p11-pool/launch-{baseline,current}{0,1}/4/`
contains the timings and serial results. Each boot launched 35 distinct
PIDs, with seven SDK grant checks and seven `TEST` results. Time runs
from the Enter command to the next serial prompt, excluding typing and
including virtual input, console output, execution, exit and polling
at 1 ms intervals.

| 14 samples per command per side | Before median (range), ms | `p11-pool` median (range), ms |
|---|---:|---:|
| `run sample` | 17.0165 (16.180–17.362) | 1.7645 (1.548–2.981) |
| `run echo test \| upper \| upper \| upper` | 21.444 (21.006–22.541) | 4.017 (3.758–5.136) |

The measured command times fell by 89.6% and 81.3%. These figures
include the [console correction](#visible-file-previews). They cannot
be used as estimates of the cost of creating a process in isolation.

`p11-pool/launch-trace.py` repeated each command in its own boot after
a warm-up. Between Enter and the prompt, the reference issued 7,680
VGA reads and 7,920 writes for `sample`, or 7,680 reads and 7,848 writes
for the pipeline. Both current traces had **zero** VGA accesses. Each
side read two 512-byte sectors per launch, without writes or flushes.
Reconstructed the serial stream from COM1 writes and checked the IDE
data words between launch records. No VGA accesses occurred between
the first and last PID records. The [four screenshots](visual-overhaul-progress.md#pulsar-kernel-regression-checks)
matched in pairs. See `launch-trace.log` and `launch-trace/*/*/observed.json`.

#### Installed process setup

[DONE] `p11-pool/stages.py` split the four-stage command at existing
COM1 markers, without changing either kernel. Three alternating pairs
of four-vCPU KVM boots ran one warm-up and seven measured commands each.
Every boot produced 32 distinct PIDs and eight correct `TEST` results.
Each current boot reached a peak batch of four, restored its free-frame
count and reported zero live leases and stalls. Each measured command
read 4,096 bytes in eight reads, without writes or flushes.

| Serial interval | Samples per side | Before median, µs | `p11-pool` median, µs |
|---|---:|---:|---:|
| End of one PID line to start of the next | 63 | 1,416.40 | 355.39 |
| End of fourth PID line to first byte of `TEST` | 21 | 251.18 | 230.34 |
| End of `TEST` line to first byte of prompt | 21 | 7,197.03 | 14.89 |

`stages/measurements.json` retains the read boundaries, byte offsets
and serial text. Used the midpoint of the possible interval between two
byte arrivals. Even the widest bounds separated the setup samples:
the shortest baseline lower bound was 1,101.93 µs and the longest
current upper bound was 633.93 µs. The execution-to-output ranges
overlapped. The setup gap includes finishing the prior stage's I/O
object, forming the pipe, checking package state, loading the next
`upper` ELF, preparing its address space and assigning a PID. It
excludes typing, first-stage setup and printing the PID lines.

[DONE] A separate `launch-trace.py --exits` boot per side correlated
QEMU `kvm_run_exit` events with ATA commands, data words and COM1.
Both guests read the two package headers (LBAs 2049 and 3970) before
each PID line. Reassembled all eight sectors per guest and matched
them to the respective disk images. For the same 2,048 words, the
baseline took **2,048 KVM I/O exits** at the data port; `rep insw`
took **eight**, each returning 256 words. The baseline also recorded
1,920 MMIO exits before the first launch and 1,920 between the output
and prompt; the current trace recorded zero. See `launch-exits.log`
and `launch-exits/{baseline,current}/four/trace`. These counts explain
why both setup and console time can fall with identical disk traffic.
They do not assign a duration to a single exit or isolate PID allocation.

#### Earlier measurements

The initial comparisons, isolated recheck, and historical TCG and desktop
tables below used `p11-verify/`. Other qualification work ran alongside
the initial series.

#### Alternating KVM comparison

BIOS, KVM `host`, 2 GiB. `tools/bench_kernel.py --compare-kvm` builds each
freestanding workload once, alternates kernel order and starts seven cold
VMs per kernel per case. The profile test copies the same formatted v5
fixture for each boot. It measures the granted file path including broker
and disk work, **not** ext4 throughput. Values are median guest TSC deltas,
four vCPUs except where marked. See `kvm-{bench,mixed,messages}/<cpus>/measurements.json`
for hashes and individual trials.

| Workload | Before | `p11-verify` | Change |
|---|---:|---:|---:|
| 8,192 scalar ABI queries | 3,177,272 | 2,090,116 | −34.2% |
| 128 thread spawn / exit / join cycles | 873,086 | 878,116 | +0.6% |
| Reserve 2,048 pages | 3,462,744 | 20,742 | −99.4% |
| Read and write each page once | 3,244,776 | 5,446,214 | +67.85% |
| Discard, verify zeroes, unmap | 2,168,278 | 1,715,440 | −20.9% |
| **Entire 8 MiB mapping lifecycle** | **9,079,444** | **7,318,786** | **−19.4%** |
| Two workers, 4,096 voluntary yields including spawn/join | 3,809,308 | 4,974,072 | +30.6% |
| Eight 4 KiB profile replacements | 903,733,858 | 1,092,959,396 | +20.9% |
| 32 checked 4 KiB profile reads | 346,008,433 | 42,837,258 | −87.6% |
| 25 delivered PIT intervals | 671,968,326 | 672,031,130 | +0.01% |
| 2,048 checked 128-byte pipe write/read pairs | 3,211,022 | 2,868,556 | −10.7% |
| 1,024 eight-byte messages, 1 CPU | 77,135,872 | 6,160,384 | −92.0% |
| 1,024 eight-byte messages, 4 CPUs | 82,575,360 | 38,010,880 | −54.0% |

The lifecycle total is the median of each trial's sum. Demand paging
transfers clearing and translation work to first access. The first-touch
probe includes the read/write loop and clustered faults; it is not a
per-fault latency. The PIT test checks delivery cadence, not ISR duration.
The profile write regression at this checkpoint prompted the ATA recheck.
The two-thread handoff now includes eligibility, residency and extended
state handling. A yield request need not force a different thread to run.
Message timing is rounded down to 65,536 TSC units for transmission through
two exit statuses. On this tiny workload dispatching to an AP still costs
more than executing both services on one CPU. Median cold VM start to shell
including the standard workload went from 2.606 to 2.906 s (100 ms polling).

#### Isolated KVM recheck

The initial launch and storage samples were variable. Repeated the mixed
workload with no competing test VM, restricting QEMU and the harness to one
logical CPU on each of six performance cores (`taskset -c 0,2,4,6,8,10`).
Same two kernels, 4 vCPUs, 2 GiB, seven alternating cold starts per case.
See `mixed-isolated/4/measurements.json`. Both the yield and v5 write
regressions persisted. The isolated write samples ranged from 782–799
million before and 812–858 million TSC units after. The combined read/write
workload improved because it contains four times as many reads as writes.

| Median TSC delta | Before | `p11-verify` | Change |
|---|---:|---:|---:|
| 4,096 yields | 2,439,018 | 3,557,062 | +45.8% |
| Eight v5 profile writes | 789,040,550 | 833,615,422 | +5.65% |
| 32 v5 profile reads | 222,470,336 | 30,276,310 | −86.4% |
| Writes plus reads, median of trial sums | 1,010,346,466 | 864,650,832 | −14.4% |
| 25 PIT intervals | 671,965,128 | 672,016,102 | +0.01% |
| 2,048 pipe pairs | 2,223,206 | 2,102,202 | −5.4% |

#### After ATA tuning

[DONE] `p11-io/kvm-{bench,mixed,messages}/4/measurements.json` and
`p11-io/checkpoint.log`. Seven alternating pairs per workload under the
[isolated conditions](#isolated-kvm-recheck) above. Each row compares
only that run's baseline and candidate. The first-access loop and
voluntary yields still cost more. The v5 write slowdown did not recur.
The standard workload reached the prompt in 2.204 → 2.305 s (100 ms
polling). Static size with BSS was 149,366,074 bytes native and
193,783,740 bytes installed.

| Median guest TSC delta | Before | `p11-io` | Change |
|---|---:|---:|---:|
| 8,192 scalar calls | 2,534,000 | 1,712,904 | −32.4% |
| 128 thread spawn / exit / join cycles | 704,282 | 632,270 | −10.2% |
| Reserve 2,048 pages | 3,022,486 | 17,218 | −99.4% |
| First read and write | 2,506,360 | 4,551,492 | +81.6% |
| Discard, read zeroes, unmap | 1,639,856 | 1,281,222 | −21.9% |
| Entire mapping lifecycle | 7,131,986 | 5,756,356 | −19.3% |
| 4,096 voluntary yields | 2,670,706 | 3,454,656 | +29.4% |
| Eight v5 profile writes | 778,005,924 | 676,342,342 | −13.1% |
| 32 v5 profile reads | 219,127,314 | 29,225,686 | −86.7% |
| Writes plus reads, median of trial sums | 997,133,238 | 705,568,028 | −29.2% |
| 25 PIT intervals | 671,954,262 | 672,056,050 | +0.02% |
| 2,048 pipe pairs | 2,382,772 | 2,091,950 | −12.2% |
| 1,024 eight-byte messages | 58,392,576 | 22,675,456 | −61.2% |

#### Timer-driven service shares

[DONE] `p11-io/residency.{c,py}` ran the same CPL3 program on both
kernels, three alternating cold-boot pairs under the same four-vCPU
KVM conditions. Neither worker yielded or slept during observation.
Each of 180 PIT epochs had exactly one reporter. The original kernel
returned `-38` for weight selection and split the epochs 90/90 in all
three boots. With weights 1024 and 2048 the split was 61/119, 61/119,
60/120. The longest gaps were three and one epochs respectively.

The program also bracketed the last old and first new ABI tick values
with ordered TSC reads in a single runnable thread. `boundaries/measurements.json`
contains 288 edges per kernel. Median (p95) was 8,340 (13,590) → 6,042
(9,444) TSC units. Two calls earlier in the same epoch took 724 (780) →
604 (652). This measures user-visible interruption including syscall
overhead, not isolated ISR duration. The pilot in `residency/` used a
control overlapping the last call, which could itself span the IRQ;
use `boundaries/` for the non-overlapping controls.

#### Installed ext4 transactions

Unlike the v5 microbenchmark, this uses the installed ATA driver and
the authenticated account's ext4/JBD2 volume. Compare two private copies
of one enrolled 192 MiB QA disk, changing only `::system.bin` in the
second ESP. Check the system root, compare the initial 16 MiB profile
fingerprints, authenticate, read the old file, replace it seven times
with nine-byte strings and read back each new value. Run `fscheck /`,
log out and check the stopped profile with `e2fsck -fn` and `debugfs`.
Each pair is repeated in reverse order under the [isolated KVM
conditions](#isolated-kvm-recheck), giving 14 samples per command per
kernel. Timing starts at Enter and ends at the serial prompt. It includes
input delivery and shell work, excluding typing and QMP counter reads.

| Experiment, median ms | Reference | Candidate | Change |
|---|---:|---:|---:|
| Before overhaul → `p11-verify` (`rep outsw`) | 118.709 | 149.757 | +26.2% |
| `p11-verify` → scalar `outw` only (`p11-pio/word`) | 152.366 | 133.122 | −12.6% |
| Before overhaul → PIIX3 `outl` pilot (`p11-media`) | 120.368 | 100.000 | −16.9% |
| Before overhaul → `p11-io` | 117.944 | 97.566 | −17.3% |
| Before overhaul → **`p11-pool` installed kernel** | **122.322** | **91.968** | **−24.8%** |

All five comparisons passed. Every replacement issued 112 writes
(57,344 bytes) and five flushes; the warm `cat` issued no disk I/O.
In the first comparison QMP recorded 41.49 versus 41.38 ms median total
flush time. Keeping the same barriers and changing the port writes
recovered the regression. The first three directories retain the trial
copies, serial logs, offline checks and `installed-io-checked/pooled.json`.
The pilot preceded the separation of boot probing from shell PCI rescans.
See the [width selection decision](../DECISIONS.md#pulsar-kernel-select-ata-write-width-from-the-host-controller).

`p11-io/io.log` and `p11-io/ext4/4/measurements.json`: both boot orders
favored the installed kernel. Per-boot replacement medians were 117.961
and 117.927 ms before, 97.047 and 98.364 ms after. The combined flush
time per replacement was 41.17 → 41.37 ms (median). The ranges for
the entire command were 116.881–122.714 ms and 94.957–101.479 ms.
Warm `cat` took **15.202 → 17.361 ms** (+14.2%). Both sides had zero
reads, writes or flushes for this command, so the extra time was outside
the disk. The four `*/check.log` files and extracted `alice.ext4` volumes
preserve the offline checks; the harness discards the temporary disk copies.

`p11-pool/io.log` and `p11-pool/ext4/4/measurements.json`: the matched
profile SHA-256 was `2a582e675974ae9894bf936c49157ed30e2262efc7b124cdd5ac80229f17951e`.
The per-boot replacement medians were 121.269 and 123.722 ms before,
91.016 and 92.168 ms after. Ranges were 115.361–126.267 and
88.821–97.042 ms. Median summed QMP flush times were 41.53 → 41.34 ms,
and summed write times 14.15 → 11.12 ms. Those counters cover device
work, not all the guest command time. All 28 values read back correctly;
all four volumes passed the guest and offline checks. The warm `cat`
median dropped from **14.5235 to 0.9475 ms** (−93.5%), with no device
reads, writes or flushes on either side. Its ranges were 14.338–15.109
and 0.672–1.010 ms. The result is a shell improvement, not a disk speed.

#### Visible file previews

The warm command in `p11-io` exposed two console bugs. On a framebuffer
boot each scroll still copied invisible VGA cells, while `cat` sent the
file bytes only to serial. `p11-io/mmio-io/counts.json` recorded 7,680
reads and 7,838 writes to `vga-lowmem` in a single warm `cat private`.
The [console change](../DECISIONS.md#pulsar-kernel-select-one-visible-console-at-boot)
selects the visible sink once and releases the mount lock before printing.

[DONE] `p11-pool/mmio/counts.json` recorded **zero** VGA operations, 22
COM1 reads and 22 writes. Disk counters were identical before and after.
The two `protected` results in Terminal matched pixel for pixel.
`preview.log` covered empty, directory and absent inputs, control-byte
sanitization, two exact 64 KiB clips, scrollback, subsequent save/read,
clean logout and offline checks on the modified copy. The initial QA
disk digest was unchanged. See [rendered evidence](visual-overhaul-progress.md#pulsar-kernel-regression-checks).

#### TCG scaling

BIOS `max`, multi-thread TCG, 2 GiB, **one sample per size**. Times include
the standard workload. Idle and pointer motion are total host vCPU-thread
seconds over three wall seconds, excluding the QEMU main loop. See
`baseline/{bench,bench-scale}/` and `p11-verify/bench/`.

| Requested | Online before → `p11-verify` | Shell seconds | Idle vCPU s | Motion vCPU s |
|---:|---:|---:|---:|---:|
| 1 | 1 → 1 | 2.005 → 2.205 | 0.24 → 0.28 | 0.25 → 0.28 |
| 2 | 2 → 2 | 2.307 → 2.206 | 0.24 → 0.23 | 0.28 → 0.27 |
| 4 | 4 → 4 | 2.205 → 2.305 | 0.23 → 0.28 | 0.24 → 0.28 |
| 8 | 8 → 8 | 2.506 → 2.506 | 0.23 → 0.28 | 0.26 → 0.30 |
| 16 | 8 → 16 | 4.408 → 2.706 | 20.65 → 0.29 | 20.56 → 0.31 |
| 32 | 8 → 32 | 10.223 → 3.107 | 47.65 → 0.26 | 48.51 → 0.29 |

Most of the large-guest baseline cost came from vCPU threads beyond the
old eight-CPU limit. These now enter the kernel and park. This is not a
32-way throughput speedup. At four CPUs TCG scalar queries changed from
9,532,470 to 3,018,960, spawn/join from 6,327,908 to 10,588,242 and the
mapping lifecycle from 13,179,966 to 11,018,030. Yields changed from
22,744,520 to 24,183,608, pipe pairs from 21,648,466 to 12,032,658.
Message floors at 1/4 CPUs changed from 65,994,752 / 65,273,856 to
59,965,440 / 112,263,168. The four-CPU TCG message result regressed,
unlike KVM. Other raw runs are under `mixed*` (1/2/4/8) and `messages`.

Heap usage at the standard shell sample was 100,927,104 bytes on both
kernels, out of 128 MiB (installed kernels reserve 160 MiB). GNU `size -B`
including BSS increased from 143,195,089 to 149,365,402 bytes for `native-run`
and 187,571,566 to 193,783,076 bytes for installed systems. Static tables
and per-CPU stacks are separate from physical allocator metadata. At 2 GiB
`bench/4/serial` reports 357 metadata pages and 484,156 managed frames.
At 6 GiB `firmware/32/serial` reports 1,120 metadata pages, 1,517,960
managed frames and no omitted usable pages.

#### Installed desktop

Compared private snapshots of `target/network/evidence/bios13/blank.img`
and the same disk with `p11-verify/pair/system.bin`. `tools/test_pulsar.py`
uses one TCG `max` CPU, 1 GiB and guest framebuffer readback. Eleven
samples per motion from command to changed pixels away from the pointer
and clock, in milliseconds; the two launch observations are single samples.
See `p11-verify/{before-,}{latency,browser,performance}.log`.

| Observation | Before | `p11-verify` |
|---|---:|---:|
| Window move median | 21.4 ms | 20.1 ms |
| Resize median | 22.9 ms | 22.0 ms |
| Workspace median | 53.6 ms | 49.7 ms |
| Overview median | 61.0 ms | 50.1 ms |
| Settings via panel | 40.8 ms | 36.2 ms |
| Launchpad to Browser page | 6.77 s | 6.55 s |
| Idle / pointer, vCPU s per 3 s | 0.01 / 0.06 | 0.02 / 0.07 |
| Workspaces / overview, vCPU s per 3 s | 0.69 / 0.72 | 0.63 / 0.71 |

Earlier unpaired Browser observations were 4.38 s at baseline and 5.68 s
at `p11-record`; do not infer a consistent launch improvement from the
later pair. The initial four-vCPU installed KVM comparison (`before-launch`
and `launch`) measured seven Enter-to-prompt samples per command. Median
`run sample` went from 24.118 to 57.392 ms and `run echo test | upper |
upper | upper` from 28.232 to 30.839 ms. This includes virtual keyboard,
process creation, execution, broker, exit and prompt. The current single
stage samples ranged from 26.214 to 70.092 ms.

Repeated `tools/bench_kernel.py DISK WORK --launch --cpus 4` under the
[isolated host conditions](#isolated-kvm-recheck), alternating which kernel
ran first in three pairs of cold boots. Each boot ran each command seven
times. `launch-isolated/pooled.json` contains all 21 observations per
command and kernel. The large single-stage delay did not recur; a smaller
slowdown persisted in each pair. The four-stage command improved in each
pair. This measures a short interactive job, not sustained CPU throughput.

| Enter to prompt | Before median (range), ms | `p11-verify` median (range), ms | Change |
|---|---:|---:|---:|
| One process | 17.328 (16.471–23.430) | 18.202 (17.124–19.075) | +5.0% |
| Four-process pipeline | 22.027 (20.923–29.843) | 20.310 (19.340–23.501) | −7.8% |

### Kernel continuation

Use the [source map](wiki/Kernel.md), [ownership rules](../INTERFACES.md#lock-order-and-memory-ownership),
[entry and paging decisions](../DECISIONS.md#pulsar-kernel-transfer-stopped-contexts-not-live-borrows)
and [ABI v1 tables](native-app-abi.md). Relative to the 660-file working
snapshot, 109 existing files changed, 33 were added and none were removed.
`p11-pool/changes.tsv` lists the paths and before/after hashes. The 142
paths include 77 under `kernel/`, 27 under `tools/`, three under
`filesystem/voryael-fs/`, `userland/include/voryael.h`, the Live build
script, ISO manifest and documentation. The four tracked assembly objects
match the baseline and index.

The local `baseline/` and `p11-pool/` directories each contain an
`inputs.tar` and a `tree.sha256`. The latter checkpoint captures all 693
project files, including uncommitted inputs and the final documentation.
The [source bundles on the ISOs](filesystem-overhaul-progress.md#pulsar-kernel-media)
contain the smaller build input set plus crate archives. `finalize.log`
records the checks of both snapshots, the packaged inputs, local Markdown
links and whitespace. `evidence.sha256` covers the local `p11-pool/`
records, excluding build trees `dev-build/` and `source-check/`, plus
the baseline and selected comparison fixtures. To verify the checkpoint
from the repository root before making more edits:

```sh
sha256sum --quiet --check target/kernel-overhaul/p11-pool/tree.sha256
sha256sum --quiet --check target/kernel-overhaul/p11-pool/evidence.sha256
sha256sum --check voryael-v0.7.0-pulsar-SHA256SUMS
```

The source audit under `kernel/src` went from 105 Rust files and 42,665
lines to 123 files and 46,096 lines, with 423 `unsafe` tokens and 382 `.lock()` sites.
These counts include comments; they indicate review scope, not a proof of
safety. Kernel changes added no external dependency. The existing network,
desktop, filesystem and OOBE licenses remain in `LICENSES/`.

Use the ELF matching the fatal record's GNU build ID when symbolizing a
kernel address. The boot media [payload hashes](filesystem-overhaul-progress.md#pulsar-kernel-media)
identify the exact binaries.

| Checkpoint and path | GNU build ID |
|---|---|
| `p11-pool/native.bin` / `live.bin` | `f341f262a513e7b22b8b0ba8c314f1906259f4bb` |
| `p11-pool/pair/kernel.bin` | `6ce18a46892af930f77fba8c2b98fc3cb514ac55` |
| `p11-pool/pair/system.bin` | `0512f771b7b1ea5dadf99e5c85d926288d637349` |
| `p11-console/native.bin` / `live.bin` | `2372b739b35d3badf0af2a44af8870886db0ab38` |
| `p11-console/pair/kernel.bin` | `acfd8f37d41f027c7f84b606c741b0058ed3169b` |
| `p11-console/pair/system.bin` | `265b70a638fd4da038cafab131b9400746b0ae9f` |
| `p11-io/native.bin` / `live.bin` | `394f4b4db61f0f16e7ffe5a4779e8e50bf774bff` |
| `p11-io/pair/kernel.bin` | `6f2aa41a47e1ffc1447fa3dc6c33256726aad656` |
| `p11-io/pair/system.bin` | `05064ac962d1f304ba7078cb33ae048643ad6856` |
| `p11-verify/native.bin` / `live.bin` | `f46f78f7d44e140d644442446fe651c19fb2461b` |
| `p11-verify/pair/kernel.bin` | `729ffc690f412023c2115ae56a871a4b38a1f238` |
| `p11-verify/pair/system.bin` | `8e9d096449debd0d714e87e64c0788a0ba16499a` |

From the repository root with the documented build prerequisites, set
`LIMINE_DIR` to the installed firmware directory. Use a fresh checkpoint
directory, and serialize release links that change Cargo features: separate
assembly directories still share the release static library.

```sh
cargo build --workspace --locked
cargo test --workspace --locked
cargo test --locked -p voryael-fs --test fat_recovery every_fat_write_and_barrier_preserves_a_complete_generation -- --ignored
w=target/kernel-overhaul/next
python3 -Bu tools/check_kernel.py "$w" --pvh --platform --iommu --hardware
python3 -Bu tools/test_native_run.py
python3 -Bu tools/test_zenith_app.py
python3 -Bu tools/bench_kernel.py "$w/native.bin" "$w/bench" --cpus 1 2 4 8 16 32
python3 -Bu tools/bench_kernel.py "$w/native.bin" "$w/mixed" --mixed --cpus 1 2 4 8
python3 -Bu tools/bench_kernel.py "$w/native.bin" "$w/messages" --messages --cpus 1 4
base=target/kernel-overhaul/baseline/native.bin
python3 -Bu tools/bench_kernel.py "$w/native.bin" "$w/kvm-bench" --compare-kvm "$base" --cpus 4
python3 -Bu tools/bench_kernel.py "$w/native.bin" "$w/kvm-mixed" --compare-kvm "$base" --mixed --cpus 4
python3 -Bu tools/bench_kernel.py "$w/native.bin" "$w/kvm-messages" --compare-kvm "$base" --messages --cpus 1 4
python3 -Bu tools/bench_kernel.py "$w/native.bin" "$w/timing" --compare-kvm "$base" --timing --trials 3 --cpus 4
# Two disposable, matching enrolled test_installer disks, differing only in kernel:
python3 -Bu tools/bench_kernel.py "$current_disk" "$w/ext4" --installed-io --compare-kvm "$baseline_disk" --trials 2 --cpus 4
```

| Boundary | Current contract and follow-up |
|---|---|
| CPU scheduling | [PARTIAL] At most 32 online CPUs and four simultaneous scoped actors. Independent roots can run in parallel. One thread runs per shared root. Before relaxing that rule, move the BSP-owned group, fault and grant state behind address-space ownership and add concurrent TLB/revocation tests. APs park with timers masked; the BSP still services the 100 Hz ABI and input. |
| Processes and IPC | [PARTIAL] 32 native or 16 compatibility threads per group. Paired-service fork shares private memory via copy-on-write; no device, file, endpoint or DMA grant inheritance. Installed launch, native v1 and the isolated ELF subset have different rights. No general POSIX `fork`/`exec`, general signal job control or arbitrary handle transfer. |
| Memory and I/O | [PARTIAL] No general file-backed demand paging, swap or compaction. Contiguous 64 KiB runs can fail under fragmentation. Eight profile tickets, BSP progress, two NVMe read slots and synchronous writes/barriers. Use the [full-entry and sparse probes](#first-touch-and-handoff-costs) alongside the dense workload when tuning costs. Preserve state, fault isolation, reserve and barrier ordering. |
| Boot and deployment | [BUG] Keep KVM/OVMF optical VirtIO-SCSI separate from native controller tests. Retain the slow ATA and placement-sensitive NVMe fixtures and check firmware progress before attributing delays to the kernel. [TODO] Qualify a bootable link from the separately compiled freestanding Cargo variants. |
| Platform | [UNTESTED] Physical SMP, IOMMU, peripherals, power, thermal and radio operation. [TODO] AMD remapping, broader Intel topologies, live battery state and suspend/resume. The VM crash journal requires host provisioning and is not a power-loss guarantee. |

## Stage: Pulsar native networking

**Voryael v0.7.0 — Pulsar**, 2026-12-20, local `overhaul/rebirth`.
See [compatibility, operation and reproduction](wifi.md), [RustOS revision
and license](../LICENSES/RustOS.md), [credential and stream contracts](../INTERFACES.md),
[desktop evidence](visual-overhaul-progress.md#pulsar-network-controls) and
[installer hashes](filesystem-overhaul-progress.md#native-networking-installer).
Logs below are under `target/network/evidence/`. Numbers identify development
iterations, not versions of the OS.

### Implementation

- [DONE] Adapted RustOS Ethernet initialization, split queue transport and
  interface management to Voryael PCI, supervisor MMIO, contiguous kernel
  DMA, BSP servicing and smoltcp 0.12. Per-NIC IPv4/DHCP, DNS generations,
  priority, link-local IPv6, byte counters and drop reporting. Application
  streams stay with the selected interface after SYN. Address loss closes
  stale sockets and invalidates resolver handles.
- [PARTIAL] Ported RustOS `wlan`, Gen3 firmware parsing and MVM station
  driver. The offline API 72 images are checked before embedding. New
  Voryael control, time, entropy, reset and recovery paths replace the
  upstream platform. Check MAC/RF, firmware layouts, ALIVE, SKU/PNVM,
  NVM and regulatory channels before registering a NIC. Check the v2
  association-session notification before transmitting authentication.
  Corrected RX band decoding, DMA buffer size, hardware queue ownership,
  replay and A-MSDU handling and non-power-of-two reorder wrap.
  Iteration 12 normalizes a binary zero world domain, rejects unexpected
  RX queue IDs and malformed RSN/RSNXE and HE lengths, and restricts
  6 GHz joins to matching VLP HE operation, SAE H2E and required PMF.
  Iteration 13 selects the v2 SoC timing fields by PCI platform and
  constrains RX chain counts and management TX antenna selection to
  usable antennas. It fixes one-based Intel split A-MSDU indexing,
  binds continuations to the same sequence, separates management replay
  state, accounts for HT Control in LLC parsing and rejects a malformed
  aggregate before handing any subframe to the stack.
- [DONE] New private encrypted profile store, masked prompts and optional
  installer transfer. The guest account and installer kernels omit the
  developer echo service. Browser retains the native network grant and
  certificate checks. The larger kernel required a 24 MiB signed review
  image; smaller legacy media remain valid. See [updater](updater.md).

### Verification

| Evidence | Result |
|---|---|
| `build14.log`, `test14.log`, `fat-recovery8.log` | [DONE] Locked workspace build and 172 tests, 0 failed, 1 ignored. Separate opt-in FAT recovery test passed. The 63 `wlan` tests include the three real runtime tables, PNVM identification, malformed responses, PCI timing, single-chain operation, open, WPA2, SAE, 6 GHz restrictions, replay and profile authentication. |
| `bare-installer14.log`, `bare-installed14.log` | [DONE] Both `x86_64-unknown-none` builds with ext4 qualification passed using the matched Rust 1.100.1 sysroot. Fixed LLVM errors in iteration 13's separate compile checks by selecting portable RustCrypto implementations in the [target configuration](wiki/Build-System.md#cargo-workspace) and `wlan` manifest. |
| `policy13.log`, `policy13/nic.pcap` | [DONE] VirtIO packet capture held only the 24-byte header at login. Second account acquired a lease and pinged the gateway; down, priority, DHCP and static changes were refused. Owner observed a DNS timeout, link loss during another query, route invalidation, then DHCP recovery and a fresh external A record. Reproduce with `tools/test_network_policy.py`. |
| `bios13.log`, `uefi13.log`, `esp13.log` | [DONE] Fresh offline installations of the shared 13/14 payload passed disk enrollment, ext4 and account checks, applications and UEFI safe graphics. Both ESP readbacks matched `pair14/system.bin`. [BUG] Iteration 12 needed a disk-only OVMF retry after a pre-banner timeout; iteration 13 passed on the first attempt. See the [installation record](filesystem-overhaul-progress.md#native-networking-installer) for timings and hashes. |
| `fixture13.log`, `kvm13.log`, `intel11.log` | [DONE] VirtIO-Net, 82540EM and 82574L on the extracted installed kernel; 82544GC and 82545EM on iteration 11. All passed KVM DHCP, ICMP and link down/up. Fixed missing `8086:100c`. VirtIO also exercised static IPv4, DHCP restore, external A lookup, absent radio and Settings. |
| `panel13.log`, `panel13/` | [DONE] Dock indicator → Control Center → connection tile → Settings. Assigned `10.0.2.17/24`, priority 92, checked with `net list` and ping, switched back to DHCP, unplugged and restored the virtual cable. Verified address, gateway, DNS and notifications on the framebuffer. |
| `bridge10.log`, `bridge13.log` | [DONE] The first isolated TAP test reproduced an E1000e IPv6 failure (0 replies). Programmed the Intel multicast table for all-nodes and the EUI-64 solicited-node address. On the fixed kernel the host received all 18 IPv4/IPv6 replies, all three guests reached the host and all six directed guest pairs passed IPv4 ping. No physical network was attached to the bridge. |
| `isolated9.log`, `failover13.log` | [DONE] Two guests without a router or DHCP, static addressing, bidirectional ping and one-hop UDP traceroute. Invalid off-link gateway refused without losing connectivity. Dual NICs: VirtIO preferred, E1000 fallback, lease recovery, priority override and both directly attached subnets reachable. |
| `browser-failover13.log`, `browser-failover13/` | [DONE] Interrupted an installed Browser HTTP request on VirtIO. Captures on both virtual cables and framebuffer checks verified the next request over E1000e and another over VirtIO after DHCP recovery. Reproduce with `tools/test_browser_failover.py`. |
| `variants/`, `tcg/`, `intel9.log` | [DONE] Earlier VirtIO transitional and non-transitional devices and E1000e TCG; VMXNET3 refusal without registration. Separate GNOME Boxes bundled QEMU/KVM VirtIO check. [UNTESTED] Front ends, VirtualBox and VMware. |
| `web13.log`, `tls13.log`, `tls11.log`, `tls12.log` | [DONE] External `example.com` over HTTP and HTTPS in native Servo on all three primary NICs. Controlled tests on VirtIO (13), E1000e (11) and E1000 (12) accepted the granted CA and rejected unknown issuer, hostname mismatch and expiry before sending HTTP requests. These used separate `native-run` kernels. |
| `deployed13-{virtio-net-pci,e1000,e1000e}.log` and corresponding directories | [DONE] Booted three snapshots of the fresh offline SeaBIOS install. After login each acquired DHCP, pinged the gateway, resolved `example.com` and rendered the external HTTPS page via the system console. Captured guest UTC, resolver results, NAT traffic and rendered frames. No test CA. Some non-Latin glyphs were missing. |
| `pkg1.log`, `update-stage2.log` | [DONE] Local HTTP fixture → Browser binary save → signature verification, commit, readback, replay refusal. Separate verified HTTPS system staging, interrupted download, offline staging, approval, key rotation, ext4 package sets, interrupted writes, rollback and data retention. No production service or signing root provisioned. |
| `profiles13.log`, `profiles13/enrollment/` | [DONE] Independent OpenSSL/libsodium `VWT1` input on a disposable installed disk, wrong passphrase rejection, Ethernet opt-out, reseal for owner, disk readback, login and forget. This tests the import boundary without RF. |
| `setup14.log`, `setup-ovmf14.log` | [DONE] Final ISO booted on SeaBIOS with VirtIO and OVMF with E1000e. Both acquired DHCP before Network and disconnected for offline continuation. SeaBIOS also verified absent-radio diagnostics, masked password, serial redaction and cancellation. |
| `relink14.log`, `installer14.log`, `checksums14.log`, `archive-build14.log` | [DONE] Identical Limine kernels and template to iteration 13; refreshed source ZIP. GPT, ESP, sources, firmware and both archive locations passed inspection. From the extracted ZIP, all 19 test module imports, offline `wlan` tests and both freestanding builds passed using the host's Cargo cache. |

### Measurements

`throughput8.log`: QEMU/KVM user NAT, loopback forwards to an isolated
`native-run` QA kernel, random 4 MiB TCP stream echoed concurrently and
checked by SHA-256. One 1,200-byte UDP round trip and a two-second idle
sample of the vCPU thread per model. The first implementation delivered
about 0.13 MiB/s each way. Service now budgets 48 ingress packets and up
to 12 additional ready egress passes per interface, stopping on no progress.

| Model | TCP MiB/s each way | UDP round trip ms | Idle vCPU seconds per 2 s |
|---|---:|---:|---:|
| VirtIO-Net | 1.509 | 15.46 | 0.17 |
| E1000 | 1.508 | 18.96 | 0.15 |
| E1000e | 1.508 | 14.42 | 0.16 |

On the three concurrently booted installed snapshots, the first matching
English paragraph of the external HTTPS page appeared 3.54, 3.74 and 3.73 s
after the console reported `Opened in Browser` for VirtIO-Net, E1000 and
E1000e respectively. These are individual samples, including Browser startup
and screenshot capture, with DNS already queried from the console.

These are local observations, not link rates or wireless throughput.
Installed kernels expose no test echo listeners.

### Hardware boundary

[DONE] `platform13.log`, `host-radio13.log`, `host-selection13.log`:
the host's read-only inventory reports a 16 KiB BAR, MAC revision `0x370`
and RF `0x2010d000`. The Voryael `wlan` selector accepted these inputs,
parsed SO/GF API 72 and emitted SoC flags 10, latency 12000. The Linux
host runs API 89. No hardware commands were issued by this selector test.

[BLOCKED] The Dell Precision 5570 AX211 `8086:51f0`, subsystem `8086:4090`,
is the host uplink. No assignable VFIO node was available. No host device
was detached. [UNTESTED] Firmware execution, regulatory behavior, radio
scan, AP authentication, key installation, RF traffic, power saving,
wireless recovery and installer export from a live association. Follow
the [physical acceptance sequence](wifi.md#reproduction) on a dedicated
boot. Qualify AX210 and SO/HR AX201 separately. OS sleep/resume, other
Intel generations and a VMXNET3 driver remain open.

## Stage: Pulsar native dock

[DONE] Native Noctalia model, four-edge layout, Launcher pin sharing,
Explorer groups, adaptive materials and dock settings. See [source
mapping](../LICENSES/desktop-review.md), [ZP9](desktop-style.md#dock-record)
and [QEMU evidence and limitations](visual-overhaul-progress.md#pulsar-native-dock).

## Stage: Advanced Afterglow

[PARTIAL] See the [desktop log](visual-overhaul-progress.md#advanced-afterglow--pulsar-working-tree)
for the installed QEMU baseline, native design changes, repeat measurements
and installer qualification. The [desktop guide](desktop_manual.md) and
[record contract](desktop-style.md) describe customization and compatibility.

## Stage: Pulsar native installer and first run

[DONE] The standalone installer and the installed first-run screen use
[compiled Chromium OOBE contracts](../installer/slint/README.md).
The prior Slint wizard and host reference project have been removed.
The [verification record](filesystem-overhaul-progress.md#development-installer-iso)
tracks exact artifacts and separates the older 50 GiB capacity tests.
See [input and scaling](visual-overhaul-progress.md#standalone-setup-and-first-run),
[enrollment and recovery](filesystem-overhaul-progress.md#installer-and-recovery-guide)
and [update limits](updater.md#on-disk-and-wire-formats).

[PARTIAL] Storage routes are primary ATA, NVMe namespace 1 and Intel
ICH9 AHCI port 0. Existing partitions are inspected and protected; the
manual control changes private profile sizes on a blank disk. Wi-Fi
association, general partition editing, resuming after interrupted format,
VirtualBox/VMware and physical-device qualification remain open.

## Stage: Pulsar native storage

[WIP] The [filesystem ledger](filesystem-overhaul-progress.md) tracks the
ext4 port, JBD2 crash tests, new Pulsar ext4 installer ISO, update tests and export.
The desktop artifact and checksums below remain the pre-ext4 baseline.

## Stage: Pulsar native desktop

[WIP] See the [current feature matrix, installer and performance record](visual-overhaul-progress.md).
The shell keeps the existing filesystem, account and application contracts.
The installed-system, installer-media and workspace builds passed. Host
tests now total 74. ISO archive override was approved for this build only.
[DONE] QEMU BIOS and OVMF installs passed. The two installed kernels matched
the ISO payload. The [screenshots](visual-overhaul-progress.md#pulsar-screenshots)
and [reproduction steps](visual-overhaul-progress.md#reproduction) cover
the installed UI, safe graphics, motion, gestures and optional presentation.

## Stage: Eclipse native installer

[Phase 10 — source audit, native port, artifacts and verification](eclipse-installer.md).
The following stage records retain the release identity and results of their own builds.

## Stage: installed applications and native SDK

The owner accepted the physical Intel deferral and authorized this stage
on the CPU and verified VirtIO paths. Native `8086:9bc4` blitter readback
and physical AX211 remain open. No version or remote change.

Pre-change baseline (`target/apps-stage/`): `base-build`, `base-test` (61
workspace tests), `base-qemu` (offline install, disk-only boot, authentication,
profile isolation and Servo). `base-installer.iso` and `base-live.iso` retain
the graphics-stage media. See [the applications audit](applications.md).

**Local implementation; owner acceptance pending.** Installed system packages
contain static ELFs. Each launch owns separate user page tables, private
frames, a guard page, PID and quotas. Active jobs, including the terminal's
children, do not borrow the Browser's suspended register frame. Start and
Explorer use the same launch checks as `run`. Version and remote are unchanged.

Gate tooling:

```sh
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
export PATH="$PWD/target/storage-stage/host/usr/bin:$PATH"
python3 tools/package_sdk.py
cargo build --workspace --locked
cargo test --workspace --locked
./build_iso.sh
./build_iso.sh --live
python3 tools/audit_apps.py --links
/usr/bin/python3 tools/test_apps_stage.py target/update-stage/base/blank.img
/usr/bin/python3 tools/test_installer.py voryael.iso --safe-graphics --apps
/usr/bin/python3 tools/test_installer.py voryael.iso --uefi --safe-graphics --apps
/usr/bin/python3 tools/test_installer_media.py voryael.iso
live=voryael-v0.5.0-nebula-x86_64-live.iso
/usr/bin/python3 tools/test_graphics_stage.py "$live"
dbus-run-session -- /usr/bin/python3 tools/test_graphics_stage.py "$live" --hotplug
/usr/bin/python3 tools/test_graphics_stage.py "$live" --rendernode /dev/dri/renderD129
/usr/bin/python3 tools/test_desktop_storage.py "$live"
/usr/bin/python3 tools/test_servo_desktop.py "$live" --memory 1024 --cpus 4
for firmware in bios uefi; do
  /usr/bin/python3 tools/test_update_stage.py target/update-stage/base/blank.img --firmware "$firmware"
done
```

`tools/build_apps.py` uses clean pinned sources, a separate `--locked`
userspace workspace, and a bare-metal Picolibc/Clang final link. On this host
the source inventory has 10,960 paths; all 42 entries of `app-licenses.zip`
passed ZIP integrity checking. System and app ABI versions are independent.
The built installer is `voryael-v0.5.0-nebula-x86_64-installer.iso`
(`5f6f1a79be5b791f1f626840b8c02c5018f68f9e3ca78d33ab128892b3a30fe0`);
the Live fallback is `voryael-v0.5.0-nebula-x86_64-live.iso`
(`7e6ce8554c5ce4d2b551ab0e892ce2a3a3a4aedbfc5b81de89fd16d3e5e1cf81`).
Archive hashes matched the project copies.

* The locked workspace build and all 61 tests passed again.
* The installed gate starts with a **copy** of `0553a4…f0098`; it initializes
  only the blank updater extension and replaces the copy's kernel. It boots
  from disk with no installer, enrolls a disposable package public root in
  the test kernel, and keeps signing keys on the host. A separately built
  C SDK client executes from a signed package, checks its PID and
  denied write/network/launcher calls. A 12,009-byte input crosses two
  independent `upper` processes with 4 KiB backpressure. Profile redirection
  succeeds; writing to the package mount is denied.
* `gate4` verified nonblocking outbound TCP to a selected QEMU-host endpoint
  and denied the alternate port. Terminal read a real key for a foreground
  child; rendered color and a Greek glyph were checked in framebuffer pixels.
  Code saved/reopened UTF-8, switched tabs, found a match and undid an edit.
  Photos rejected truncated/oversized BMPs and produced the expected rotated,
  zoomed pixels. A cursor overlapping a sample pixel in an earlier run was
  identified in the framebuffer; the assertion now samples outside the cursor.
* Lua computed 28, Python 120 and Wasmi 42. A script without system/IO
  bindings, a refused Python import, read-only vs writable document grants,
  a CPU-bound Lua loop, unknown Wasm import, initial memory limit and fuel
  exhaustion were exercised. After failure the authenticated console remained
  usable. Removing/reinstalling a signed SDK package changed its executable
  visibility; removing the Photos system package persisted after reboot.
  The second account could neither see the owner's file nor re-enable Photos.

### Final installed and media evidence

* `target/apps-stage/gate6/guest.img` is the retained, stopped test disk;
  SHA-256 `2c2d4ab7981494a1bd9493b806dc243f917a6ee0a46a98c590a1a6785f2957a9`.
  The signed C package ran at PID 101; the backpressured `upper | upper`
  stages ran at PIDs 108 and 109. An external Rust program compiled against
  the unpacked SDK was refused window access by default, then presented
  the expected pixels and received a key under `--window`. The C network
  example sent an HTTP request, read the response and refused a different
  port. After foreground teardown, the existing Servo process rendered a
  new HTTP page from that endpoint.
* Start launched Terminal; completion and history recall were read back
  from the framebuffer. Explorer opened an account-owned BMP in Photos.
  Code composed and persisted `Ω`; a stale second tab could not replace a
  newly saved document. Wasmi's `doc_byte` returned `-13` with no grant
  and ASCII `84` with the selected document. A further cold boot confirmed
  owner reinstallation of `system:photos`. The transcribed launches and
  rendered frames are alongside the disk (`owner-serial`, `terminal-ansi.png`,
  `code-utf8.png`, `photos-rotated.png`).
* The deterministic kit is `target/apps-stage/voryael-sdk-abi-v1-x86_64.tar.gz`
  (`4663dfcbc394066740170f4925b2b2446c88c01f57ddc693b77b9fd00bde8118`).
  Independent ISO and ESP reads matched the 42-entry app notice archive
  (`79ddaa9fa34a55a3ee37dd4d8c523da023f9ae441e302c0f31bb59d291fca593`).
  The 1,075,200-byte app archive is embedded in the installed ELF on that ESP.
  A separate link-map audit reproduced all nine app ELFs byte-for-byte.
* The unmodified installer passed BIOS and OVMF offline installs, disk-only
  account login/lock/logout, private-profile isolation and safe graphics.
  On both firmware paths the bundled sample ran as each account, and a
  document created in Code from Start survived a reboot into safe graphics
  (`media-apps-bios.log`, `media-apps-uefi.log`).
  USB preferences, refusal of nonblank disks and missing entropy, and
  interruption before account publication passed. On the Live fallback,
  fenced VirtIO 2D, dual scanout, mixed DPI, tiling and firmware restoration
  passed. Desktop storage survived reboot/copy; the unknown disk was unchanged.
  Four-vCPU Servo passed guest HTTP, DOM input, HTML download/reopen, bookmarks
  and cold persistence.
* On a four-vCPU snapshot of the installed apps disk, Photos' rotated and
  zoomed pixels matched on the actual 1280×960 VirtIO scanout; closing it
  returned control to the console (`installed-virtio/photos-virtio.png`).
  The Live image also passed connector hotplug/removal/resize and two
  fenced VirGL clears, each reading back all 16 red pixels. QEMU's DRM
  render-engine counter advanced 18,923,112 ns across that exercise.
* The complete signed updater suite passed again with BIOS and UEFI trial
  boots (`update-bios.log`, `update-uefi.log`): verified HTTPS and interrupted
  transfer, offline stage and owner approval, package key rotation, interrupted
  bank writes and replay refusal. A failed trial left the old system
  bootable; authorized rollback preserved the replay floor, private data
  and Browser.

To inspect the retained apps test disk without writing to it:

```sh
qemu-system-x86_64 -m 1024 -cpu max -boot c -nic none \
  -drive file=target/apps-stage/gate6/guest.img,format=raw,if=ide,index=0,snapshot=on
```

The test accounts are the disposable ones in `tools/test_installer.py`.
Package enrollment applies only to the fixture; the distributable installer
contains no test key. The original two-account fixture (`0553a4…f0098`) and
previous updater demonstration (`3c7b48…14661`) retained their SHA-256 hashes.

Known limits: [foreground ABI](native-app-abi.md#installed-foreground-abi-v1)
and [app controls/runtime subsets](applications.md). This is not a POSIX
desktop session, CPython distribution, WASI implementation or physical GPU
verification. No release, commit, push or subsequent stage is authorized here.

## Stage: graphics and window layouts

**Physical Intel acceptance open.** Work is local to `overhaul/rebirth`,
Voryael v0.5.0 — Nebula. The desktop still composes in software. VirtIO
can present that desktop or execute a separate fenced VirGL clear; Servo
does not acquire a GL context. Firmware graphics remain the boot default.

### Upstream review

Pins are commit IDs, not release labels. Checkouts: `target/graphics-stage/src/`,
except anyOS in `target/radio-stage/src/anyos` (read sparse paths with `git show`).
Upstream examples/tests below are source evidence, not Voryael test results.

| Candidate and revision | Implementation, device boundary and tests | License / disposition |
|---|---|---|
| [brianmayclone/anyos](https://github.com/brianmayclone/anyos/tree/36f395bde2e9ad527e42374b2aa68167d49f4feb) `36f395bde2e9ad527e42374b2aa68167d49f4feb` | `kernel/src/drivers/gpu/virtio_gpu.rs` targets modern `1af4:1050`, creates contexts and 3D resources and submits command buffers. `drivers/gpu/virgl/src/lib.rs` actually emits surface, framebuffer and clear commands, with a `.drv` loader ABI and `libheap`/`libsyscall` dependencies. No in-file device acceptance test in those files. | First-party paths fall under Christian Moeller's MIT license. Protocol reference; no anyOS loader, kernel or library import. Existing `anyos-mit.txt` retained. |
| [rcore-os/virtio-drivers](https://github.com/rcore-os/virtio-drivers/tree/bd4e84647b620c12322363b8d85f3a6adb79bb02) `bd4e84647b620c12322363b8d85f3a6adb79bb02` | `src/transport/pci.rs` maps modern IDs starting at `1040`; GPU is device type 16. `src/device/gpu/mod.rs` implements 2D backing/flush, EDID **and**, at this pin, `ctx_create`, `resource_create_3d`, `submit_3d`. `examples/x86_64/src/{main,virgl}.rs` conditionally run a GL smoke test. HAL needs DMA ownership/transport; graph includes `safe-mmio`, `zerocopy` derive, `thiserror`, `enumn`, `log`, `bitflags`, optional `embedded-io`. | rCore MIT. Reference only; bounded Voryael split queue uses existing PCI, page allocator and deadlines. No Cargo dependency added. |
| [t4ce/TRUEOS](https://github.com/t4ce/TRUEOS/tree/825952860d58c89ec84dd5c20fee5cc77f55f889) `825952860d58c89ec84dd5c20fee5cc77f55f889` | `src/intel` programs forcewake, GGTT/PAT, render submission and display registers; coupled to its kernel and firmware/toolchain. `maxpix_tests.rs` checks shader metadata, not our hardware. `src/pci/mod.rs` deliberately presents TGL `9a49` as ADL-S `4680` to some consumers; `46a6` in `render/lrc.rs` does not establish a working ADL-P display path. | `lic/TrueOS.LICENSE` permits reference, not a port. Separate firmware and third-party notices in `lic/`. No source, shaders, firmware or ID substitutions incorporated. |
| [Asmodeus14/Nyx](https://github.com/Asmodeus14/Nyx/tree/aada3a71a40b65cfe55601864a443f47ac034d44) `aada3a71a40b65cfe55601864a443f47ac034d44` | `nyx-kernel/src/drivers/gpu/intel/mod.rs` includes Comet Lake `9bc4`, `PLANE_CTL/SURF`, GGTT, BLT ring tail, color fill and fence/readback exercises. `render/mod.rs` is a separate RCS path. `46a6` is absent from `probe`. Driver relies on Nyx PCI, frame allocator, time and spin mutex; kernel also depends on bootloader_api and x86_64. Upstream's hardware comments are not local evidence. | Root Apache-2.0 `License` and `NOTICE.md`; no overriding notice in the adapted Intel file. `kernel/src/display/intel.rs` credits the port. `LICENSES/Nyx-graphics.txt` records modifications and reproduces both texts. Included on Live as `nyx-gfx.txt`, and in `accounts.zip` on installer, installed ESP and signed system updates. No Nyx RCS, firmware, or other vendored trees. |
| [Smithay/smithay](https://github.com/Smithay/smithay/tree/18f064c34da9d5d4aa32f0ba44408e5934f2475c) `18f064c34da9d5d4aa32f0ba44408e5934f2475c` | `src/output.rs` has mode, location and scale (`change_current_state`); `src/utils/geometry.rs` tests geometry conversions. Optional DRM/GBM, udev, Wayland server and X11 backends are host OS integrations, not guest PCI display drivers. | MIT `LICENSE.txt`; no override found in these two files. Architecture reference only. |
| [leftwm/leftwm](https://github.com/leftwm/leftwm/tree/d652e2f4e4cdf0365ce3ac32e6cdbe3e7d5bd2f5) `d652e2f4e4cdf0365ce3ac32e6cdbe3e7d5bd2f5` | `leftwm-core/src/models/tag.rs` passes managed non-floating windows to `leftwm-layouts::apply`; its lockfile resolves `leftwm-layouts 0.9.1` with serde. `models/manager.rs` tests default layouts and screen matching. No device IDs or native modesetting there. | MIT `LICENSE.md`; no overriding license in those paths. Independent bounded grid; no X11, LeftWM runtime or layout crate imported. |

### Delivered interfaces and limits

- One secondary modern VirtIO display controller plus firmware VGA; activating
  it never resets the primary VGA. Guest validates capability bounds, queue
  completions and fence IDs. It transfers and flushes damaged scanout regions.
  VirGL exercises a separate 4×4 BGRA resource, context and command stream,
  transfers pixels back and checks all 16 before reporting a timed submission.
- Enabled-head enumeration, base EDID checksum, head selection, connector
  events, horizontal left/right arrangement, independent integer 1×/2×
  scales. To keep chrome and input reachable on unequal heights, both heads
  share the **shorter logical height**; unused scanlines are black.
  The resulting desktop must be at least 640×480 and at most 3840×2160.
  VirtIO backing is limited to 3,145,728 physical pixels (12 MiB) within
  the kernel heap; an oversized or too-short layout returns to firmware.
  One VirtIO head at a time can be paired with the firmware output. No
  fractional scale, arbitrary rotated arrangement, PCI surprise-removal
  guarantee, or simultaneous array of 16 driven VirtIO heads.
- Session-local tiling: grid per visible output, configurable 0–48 logical
  pixel gaps, stable slot order, float toggle, open/minimize/close reflow.
  Small surfaces leave excess windows floating. Restores pre-tile geometry
  and snap state within the current desktop; honors animation preferences.
  [Commands and keys](../INTERFACES.md#graphics-controls).
- Intel diagnostics are **experimental**, restricted to `8086:9bc4` at
  `00:02.0`. Inherited plane inspection does not set a mode. The offscreen
  legacy BLT test additionally needs `intel-blt-test` at boot, an unused
  ring, empty test GGTT entries, bus mastering already enabled and native
  identity DMA. It does not load GuC/HuC firmware. Bounded forcewake/fence
  waits and retained mappings on failure avoid reusing live DMA buffers.
  No native panel link training, GT reset recovery, RCS or Vulkan driver.
  The only host Intel adapter here is ADL-P `8086:46a6`, in use by i915;
  `/dev/vfio` has no assigned test group. No host driver was unbound and
  no raw host disk was used. Next hardware action: boot read-only Live media on a
  dedicated `9bc4` machine, record plane/BLT readback and timeout recovery;
  keep this stage open until verified or the limitation is accepted.

### Reproduction

`target/graphics-stage/base.iso` and `base-installer.iso` retain the
pre-stage images. The baseline locked build/tests and CPU desktop regression
passed. Measured baseline at 1280×800: idle 0.05, motion 0.13 vCPU seconds
per 3 wall seconds, respectively 0 and 180 cursor-only frames.

```sh
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
export PATH="$PWD/target/storage-stage/host/usr/bin:$PATH"  # local mtools
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
cargo build --workspace --locked
cargo test --workspace --locked
./build_iso.sh --live
./build_iso.sh
live=voryael-v0.5.0-nebula-x86_64-live.iso
python3 tools/test_graphics_stage.py "$live"
dbus-run-session -- python3 tools/test_graphics_stage.py "$live" --hotplug
python3 tools/test_graphics_stage.py "$live" --rendernode /dev/dri/renderD129
python3 tools/test_nebula_desktop.py "$live"
python3 tools/test_servo_desktop.py "$live" --memory 1024 --cpus 4
python3 tools/test_installer.py voryael.iso --safe-graphics
python3 tools/test_installer.py voryael.iso --uefi --safe-graphics
python3 tools/bench_desktop.py --frames "$live"
python3 tools/bench_desktop.py --frames --virtio "$live"
```

For an interactive QEMU session add `-vga std -device
virtio-gpu-pci,id=gpu,xres=1280,yres=960`. Start with `gpu on` in the
guest terminal. For VirGL, use `virtio-gpu-gl-pci` and a GL-capable QEMU
display backend. The test uses `egl-headless` on an explicitly selected
DRM render node; this is host rendering, not evidence of guest i915 support.

### Results and retained evidence

- Locked workspace build and all 61 tests passed before and after the
  changes. No workspace version or dependency change for graphics.
- `target/graphics-stage/drm-accounting`: QEMU held the i915 render node
  for `0000:00:02.0`. Two 4×4 red clears read back correctly. Fenced
  submissions took 3,779,311 and 1,773,992 guest TSC ticks. Host client
  render-engine accounting advanced 37,876,540 ns over the entire exercise
  (including display work); this is not isolated clear latency or FPS.
- `target/graphics-stage/primary-scale/`: verified exact 2× pixels on the
  firmware scanout with the secondary at 1×, then reversed layout and scale.
  `gpu-servo/tiled-browser.png` captures the native Servo start page on
  the VirtIO head with tiling enabled (four guest CPUs).
- Checked the Nyx notice and license against the actual Live image, installer
  archive (58 files) and embedded ESP. Locking a disposable installed session reset the
  secondary from a live desktop to a two-color disabled surface; authentication
  restored the CPU desktop. The initial installed safe-menu boot was refused
  by the installed command-line allowlist; added the exact safe command line
  and a dedicated installer regression. Installer build on this host requires
  the existing local mtools path shown above.
  Final SeaBIOS and OVMF offline installs both passed disk-only login, private
  profiles, session reset, Servo and the authenticated safe-entry GPU refusal
  (`final-install-bios`, `final-install-uefi`).
- `mixed` and `hotplug` passed: captured both physical outputs, checked
  clipped/scaled cursor movement and exact tile restoration, and used QEMU's
  display D-Bus `SetUIInfo` to connect head 1, select it, disconnect it and
  resize the remaining head to 1000×750. CPU desktop input and four-vCPU
  e1000 Servo regressions passed (`desktop`, `browser`).
  QEMU retained its default head when its sole connector was given 0×0;
  that case verified re-sizing on reconnect, not a fully disconnected device.
- Equivalent 1280×800 Settings scene, 180 input events at 60 Hz:

  | Run | Idle vCPU seconds / 3 s | Motion vCPU seconds / 3 s | Cursor-only frames (idle / motion) |
  |---|---:|---:|---:|
  | Pre-stage firmware | 0.05 | 0.13 | 0 / 180 |
  | Current firmware | 0.04 | 0.10 | 0 / 180 |
  | Current VirtIO 2D | 0.02 | 0.11 | 0 / 180 |

  `bench-cpu` and `bench-virtio` measure the QEMU vCPU thread; they exclude
  renderer-thread and GPU time. These single samples do not establish an FPS gain.
- Final Live SHA-256 `bb0094f18f123ed638f845bc5682bb5e4a9c065ff8d6065bedaa9b0bd2ae29a2`;
  installer `64c1e0d982bccb06bdaf811fee3de170d44bfd97d07deca488bf3f7c04d4ae48`.
  The local archive aliases match the project images.
- Pre-stage Live SHA-256 `b85dd98ba2bd25c0eb7510d0d145041196ee48496feceb37ae89c773cde7c9ec`;
  installer `2d6c05d7e7dae0ebe036573cbe25732212078fea9e1b0ed9af416da772c78707`.
  The old two-account baseline and updater demo retained their recorded hashes.

## Stage: updater and packages

**Local VM scope, Voryael v0.5.0 — Nebula.** The installed kernel verifies
package catalogs and release-review media; the host signs releases and
prepares boot candidates. The [operator guide](updater.md) describes the
trust model, disk records, package commands, Settings controls and recovery.
The default ISO does not trust a test key or enable an update server.

### Source and license review

Both source checkouts are under `target/update-stage/src/`. Neither project
was vendored, linked or used to produce signed inputs. Their tests were read
as design evidence, not counted as Voryael test results.

| Source pin | Code, dependencies, tests and applicability | License disposition |
|---|---|---|
| [awslabs/tough](https://github.com/awslabs/tough/tree/a2728e8596b9498acbd8cfe0ad7bceefc717eccf) `a2728e8596b9498acbd8cfe0ad7bceefc717eccf` (`tough` 0.24.1) | `tough/src/lib.rs::load_root` fetches successive bounded roots and verifies both old and new thresholds; `schema/verify.rs` counts distinct signing keys; `fetch.rs` and `io.rs` bound and digest targets. Examined `http.rs`, `transport.rs`, `target_name.rs` and tests `rotated_root`, `expiration_enforcement`, `raw_metadata_verification`, `target_path_safety`. Host client uses Tokio filesystem/runtime, `olpc-cjson`, AWS-LC and optional reqwest/rustls platform verification. Its transport has no Voryael network/USB or block interface. The fault-injection integration suite needs an external server. | `lib.rs`, `fetch.rs`, `io.rs` and the rotation, expiration and raw-metadata tests carry MIT OR Apache-2.0 SPDX headers. `schema/verify.rs`, `target_name.rs`, `http.rs`, `transport.rs` and `tests/target_path_safety.rs` have no contrary file notice; the crate declares MIT OR Apache-2.0 and includes both licenses. Root NOTICE credits Amazon. Reference only, including its repository fixtures. The Voryael format is not a TUF implementation. |
| [redox-os/pkgutils](https://github.com/redox-os/pkgutils/tree/1d2e4b6985f7b42bdb2e7de389fe31698fbedfb0) `1d2e4b6985f7b42bdb2e7de389fe31698fbedfb0` (workspace 0.3.3) | `pkgar/src/ext.rs::check_path` accepts normal path components. `pkgar/src/transaction.rs` stages filesystem objects using host paths, temporary names and Unix metadata. `pkg-lib/src/package_state.rs` tracks installed hashes, keys, dependencies and dependents. `pkgar/tests/transaction.rs::build_install_update_remove` builds, signs, installs, replaces and removes an archive; `pkg-lib/tests/integration_test.rs` includes install, update and XDG cases. These expect filesystem/Unix facilities, not the kernel's bounded volume grants. `pkgar-core` uses bytemuck, BLAKE3/Rayon and dryoc; library transport adds ureq/rustls; the workspace patches ring to a Redox git branch. Neither component provides a boot-device driver or validates this machine's GPT. | Root MIT notice credits the Redox developers. `pkgar` and `pkgar-core` declare MIT; `pkg-lib` inherits workspace MIT. No overriding file license found in the cited `ext.rs`, `transaction.rs`, `package_state.rs` or either test. Dependency licenses are separate; no Redox source, crypto backend, key or archive fixture is included. |

The `dryoc 1.0.0` and `memsafe 1.0.2` archives in the Redox lockfile
were also checked against their Cargo checksums; both declare MIT and
include a LICENSE. The patched ring revision is
`46fafb2ceef262fcda315f4efe33c2c0caa2dd65`. None are updater dependencies.

The target uses unmodified `ed25519-dalek 3.0.0` (crate VCS
`07bef73ff85998a206cd2cea7f2605c801d0d1c9`), `curve25519-dalek 5.1.0`
(`d0d2dd7863decd4db8e05d7c575c16cdca94b83b`) and `sha2 0.11.3`
(`9efc7ca3478f4618751e7ad3391f86e774d753f1`). Cargo.lock pins archive
checksums and build dependencies. Reviewed strict verification, scalar and
x86_64 hash backends. Both Dalek runtime crates use BSD-3-Clause and include
source-level credits (including Brian Smith in `scalar.rs`). SHA-2 is
MIT OR Apache-2.0. `tools/account_notices.py` walks the locked, non-dev
dependency closure, checks the reviewed license expressions, copies actual
license/NOTICE files and collects Dalek file credits. This includes the
derive crate's MIT/Apache texts and the Unicode-3.0 notice accompanying
`unicode-ident`'s tables. The archive accompanies the installer and installed
ESP; signed system bundles carry a replacement archive alongside the kernel.
No new copyleft runtime, system library, or Linux kernel was imported.

### Fixtures and reproduction

The baseline locked build and all 58 workspace tests passed. A BIOS
installation regression produced `target/update-stage/base/blank.img`
(SHA-256 `0553a4c17e7b495c0bc1ab37059f09b0b5bf374e2a6a51028c7ad020cc2f0098`):
two salted accounts, a private sentinel and working Servo. The integration
test copies it and creates ephemeral signing keys. No host disk or radio
passthrough is used.

```sh
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
export PATH="$PWD/target/storage-stage/host/usr/bin:$PATH"
cargo build --workspace --locked
cargo test --workspace --locked
/usr/bin/python3 tools/test_update_stage.py target/update-stage/base/blank.img
/usr/bin/python3 tools/test_update_stage.py target/update-stage/base/blank.img --firmware uefi
./build_iso.sh
/usr/bin/python3 tools/test_installer.py voryael.iso
/usr/bin/python3 tools/test_installer.py voryael.iso --uefi
```

The separate pre-updater installer and Live fallbacks are in the project
and `/mnt/data/Voryael-files/All-iso`: `voryael-v0.5.0-nebula-pre-updater-x86_64.iso`
(`dda829bf9d2c59d28cdb7260239d80541fabbc734bd048e060fd1d26ca72e3af`)
and `voryael-v0.5.0-nebula-pre-updater-x86_64-live.iso`
(`b85dd98ba2bd25c0eb7510d0d145041196ee48496feceb37ae89c773cde7c9ec`).

### Results

* Locked workspace build and **61 tests** passed (58 baseline). The three
  added policy tests cover strict signatures, role/ABI mismatch, both
  freshness counters, expiry, truncation/tampering, unsafe file names,
  package dependencies and conflicts.
* The disposable migration accepted a localhost HTTPS release with an
  explicitly trusted test CA, refused the same endpoint without that CA,
  rejected a short transfer and left the base unchanged on cancellation.
  Settings independently verified an offline release on read-only USB and
  recorded owner approval after boot. Replaying the same build failed.
* A signed package delivered over local HTTPS and a subsequent offline
  catalog passed guest-side verification. Read-only file publication,
  individual removal/reinstall, rejection of a broken dependency, a
  second delegate at epoch 2, rejection of the old delegate, and stopping
  the VM during inactive-bank writes were exercised. After restart the
  previous manual remained readable. The second account could launch
  Browser but could not stage packages or read the first user's sentinel.
* A correctly signed unbootable kernel failed the trial. The tested
  recovery required the recorded digest; the old kernel booted with the
  current user files and Servo. Interruption after image replacement but
  before the host's final journal write was reconciled on the next command.
  The system sequence floor stayed at 1 after returning to legacy build 0.
  The migration/recovery suite passed with SeaBIOS and OVMF trial boots.
  On both runs, the account record and both complete private partitions
  matched the original immediately after promotion, and a file created
  **after** upgrading remained readable after rollback.
* On the separate Live fallback, the desktop storage edit/reboot/copy and
  unknown-disk tests passed, as did the four-vCPU e1000 Servo suite
  (navigation, DOM input, cold bookmarks, downloads and persistence).
  Installer media protection also passed: missing entropy and nonblank
  destinations refused, pre-publication interruption denied login and the
  unrelated disk was unchanged.
* The local installer `voryael.iso` and its archive alias have SHA-256
  `2d6c05d7e7dae0ebe036573cbe25732212078fea9e1b0ed9af416da772c78707`.
  Independent ISO and ESP reads matched all 57 license/credit files in
  `accounts.zip` (ZIP SHA-256 `9a727a23882c957727f5b7de77dedcdb0936184bb8d0eec7879b4b7e5936fb24`).
  The Browser ELF, Browser notices and home page are byte-identical to
  the baseline. The installer template has an empty package store and
  no enrolled root. Explicit root provisioning was checked on a copy.
  Both BIOS and OVMF offline installs of this ISO passed the disk-only
  authentication, session reset, private-profile and installed Servo checks.

A retained working upgrade is `target/update-stage/demo/installed.img`,
with its enrollment and recovery state in `installed.img.updates/` beside
it. Both accounts read the installed `manual/notes` package, while the
second account was denied access to the first user's private sentinel.
The demonstration includes `updater.png`, owner and second-user serial
transcripts, the signed bundles and read-only `packages.img`. The test root
is specific to these disposable fixtures. To inspect without changing the
demo disk, use the test accounts from `tools/test_installer.py` and boot:

```sh
qemu-system-x86_64 -m 1024 -cpu max -nic none -boot c \
    -drive file=target/update-stage/demo/installed.img,if=ide,index=0,format=raw,snapshot=on
```

Logs are in `target/update-stage/`. Tested system publication is
host-assisted and requires a stopped VM; the guest does not rewrite a
live physical ESP. There is no production channel, physical hardware
acceptance, public release, or change to `origin`.

## Stage: wireless and Bluetooth

**Historical stage:** this section records the pre-port inventory work.
The [Pulsar networking stage](#stage-pulsar-native-networking) supersedes
its RustOS reuse, firmware, credential and wired-only limitations. The
Bluetooth hardware boundary still applies.

**Open; no physical radio accepted.** Branch `overhaul/rebirth`, no release
or version change. Read-only host inspection (`lspci -nnk -s 00:14.3`,
`lsusb`, sysfs, ETHTOOL_GDRVINFO) identified AX211 `8086:51f0` rev 01,
subsystem `8086:4090`, with the SO/GF API 89 runtime. This is the first
target. The host's `wlan0` is up under `iwlwifi`; its isolated IOMMU group
12 has no VFIO device node. Host `hci0` is Intel `8087:0033`, USB interface
0 `e0/01/01`, bound to `btusb`; the USB node is not writable by this user.
Neither device was detached. QEMU here provides e1000 and xHCI but no AX211
or Bluetooth controller model. Host inventory is not Voryael driver evidence.

### Source and license review

Checkouts in `target/radio-stage/src/` are local audit inputs. No upstream
test is counted as a Voryael test.

| Candidate and exact revision | Reviewed code, dependencies, tests, decision |
|---|---|
| [anyOS](https://github.com/brianmayclone/anyos/tree/36f395bde2e9ad527e42374b2aa68167d49f4feb) `36f395bde2e9ad527e42374b2aa68167d49f4feb` | `kernel/src/drivers/network/{iwl_wifi,ath_wifi,rtl8188eu}.rs`, `net/wifi.rs`, `crypto/wpa2.rs`, `drivers/bluetooth/{usb_transport,hci,l2cap}.rs`. Intel family IDs include `8086:51f0`; the firmware loader and TX do not implement a working Intel transport. Qualcomm examples include `168c:003e`; USB Realtek `0bda:8179` is a different device. BT matches `e0/01/01`; the OUT helper does not pass command bytes to USB, and `send_acl` is a stub. Drivers depend on the anyOS kernel PCI/MMIO, USB, VFS and scheduler APIs; the kernel manifest also depends on CoreFS crates, serde and bincode. KUnit is optional; no RF or secure-pairing acceptance found for these paths. Reviewed Rust files use the root Christian Moeller MIT license. Retain the prior ID table and MIT notice; no upstream supplicant or controller port. See [firmware and ID details](wifi.md). |
| [RustOS](https://github.com/RustOS-Dev/RustOS/tree/13da1511b819006b231795f96184be3968767b49) `13da1511b819006b231795f96184be3968767b49` | Native `src/drivers/wifi/iwlwifi/{mod,trans,mvm,fw}.rs`: integrated `51f0` and discrete `2725` have different initialization; command layout checks and ALIVE receive path. `src/usb/btusb.rs` has Intel bootloader/operational SFI and DDC handling. `crates/wlan` uses SHA, HMAC, AES-KW, PBKDF2, P-256 etc.; `crates/bt` uses AES, CMAC and P-256. Inspected SAE agreement, wrong-password and reflection tests and HCI/ACL tests. Root license is GPLv2 text; root and both crate manifests say GPL-2.0-or-later. No permissive override found in reviewed transport/SAE files. Reference only, no code, firmware, LinuxKPI or linked dependency taken. |
| [ieee80211-rs](https://github.com/Frostie314159/ieee80211-rs/tree/a2690f6015327f53e3d5c572d18e34f547c40e13) `a2690f6015327f53e3d5c572d18e34f547c40e13` | `src/elements/rsn.rs`, `src/crypto/{eapol,crypto_header}.rs`, tests for RSN elements, EAPOL, key management and no_std. `scroll`, bitfields, MAC/TLV/LLC parsing; optional crypto pulls a different RustCrypto version set. MIT OR Apache-2.0 in manifest and root licenses; no overriding notice found in reviewed files. No device ID or transport. No code copied: a small fixed PSK/CCMP policy avoids enabling suites the caller cannot enforce. |
| [trouble](https://github.com/embassy-rs/trouble/tree/7bc1aea52117a454bf70919fd6281227357fc1f5) `7bc1aea52117a454bf70919fd6281227357fc1f5` | `host/src/security_manager/{mod,crypto,pairing/*}`, `host/tests/{l2cap,gatt}.rs`. The L2CAP test uses two HCI adapters. Apache-2.0 OR MIT; no differing license found on those files. Async BLE **host** using `bt-hci`, Embassy time/sync, heapless, optional Embassy crypto; no PCI/USB controller match, transport firmware, classic audio or classic HID. Deferred: no Voryael bidirectional ACL transport or Embassy time/crypto adapter. No import. |
| [smoltcp](https://github.com/smoltcp-rs/smoltcp/tree/7de37764f793ad70c44096d746f9f8715496709b) `7de37764f793ad70c44096d746f9f8715496709b` | `src/phy`, `src/iface/interface` and its IPv4 tests, managed/heapless/cfg-if dependencies. 0BSD. Implements IP over a supplied device, no chipset driver or RSN. No upgrade or modification: existing locked `0.12.0` archive SHA-256 `dad095989c1533c1c266d9b1e8d70a1329dd3723c3edac6d03bbd67e7bf6f4bb` (crate VCS metadata `d2d647090d544b1e7c142571da9d55f7280f664b`, marked dirty by publisher). |

Also inspected OpenBSD `sys/dev/pci/{if_iwx.c,if_iwxreg.h,if_iwxvar.h}` at
`ca12881fd0f197da459a5e93b9f67b996766066b`. These files include ISC-style
and/or explicit Intel BSD/GPL alternative notices. `iwx_ctxt_info_gen3_init`
shows contiguous image-loader memory, section lists, command/receive rings
and peripheral scratch/index addresses needed **before** starting the MCU.
It depends on BSD bus_dma/net80211. No source imported. This is a permissive
reference for the next transport increment; Voryael currently owns single
4 KiB DMA pages, not an arbitrary contiguous firmware-segment allocation.

The new WPA2 workspace code uses unmodified `hmac 0.13.0`
(`0236c8eb50098dd7f277a71ab89caaeb1e7314df`), `sha1 0.11.0`
(`2f00175af936de46b3ddefe65c4de93cb4e876e4`), `pbkdf2 0.13.0`
(`eba9411513ca5a7c86d41b111106a140302a808b`) and `aes-kw 0.3.1`
(`a61a8a2dbcae19f1c0a5478f02a82a528f6d1a18`). All MIT OR Apache-2.0,
with exact transitive archive checksums in `Cargo.lock`; uses BSD-3-Clause
`subtle` for MIC equality and `zeroize` for retained PMK/PTK/GTK buffers.
These new protocol dependencies are in `network_driver`, not linked into
the ISO kernel. The independent HCI implementation is based on Bluetooth
Core Vol 4 Parts B and E; no Bluetooth firmware is distributed.

### Implemented and exercised

* Exact AX211 PCI/subsystem preference, BAR0 CSR revision probe, bounded
  runtime and PNVM TLV intake in graphical Live, normal installer and installed
  modes. Unmodified `linux-firmware-intel 20261124-1` `iwlwifi-so-a0-gf-a0-89.ucode`
  SHA-256 `fb3025e8033cd3e5a2872f3edbd475dc7d8a046041def6aae01e8db8cc6f3795`
  and `iwlwifi-so-a0-gf-a0.pnvm`
  `1597d11ad821a8e0c313c8bcac6201522407b10f60c78740bc057fac7f148d62`.
  WHENCE attributes both to Intel's binary redistribution license;
  `iwl-license.txt` and `anyos-mit.txt` accompany them on ISO and ESP.
* Initial PSK/CCMP descriptor-v2 exchange produces M2, verifies M3 and
  yields TK, GTK, RSC and M4. The pending state is consumed once. Independent
  Python hashlib/HMAC and AES key-wrap vector; tests include wrong password,
  MIC, peer, replay, nonce, malformed lengths, wrap integrity, missing
  entropy, incompatible cipher/AKM and PMF refusal. This is **protocol
  code**, without supplicant timers/rekey, hardware key installation or a
  CCMP traffic path. It neither requests credentials nor opens a port.
* xHCI class OUT and interrupt IN for legacy USB HCI interface 0. One
  outstanding opcode per slot, checked completion and status, bounded wait,
  controller-limited five-second passive extended scan, report-length checks
  and detach cleanup. Terminal `ble [scan]` and Settings → Devices show
  status and report count. Tests cover no automatic scan, command ordering,
  failure, stale opcode, truncated event/report, scan completion and restart.
  No hardware-received advertising report or pairing result yet.
* Control Center's existing network row opens Settings → Network. It
  reports wired state, PCI inventory and AX211 boot files. Installer `W`
  inspects inventory; `N` remains optional wired DHCP. There is no Wi-Fi
  password entry, fake signal strength, remembered network or credential log.

Baseline and final commands (logs under `target/radio-stage/`):

```sh
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
export PATH="$PWD/target/storage-stage/host/usr/bin:$PATH"
cargo build --workspace --locked
cargo test --workspace --locked
./build_iso.sh --live
./build_iso.sh
live=voryael-v0.5.0-nebula-x86_64-live.iso
/usr/bin/python3 tools/test_wifi_discovery.py "$live"
/usr/bin/python3 tools/test_servo_desktop.py "$live" --cpus 4
/usr/bin/python3 tools/test_hardware.py target/radio-stage/live.bin --live-iso "$live"
/usr/bin/python3 tools/test_installer.py voryael.iso
/usr/bin/python3 tools/test_installer.py voryael.iso --uefi
```

Baseline: locked build, 53 workspace tests, three AX200 discovery boots
and four-vCPU e1000 Servo suite passed. Final locked build and **58 tests**
passed. The xHCI HID/hub/storage, NVMe and ATA suite passed against the
extracted Live kernel. `servo_network_test.verify_guest_fetch(...,webview=True)`
with the packaged Browser passed the wired HTTP→HTTPS redirect and rejected
untrusted, wrong-name and expired certificates. The first revised installer
boot refused its new module flag; both dedicated kernel allowlists now accept
the exact new entry and its legacy equivalent while retaining the restricted
diagnostics entry.

The final three discovery boots checked missing, truncated and intact AX200
and AX211 inputs, secondary-bus PCI enumeration and refusal of `ble scan`
when no USB HCI device existed. The final four-vCPU e1000 Servo desktop suite
passed including guest HTTP, downloads, disk persistence and cold restart.
Independent ISO9660 and FAT reads matched both AX211 files and both license
notices byte-for-byte against the repository. Archive ISO hashes match.
The rebuilt default ISO passed **both BIOS and OVMF offline installs** to
explicitly selected disposable ATA images, then disk-only login, isolation,
lock/logout and installed Servo. Installer `W` opened the offline status
page with the intact AX211 files; a separate e1000 boot acquired a DHCP
lease only after `N`.

`tools/test_radio_passthrough.py "$live" --wifi 0000:00:14.3` and the
separate `--bluetooth 3-10` invocation both correctly refused the current
host-owned devices **before QEMU launch**. The positive branches are not
validated: on dedicated devices they check the CSR revision and firmware
intake, or a responding controller and at least one actual advertising
report. They never bind a host driver or attach a disk. These are bring-up
checks, not Wi-Fi association or Bluetooth pairing gates.

Installer SHA-256 `dda829bf9d2c59d28cdb7260239d80541fabbc734bd048e060fd1d26ca72e3af`;
developer Live `b85dd98ba2bd25c0eb7510d0d145041196ee48496feceb37ae89c773cde7c9ec`.
Rollback: `voryael-v0.5.0-nebula-pre-radio-x86_64.iso`
`e80113a0eca9dd25665d70b0ed6c9e33ab7d6fcc025ecbf7985c9f476d3bd6fa`
and `voryael-v0.5.0-nebula-pre-radio-x86_64-live.iso`
`93c44eb8880cb597db47554b2b5918191216b55a1c5b53025aa6c4ecb0136f07`
are preserved locally and in `/mnt/data/Voryael-files/All-iso/`.

**Next hardware gate:** a dedicated AX211 or explicitly assigned VFIO group,
a configurable test AP, a transferable USB HCI controller and a pairing
peer. Verify Gen3 DMA/interrupts/firmware ALIVE, SKU-specific PNVM, RF-kill
and regulatory channel policy before scanning/transmitting; then actual
association, key installation, replay rejection, DHCP/DNS/HTTPS and Servo
with Ethernet removed, followed by reconnect and coexistence. No SAE/PMF,
hidden-network connect or protected credential store is offered. Bluetooth
needs cold firmware transport where required, real scan reports, ACL/L2CAP
and authenticated LE Secure Connections before any profile, bonds or
reconnect are supported. No classic HID/audio. Stage remains open.

## Stage: installer media, accounts and Disks

**Pulsar update:** The following stage records the original fixed-size v5
installer. The [current ext4 installer](filesystem-overhaul-progress.md#installer-and-recovery-guide)
uses a 192 MiB template to provision blank 192 MiB–50 GiB disks on the
supported ATA, NVMe and ICH9 AHCI routes. It
expands account storage, relocates the ESP and system root, validates both
GPTs and publishes a pending UUID-bound root locator last. First boot
creates local credentials and publishes the final locator.

### Historical v5 installer

At this stage the default ISO booted a dedicated graphical
installer. No login, desktop, command shell, native program dispatcher or
Browser runs on that boot path. The diagnostics entry uses the same kernel
without an installable module. `./build_iso.sh --live` builds a separately
named developer Live image. The pre-stage image is preserved locally and in
`/mnt/data/Voryael-files/All-iso/voryael-v0.5.0-nebula-storage-x86_64.iso`,
SHA-256 `aeaac1b01888c98971c2e924f8374fda2800253d460bfa9f874f11acea9cb743`.

### Source review and notices

| Candidate | Inspected source, dependencies, tests and reuse |
|---|---|
| [redox-os/installer `16d39fe`](https://github.com/redox-os/installer/tree/16d39fe1f20f15fc97fa3aaa216ac7e449637d41) | `src/installer.rs` builds protective MBR, BIOS, EFI and RedoxFS partitions and populates an ESP; `gui/src/sys/redox.rs` uses the sudo scheme. `test.sh` starts a QEMU q35 VM. Uses `fatfs`, `gpt`, `redoxfs`, `pkgar`, `redox-pkg`, Redox syscalls and optionally FUSE; not a device driver. Inspected files fall under root MIT (Redox OS, 2017). No code copied. Our builder uses host tools on regular files and copies a prepared GPT image offline. |
| [google/gpt-disk-rs `75ce855`](https://github.com/google/gpt-disk-rs/tree/75ce85540b3c2bfb762f66b79272bd1e2c654298) | Same source, subcrate licenses, CRC/header/layout tests and dependency review as in the storage stage below. Reused our native bounded GPT selector for Disks and profile mounting. No upstream import or modification. |
| [redox-os/users `de8f9f9`](https://github.com/redox-os/users/tree/de8f9f9c87411871903b778519c8b264afe1df5b) | `src/lib.rs` handles passwd/group/shadow, verify, blank and unset passwords, and child login commands; inline tests and `tests/etc` fixtures. Depends on `libredox`, `thiserror`, optionally `rust-argon2`, `getrandom` and `zeroize`. Root MIT (Jose Narvaez, 2017); no overriding license in reviewed module. No code copied; no empty password or root login. |
| [redox-os/userutils `0296a68`](https://github.com/redox-os/userutils/tree/0296a68c2336582ff602ce30f7e09323df94cf0f) | `src/bin/login.rs` verifies credentials before starting a command, alongside `passwd`, `su`, and group tools. Uses `redox_users`, `libredox`, schemes, terminal and `clap`; manifest patches `redox_syscall`. No separate end-to-end login gate found in this checkout. Reviewed login source falls under root MIT (Redox developers, 2016). No import, shell-launch or privilege-elevation port. |
| [RustCrypto/password-hashes](https://github.com/RustCrypto/password-hashes/tree/b1e0ad6fe229b1ba74e4696c7359ab45d7e931f0/argon2) | Reviewed checkout `b26f94fc39afe15839caef7d5dd1a505f2d10a4a` and **used unmodified crates.io `argon2 = 0.6.0`**, whose `.cargo_vcs_info.json` pins `b1e0ad6fe229b1ba74e4696c7359ab45d7e931f0`. `src/{lib,params,block}.rs`, `tests/{kat,phc_strings}.rs`. MIT OR Apache-2.0. Default features off; `alloc` and `zeroize` on. No OS RNG, Rayon or PHC-string parameter parsing in the verifier. Linked dependencies include `blake2`, `digest`, `base64ct`, `cpufeatures` and the buffer/array crates in `Cargo.lock`. Separate constant-time comparison uses BSD-3-Clause `subtle`. `tools/account_notices.py` packages license texts as `accounts.zip` on the ISO and ESP. |

These are not PCI/USB device matches; no upstream test suite is counted as a
local hardware result. ATA inspection uses primary-master IDENTIFY. USB
settings use the existing xHCI bulk-only mass-storage transport, LUN 0.
No new Linux, Redox, GPL or MPL kernel component is linked.

### Installation and limits

* `build_installer.sh` builds two kernel binaries. The payload is a 192 MiB
  disk image with Limine BIOS stages, FAT32 ESP (`EFI/BOOT/BOOTX64.EFI`),
  Browser, home page, notices, account partition and two private v5 volumes.
  The ISO includes that image as a module. The menu exposes no desktop entry.
* English and Spanish prompts and US QWERTY/Colemak input. Some diagnostics
  remain in English. Network is off by default; `N` requests e1000 DHCP.
  Inspection precedes selection: type the displayed serial and then `ERASE`.
  The guest rechecks identity and reads **every sector** for blankness.
  Only a 192 MiB, 512-byte-sector ATA primary master is accepted.
  No resizing, existing-disk conversion, NVMe destination or dual boot.
* Each nonzero payload sector is copied, the disk is flushed, and every
  sector is compared with the source. User volume ownership is committed
  before the account sector is published and flushed. An incomplete disk
  is not resumed or automatically erased: keep it for diagnosis and restart
  on a fresh blank disk.
* One or two named accounts, UID=GID 1000 and optionally 1001. A fixed-size
  record contains bounded names, independent RDRAND salts and Argon2id v19
  verifiers (19 MiB, 2 iterations, one lane). Unsupported entropy refuses
  setup before writing. There is no password reset, admin login, user
  management CLI, volume encryption or offline tamper protection.
* Only the authenticated user's v5 volume is mounted, with root directory
  owned by that UID/GID and mode 0700. `lock` / Super+L stops shell, app and
  desktop input dispatch until the **same UID** authenticates. `logout`
  restarts the installed kernel and returns to login. Disks in Start or
  Terminal inspects ATA identity and validated GPT ranges without mutation.
* `python3 tools/make_installer_prefs.py new.img` provisions a new 1 MiB
  USB preferences image and prints its ID. Attach as an xHCI USB disk; use
  `L` or `S` and enter the ID each time. The only writable data is one
  sector with language/layout and a fixed status code. No user text, password,
  account name or desktop state goes to this device. Optical, duplicate-ID
  and write-protected profiles are not writable.

### Verification

Baseline and final: `cargo build --workspace --locked` and
`cargo test --workspace --locked` (53 passed); baseline desktop edit, save,
reboot, copy and unknown-disk preservation passed. QEMU gates use regular
disposable images, `-cpu max`, 1 GiB RAM and no network:

```sh
./build_iso.sh
python3 tools/test_installer.py voryael.iso
python3 tools/test_installer.py voryael.iso --uefi
python3 tools/test_installer_media.py voryael.iso
```

| Gate on final ISO | Observed result |
|---|---|
| Cold install, BIOS and OVMF | Both default boots entered the installer; both installed to newly created zero-filled images with no NIC. `sfdisk --verify` passed. With the ISO absent, both booted to login. Both users' independently salted verifiers matched host OpenSSL Argon2id output. |
| Authentication, lock and logout | Wrong password denied; Alice created and read a private file. Blair's valid credentials could not unlock Alice's session. Alice unlocked and read the same file. Logout rebooted to login. Blair logged in and could not resolve Alice's file. The installed Browser rendered the Servo start page in both firmware tests. |
| Target protection and interruption | A target nonzero only in the final sector was refused without changing its digest. An attached unrelated disk retained its SHA-256. Stopping QEMU during verification and booting the partially installed disk produced “Installation incomplete”, not a desktop or shell. |
| USB preferences | Actual emulated xHCI bulk storage, cold save/load and read-only rejection. Host comparison found exactly the expected sanitized preference record; the header and every byte outside the designated sector were preserved. |
| Settings and diagnostics | Saved Spanish/Colemak and the disk-inspection status; reloaded from write-protected USB after a fresh boot. With an e1000 NIC attached, DHCP acquired a lease only after `N`. A test menu booted the packaged diagnostics entry and kernel: inspection worked, while Enter, network and USB-save keys did not enter those workflows. |
| Profile ownership and modal input | Independent host reads found v5 root mode 0700 and matching UID/GID 1000 and 1001. Escape, Alt+Tab and F1 left the locked framebuffer byte-identical; only successful owner authentication resumed dispatch. |
| Missing secure entropy | With QEMU `-cpu max,-rdrand`, setup refused account creation before destructive confirmation. Target and unrelated-disk hashes were unchanged. |
| Developer fallback | `./build_iso.sh --live` produced the separately named image. Its desktop persistence, four-vCPU Servo suite (including downloads and cold bookmarks), and `test_hardware.py` USB/NVMe/ATA regressions passed. |

During bring-up the harness initially waited for an LF-only serial prompt;
the guest emits CRLF. Correcting the matcher allowed testing to proceed.
No install was attempted on a host block device. The guest treats firmware,
boot media, the kernel and CPU entropy as trusted; these are session
authorization tests, not protection against someone modifying the disk offline.
Broader disk layouts or other physical devices need their own acceptance gates.

Final ISO SHA-256:
`e80113a0eca9dd25665d70b0ed6c9e33ab7d6fcc025ecbf7985c9f476d3bd6fa`.
Both canonical names match in the project directory and in the ISO archive.
Packaged installer kernel build ID `dc4502d05515bb2cd0299da057191a47a9198827`;
installed kernel build ID `6ddfb12ef6f007f0eee73322dce176a6cb03e504`.
Both notice archives were extracted from the payload ESP and passed ZIP CRC checks.
Hardware outside QEMU and dual boot remain unverified.

## Stage: storage

Local `overhaul/rebirth`, **Voryael v0.5.0 — Nebula**. The baseline was
the hardware-stage Live ISO (`67a230d8faec8f1de44e7b1c670421a30a125f0d50fbfc70882e1d97a54037fb`).
The locked build, workspace tests, desktop storage and four-vCPU Servo tests
passed before storage integration. Work and verification used regular image
files and emulated devices, without host disk passthrough.

### Source and license review

Pins are review inputs, not dependencies. These libraries match on-disk
structures through caller-supplied I/O, not PCI or USB device IDs. The guest
uses its existing ATA/NVMe selection and `BlockDevice`. No candidate source,
patch, test image or data table was incorporated; no new third-party notice
is shipped. Upstream tests below were inspected, not run or counted as local
evidence.

| Candidate and pinned revision | Implementation, dependencies and tests | License scope and decision |
|---|---|---|
| [rafalh/rust-fatfs](https://github.com/rafalh/rust-fatfs/tree/38b3a7950bf0e765e34286d1dfe76c519ee347e2) | `src/{boot_sector,table,dir,file,fs}.rs`: FAT12/16/32 geometry, allocation, directory updates and file I/O over a seekable stream. `bitflags`, `log`, optional `chrono`. `tests/{flush,fsck,rename,write}.rs` cover distinct host I/O paths. | Reviewed modules under root `LICENSE.txt`, MIT (Rafał Harabień, 2017); no separate license header there. Upstream edits are broader than the journaled subset. Kept the native FAT reader and added a bounded redo writer. |
| [antimatter-studios/rust-fs-ntfs](https://github.com/antimatter-studios/rust-fs-ntfs/tree/1bd288479317eebe5b59a1d5cc5f2eb7456487dd) | `src/{volume,file,logfile_write,logfile_replay}.rs` include real writes and replay. Volume I/O uses `std` synchronization; dependencies include `rust-fs-core`, `libc`, Serde, `sha2`. Tests include allocation bounds, hibernation, replay ordering and log writes. | Package MIT OR Apache-2.0. `NOTICE` separately identifies Windows-derived `src/upcase-canonical.bin` and `src/logfile-canonical-12k.bin`; `vendor/ntfs` is Colin Finck's dual-licensed test-only reader, patched as described in `vendor/ntfs/PATCHED.md`. None imported. Kept a native read-only parser rather than bringing the host stack or accepting an unverified write path. |
| [arihant2math/ext4plus](https://github.com/arihant2math/ext4plus/tree/382b9e0a65a4b5155015992aee74ff2a798764f8) | ext2/3/4 reader/writer; `src/journal.rs` loads a JBD2 block map for reads. `src/transaction.rs` stages changed blocks in RAM and installs home blocks on commit. Staging/drop tests exercise visibility; they do not establish durable atomicity across power loss. Uses `async-lock`, `async-trait`, `maybe-async`, `bitflags`, `crc`, optional `spin`. | Root MIT OR Apache-2.0; `reader.rs` and `journal.rs` carry Google 2024 dual-license headers; `transaction.rs` falls under package licensing. Source reviewed at the pin; LFS test payloads unavailable in checkout. No journal-writing or replay claim carried over to Voryael; keep journaled ext4 volumes disabled. |
| [redox-os/redoxfs](https://github.com/redox-os/redoxfs/tree/581378a4d6f4e2750478c1d010a65cdaca24cf03) | `src/{block,header,transaction}.rs`: RedoxFS block references, write cache, allocation changes and generation-indexed header ring. Format-specific disk I/O; dependencies include `redox_syscall`, `seahash`, `zerocopy`, AES/XTS and Argon2. `tests/tests.rs` exercises create/remove, rename and mounted read/write workloads. | Inspected modules governed by root `LICENSE`, MIT (Jeremy Soller, 2016). Used for design comparison only: RedoxFS headers and allocation model are incompatible with v5. [Snapshot decision](../DECISIONS.md#rebirth-storage-retain-v5-and-defer-persistent-snapshots). |
| [google/gpt-disk-rs](https://github.com/google/gpt-disk-rs/tree/75ce85540b3c2bfb762f66b79272bd1e2c654298) | `gpt_disk_io/src/{block_io,disk}.rs` and `gpt_disk_types`: block I/O, GPT headers, CRCs, partitions and protective MBR. Dependencies include `bytemuck`, `crc`, `uguid`, `ucs2`. `gpt_disk_io/tests` includes header, CRC, MBR, layout and partition-array tests. | Google dual MIT OR Apache-2.0 file headers; separate license copies in `gpt_disk_io`, `gpt_disk_types` and `uguid`. Kept a read-only selector on the existing sector trait, requiring matching primary/backup metadata before exposing a partition. |

### Installed behavior and rollback

The [filesystem guide](wiki/Filesystems.md) documents boot selection, mount
paths, permissions and the FAT trailer. Only the explicit, provisioned FAT32
subset is writable. NTFS/ext4 writes, partition editing, general Windows
or journaled ext4 mounts, and persistent snapshots are unavailable.

Clean v5 media need no migration. New journal headers retain the additive
checksum at bytes 24–27, put `CRC1` at 28–31 and store a full transaction
CRC-32 at 32–35. Replay checks all destinations and records before any
home write. An old untagged header with zero reserved bytes still uses the
legacy checksum. This protects transactions, not long-term file contents.

For rollback, keep an offline byte-for-byte copy of the original disk, then
mount the working copy. After interruption, finish replay and flush with
the new kernel before booting the fallback on a clean volume; if replay is
refused, retain the failed image and use the offline copy. Do not repair or
format the original. `test_rebrand.check_disk` verified an older kernel's
notes and preferences through two new-kernel boots and an old-kernel boot
on the same disposable image. No conversion or restore was required.

### Local acceptance and artifact

| Gate | Evidence |
|---|---|
| Build and transaction tests | `cargo build --workspace --locked`; `cargo test --workspace --locked`: 53 passed. Includes mount-path boundaries, v5 full-disk and interrupted saves, directory updates and CRC rejection before replay. |
| FAT32 interruption and replay | `cargo test --locked -p voryael-fs --test fat_recovery -- --ignored --nocapture`: cut a growing replacement at every sector write/flush, for write-through and buffered media (budgets 0–22 each). Remount exposed only the old or new bytes. `mtype` agreed, an unrelated file survived, and `fsck.fat -n` passed after each cut. This models sector writes and honored barriers, not torn physical sectors. |
| Guest and independent readers | `tools/test_storage_stage.py`: GPT-selected FAT create/replace/rename/delete/sync and cold readback; preserved a second file on full media; refused mismatched FATs and corrupt backup GPT. `mdir`, `mtype`, `fsck.fat` checked guest output. Genuine `mkntfs` and `mkfs.ext4` images: resident/nonresident NTFS data and ext4 contents compared with `ntfscat`/`debugfs`; `ntfsfix -n` and `e2fsck -fn` checked the fixtures. Write attempts, hibernated/dirty NTFS and dirty/journaled ext4 were denied, with image hashes checked. |
| Regressions | Fresh BIOS and UEFI disk images booted with v5 and three read-only fixture mounts. `test_hardware.py` passed xHCI input/optical media, timeout/fallback and NVMe persistence; `test_core.py` passed 1/2/4/8 CPU and fault-report gates. Native app ABI, desktop save/copy/reboot and four-vCPU Servo passed, including downloads, persisted bookmarks and reopening a saved HTML file. Physical disk power loss and physical hardware remain unverified. |

The negative suite also checks unprovisioned FAT write refusal, malformed
NTFS fixups and attribute lengths, a nonempty NTFS log on a clean-flagged
volume (located independently by `ntfscluster`), and invalid ext4 group geometry. An
unsupported root extent depth caused a controlled directory-read failure.
Refused images were byte-identical after guest shutdown.

To repeat the storage gates, use a Python environment with `pycdlib` and
Pillow, QEMU/Limine, `sfdisk`, dosfstools, mtools, ntfsprogs and e2fsprogs.
With `KERNEL` pointing to `KERNEL.BIN` extracted from the Live ISO:

```sh
cargo build --workspace --locked
cargo test --workspace --locked
cargo test --locked -p voryael-fs --test fat_recovery -- --ignored --nocapture
python3 tools/test_storage_stage.py "$KERNEL"
python3 tools/test_hardware.py "$KERNEL"
python3 tools/test_core.py "$KERNEL"
python3 tools/test_desktop_storage.py voryael.iso
python3 tools/test_servo_desktop.py voryael.iso --cpus 4
```

Storage Live ISO: `voryael-v0.5.0-nebula-x86_64.iso` (also `voryael.iso`),
SHA-256 `aeaac1b01888c98971c2e924f8374fda2800253d460bfa9f874f11acea9cb743`,
kernel build ID `79032afa1b57e12a1fed97deb1da69149890b587`. Both archive
copies in `/mnt/data/Voryael-files/All-iso/` match. The hardware fallback
is `voryael-v0.5.0-nebula-hardware-x86_64.iso` in that directory. The packaged
Browser ELF and notices archive match the fallback byte-for-byte.

## Stage: xHCI and NVMe

Local `overhaul/rebirth`, **Voryael v0.5.0 — Nebula**. The baseline was
the core Live ISO, SHA-256 `bd9f11991f38561a2189a74eda36c1fdf3fa62dea4d891fc1416d0a3f217fd57`.
Before driver changes the locked build/tests, ATA desktop storage, UHCI
pointer and four-vCPU Servo tests passed. The core fallback is preserved as
`/mnt/data/Voryael-files/All-iso/voryael-v0.5.0-nebula-core-x86_64.iso`.

### Upstream driver review

These are source review pins; no Linux driver, upstream source file, Cargo
dependency, or modified upstream hardware driver ships from this audit.
The new code reuses Voryael's PCI configuration access, frame pool, native
input, filesystem `BlockDevice` and v5 formatter. The candidates' tests
were inspected, not run or counted as hardware results.

| Source pin | Code, matches and dependencies | Tests, licensing and decision |
|---|---|---|
| [redox-os/drivers](https://github.com/redox-os/drivers/tree/20ffe4d7f4a85b7cc1f59495d7e6e355fed4cb06) | `usb/xhcid/config.toml` matches `0c:03:30`; reviewed `src/xhci/{ring,trb,context,device_enumerator,irq_reactor}.rs`. `initfs.toml` selects `storage/nvmed` for class/subclass `01:08`; `src/nvme/{queues,identify,cmd}.rs` implement command and identify paths. Both daemons require `pcid`, Redox syscalls/events and `common`; NVMe additionally uses `driver-block`, `partitionlib` and its executor. | xHCI `context_size` tests 32/64-byte layouts; no equivalent I/O acceptance test in the inspected NVMe source. Reviewed driver files carry no overriding license header or nested license; root MIT, Redox OS 2017. Independent implementation avoids importing scheme/daemon and DMA ownership machinery. |
| [brianmayclone/anyos](https://github.com/brianmayclone/anyos/tree/36f395bde2e9ad527e42374b2aa68167d49f4feb) | `kernel/src/drivers/usb/mod.rs` dispatches `prog_if=30h` to `usb/xhci.rs`; `pci_drivers.rs` matches `80ee:4e56` and `01:08` for `storage/nvme.rs`. Drivers directly depend on anyOS PCI, physical allocation, virtual mappings and class drivers. The kernel manifest also has CoreFS path dependencies, Serde and bincode. | No embedded unit tests in the two driver files. The NVMe source's VirtualBox/QEMU comment is an upstream claim. No overriding license in these files; root MIT, Christian Moeller 2024–2026. No source or patches reused for this stage; the existing anyOS notice for the earlier Wi-Fi work remains. |
| [rcore-os/virtio-drivers](https://github.com/rcore-os/virtio-drivers/tree/bd4e84647b620c12322363b8d85f3a6adb79bb02) | `src/transport/pci.rs` matches vendor `1af4`, transitional block `1001` and modern IDs offset from `1040`; `src/device/blk.rs` requires a VirtIO transport/HAL and virtqueues. Manifest includes `safe-mmio`, `zerocopy`, `bitflags`, `enumn`, `thiserror` and optional `embedded-io`. | Fake transport block read/write/flush and PCI ID/BAR tests. Reviewed files have no overriding license; root/package MIT, rCore Developers 2019–2020. Optional virtual backend deferred. No virtio device is used as evidence for NVMe or xHCI. |

### QEMU acceptance

`tools/test_hardware.py` uses QEMU 11.1.4 PCI models and private raw files,
without host block-device passthrough. It boots a test menu with the **kernel
extracted from the packaged ISO** so it can select the exact NVMe BDF/NSID.
It also boots the **unmodified packaged ISO** as USB optical media with ATA.

| Path | Observed result |
|---|---|
| PCI/interrupts | `qemu-xhci` used MSI-X; `nec-usb-xhci` accepted keyboard input with MSI only. Interrupt counters advanced. With MSI/MSI-X disabled, xHCI still processed completions by polling. |
| Input and hotplug | Two cycles of QMP add/remove for a boot keyboard and mouse yielded actual transfer reports on both slots. Unplugging with Shift held left the fallback shell able to receive lowercase text. A keyboard on an external USB2 hub drove the installer. |
| Installer source and destination | Firmware booted the USB CD. The guest then issued bulk-only SCSI reads through its own xHCI rings, read the ISO9660 root and checked `KERNEL.BIN` for ELF magic. Installer confirmation saved `/boot/ZENITH.CONF`. This wizard saves a manifest; it does not install a bootloader or copy an OS image. |
| NVMe | Admin Identify and queue setup, first/last LBA reads, out-of-range rejection, actual filesystem writes and flushes. After clean shutdown/restart and a separate cold boot, the v5 counter advanced and the manifest bytes persisted on namespace 2. Namespace 1 of the same controller and the simultaneously attached ATA image retained their original SHA-256 hashes. |
| Failure cases | A 4 KiB namespace was rejected; an absent selected PCI function did not fall back to ATA. QEMU block throttling caused a guest NVMe command timeout without further writes, and a USB transfer timeout with the PS/2 shell still usable. An unsupported tablet did not prevent boot. A zero-filled NVMe image remained byte-identical. |

### Reproduction and scope

```sh
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
cargo build --workspace --locked
cargo test --workspace --locked
make -C kernel image-limine BUILD_DIR="$TMPDIR/hardware/obj" \
    LIMINE_IMAGE="$TMPDIR/hardware/kernel" 'CARGO_BUILD_FLAGS=--locked --features native-run'
/usr/bin/python3 tools/test_hardware.py "$TMPDIR/hardware/kernel" --live-iso voryael.iso
```

Final locked build and all 52 workspace tests passed. Four-vCPU Servo
covered launch, HTTP, DOM input, download, SQLite profile and cold restart;
the same desktop suite also passed with an xHCI keyboard/mouse and NVMe
storage using a temporary copy of the Live menu with `disk=nvme@00:04.0/1`.
Core regressions passed on 1/2/4/8 vCPUs, including IPC and panic reports.
Desktop polish, UHCI pointer and ATA storage/preservation suites passed;
the guest WebView validated an HTTPS redirect and rejected untrusted,
wrong-name and expired certificates. Native v1 and `runelf` suites passed.
A disposable old ZenithOS disk preserved notes and both preference formats
through rollback. The four-vCPU OVMF Live ISO and separately linked PVH
kernel reached the shell; PVH recovered its expected demand page. BIOS and
UEFI disk-image builders produced new images in a private directory; both
booted and mounted their host-initialized v5 volumes under QEMU snapshots.

Live ISO: `voryael-v0.5.0-nebula-x86_64.iso` and `voryael.iso` in the
project and `/mnt/data/Voryael-files/All-iso/`, SHA-256
`67a230d8faec8f1de44e7b1c670421a30a125f0d50fbfc70882e1d97a54037fb`.
Kernel build ID `0b1106baa3f204552a9e17ed00c8e25818a73d41`. Browser ELF
and notices were reused from the verified core build: the cache-key change
was a test fixture change only. Stage logs and extracted ELF are under
`/tmp/opencode/hardware/`. No release or version change.

Physical xHCI and NVMe remain **unverified**. This implementation uses the
first xHCI controller, up to 8 device slots, one supported interface per
device, one external USB2 hub level (up to 15 ports), and read-only BOT LUN
zero. No UAS, isochronous transfers, general optical filesystem mount or
SuperSpeed hub support. NVMe uses one explicitly selected 512-byte namespace,
4 KiB DMA pages, one I/O queue pair and one outstanding command. A fatal
timeout disables the controller and retains DMA ownership until reboot.
No multiqueue scaling, runtime reselection, DMA remapping or INTx routing
for these two drivers. All tested devices and disks were emulated. No later
stage has been started.

## Stage: core architecture

Local `overhaul/rebirth`, Voryael v0.5.0 — Nebula. This stage uses the
uncommitted rebrand/AX200 tree as its baseline. No release, dependency,
filesystem format or native v1 syscall number was changed.

### Baseline and fallback

The preserved pre-core Live ISO is
`/mnt/data/Voryael-files/All-iso/voryael-v0.5.0-nebula-rebrand-x86_64.iso`,
SHA-256 `c37c6d0915e0d46c24579e8ebb66520630780c54eb41e1f31fb58c896d5a3495`.
Before the core edits, locked workspace build and tests (52), desktop
polish and the Servo desktop suite passed. The v1 system-info ELF was
also rerun against the kernel extracted from this exact ISO. The temporary
baseline wrapper's final `tail` invocation failed *after* the two GUI
suites exited successfully; both individual logs contain their PASS lines.
Staged kernel outputs kept the pre-existing `kernel/kernel-limine.bin`
at SHA-256 `d2b34bb9d400f04635f2bf8ea513aa3c6efedd68dc1353e7f4899f6a6d0b8034`.

### Source and license review

Shallow checkouts in `/tmp/opencode/core-stage/` were inspected at these
commits. They are review pins, not build dependencies. No upstream source
files were vendored and the upstream test suites were not run.

| Upstream / revision | Files, dependencies, tests and decision |
|---|---|
| [Asterinas](https://github.com/asterinas/asterinas/tree/7e0f2a14ff52457620948830f3c556787a7e1063) | `ostd/src/mm/frame/allocator.rs`, `mm/tlb.rs`, `sync/spin.rs` and `arch/x86/boot/smp.rs` carry MPL-2.0 headers. Frame metadata, per-CPU pinning and IRQ guardians tie them to OSTD; manifest includes `bitvec`, `bitflags` and arch support. Reviewed frame allocation/clone/drop ktests in `mm/frame/test.rs`. No code import; Voryael uses its own exclusive frame and bounded bitmap. |
| [Hermit kernel](https://github.com/hermit-os/kernel/tree/b000feb57e141eaf58d85aafa12ffdf43968bd60) | `src/arch/x86_64/start/smp.rs` switches to Hermit's task stack; `src/scheduler/mod.rs` implements feature-dependent time slices. `tests/thread.rs` uses its spawn/futex/join syscalls. Reviewed files under the MIT OR Apache-2.0 package licenses; stack/config, scheduler and `x86_64` dependencies make direct adoption unsuitable for Limine and the existing interrupt frames. |
| [Redox kernel](https://github.com/redox-os/kernel/tree/85743b656f69ced98f0236d08f284ef12f2620ab) | `src/context/mod.rs` and `src/scheme/pipe.rs` under the root MIT license: per-context resources, checked user slices, wait conditions and peer-close handling. Dependencies include `redox_syscall`, `rmm` and `hashbrown`. No standalone pipe acceptance test in the reviewed module. No scheme or syscall code copied; a two-process QEMU fixture checks the local ABI. |
| [gimli](https://github.com/gimli-rs/gimli/tree/f9cd7cbe00846557ff361d73c9b378a505544536) | `src/read/cfi.rs`, its malformed/truncated CIE tests and `tests/parse_self.rs`. The read-side supports DWARF CFI with feature-dependent storage; the package is MIT OR Apache-2.0, with optional `fallible-iterator`. Do not parse DWARF in the panic path. Use the existing host `addr2line` against the matching ELF; no gimli crate added. |
| [rust-osdev x86_64](https://github.com/rust-osdev/x86_64/tree/0db02ef3dd39b8e9aba646df16c8492f476631be) | `src/structures/paging/frame_alloc.rs` requires uniqueness and ownership before deallocation; `src/instructions/tlb.rs` provides local invalidation, not cross-CPU acknowledgement. Reviewed package MIT/Apache-2.0 terms, `bit_field`/`bitflags` dependencies and `testing/tests/interrupt_handling.rs` test coverage. Retain the existing assembly entry and independently implement the small local primitives. |
| [Limine protocol](https://github.com/Limine-Bootloader/limine-protocol/tree/877c2d4c50e170575f8b8e7fbf7b8fa89b1dc157) | `include/limine.h` (0BSD) and `PROTOCOL.md`: MP IDs, x86 response/CPU layouts, AP argument and release-store handoff. Protocol layout only; existing Limine distribution and notices retained. |

### Implemented and exercised

- Checked MADT and Limine MP topology, AP entry, private guarded stacks,
  local-APIC timer switches and directed IPIs. Secondary CPUs run kernel
  jobs on a shared root; normal native main-stack initialization uses the
  same workers. The desktop scheduler, drivers and user contexts remain
  pinned to the BSP. `nosmp` bypasses AP release.
- Physical frames are zeroed, exclusively owned and reclaimable. The
  allocator uses the boot memory map and an IRQ-masked lock; exhaustion is
  a returned failure. The Browser's larger contiguous reservation, TLS,
  thread and anonymous-mapping ABI are preserved. User roots never run
  on APs; the mutable shared kernel scratch PTE requires an acknowledged
  shootdown on every online AP before frame reuse.
- [`ipc-pair`](native-app-abi.md#paired-service-entry-ipc-pair) runs two
  independent CPL3 address spaces. The test ran against the same executable
  loaded twice: isolated private words, invalid handle and pointer denial,
  guard-crossing buffer rejection, FIFO full/retry, 256 round trips,
  blocking wakeup, peer EOF, RW/RO shared-page permissions and fault
  termination. The protection fault reported CPL 3, error 7; the surviving
  process exited 0 and the guest reached its shell.
- Kernel faults and panics use a bounded, allocation-free serial path.
  Injected `ud2` reported vector 6, CS, flags, code address and the linked
  build ID. The Rust panic omitted its canary argument and returned four
  code addresses; host `addr2line -Cfe` resolved them to `crash::panic`,
  `rust_begin_unwind`, `panic_fmt` and `kernel_main`. No memory dump or
  persistence. The PVH test still recovered its one expected page fault
  and read `0xdeadbeef`.

| QEMU TCG vCPUs | Online IDs | BSP frame cycles | Each AP: worker 0 / worker 1 cycles | Timer switches / remote invalidations per AP |
|---:|---|---:|---:|---:|
| 1 | 0 | 512 | — | — |
| 2 | 0–1 | 512 | 512 / 512 | 4 / 3 |
| 4 | 0–3 | 512 | 512 / 512 | 4 / 3 |
| 8 | 0–7 | 512 | 512 / 512 | 4 / 3 |

The two rounds rendezvous across all worker contexts before completing.
Each iteration allocates, checks/cycles a frame and reads the current
shared mapping. Counts measure actual guest work, not host throughput.
The frame pool was also exhausted and reclaimed on each boot. An OVMF
4-vCPU Live boot reported four online CPUs. Four-vCPU `nosmp`, safe
graphics and text recovery boots reached their prompts on the BSP; so
did the separately linked PVH kernel.

### Reproduction and artifacts

From the repository root, with the local QA Python packages on the path:

```sh
export PATH="$PWD/target/servo-qa/port-dev/qa/bin:$PATH"
export PYTHONPATH="$PWD/tools:$PWD/target/servo-qa/port-dev/qa/lib/python3.11/site-packages"
export TMPDIR=/tmp/opencode PYTHONDONTWRITEBYTECODE=1
cargo build --workspace --locked
cargo test --workspace --locked
./build_iso.sh
mkdir -p "$TMPDIR/core-stage"
make -C kernel image-limine LIMINE_IMAGE="$TMPDIR/core-stage/recheck.bin" \
    'CARGO_BUILD_FLAGS=--locked --features native-run'
python3 tools/test_core.py "$TMPDIR/core-stage/recheck.bin"
/usr/bin/python3 tools/test_zenith_app.py
/usr/bin/python3 tools/test_native_run.py
/usr/bin/python3 tools/test_servo_desktop.py voryael.iso --cpus 4
/usr/bin/python3 tools/test_desktop_polish.py voryael.iso
```

Final locked build and all 52 workspace tests passed. The core matrix used
the kernel extracted from the built ISO. Native v1 ABI, invalid opcode,
memory, networking and `runelf` static/dynamic/missing-library tests passed.
The packaged Browser ELF, notices and welcome document matched the prior
ISO byte-for-byte. The guest WebView followed an HTTP→HTTPS redirect and
rejected untrusted, wrong-name and expired certificates. The four-vCPU
Servo desktop suite passed guest HTTP, DOM input, tabs, maximize,
download/cancel, SQLite persistence, restart and reduced motion. The
desktop polish suite passed settings, focus, Explorer and Monitor checks.
The legacy data
disk fixture retained its note and preferences through read/write and
rollback. Only disposable disks and firmware variables were used.

**Core Live ISO:** `voryael-v0.5.0-nebula-x86_64.iso` and `voryael.iso`
in the repository and `/mnt/data/Voryael-files/All-iso/`, SHA-256
`bd9f11991f38561a2189a74eda36c1fdf3fa62dea4d891fc1416d0a3f217fd57`.
Kernel build ID: `477e36e83a42d6662eacffe2d78c87aced7a3e85`.
Desktop capture: `/mnt/data/Voryael-files/photos/voryael-core-4cpu-desktop.png`.
Run logs and matching ELF: `/tmp/opencode/core-stage/`.

### Boundaries and next action

This is bounded kernel SMP, not unrestricted migration. No IOAPIC device
IRQ distribution, CPU hotplug, general-purpose migratable user run queue,
PVH AP trampoline, or independent double-fault/IST stack. Guard-page
overflow of a kernel interrupt stack is not guaranteed to produce a
report. No independent x2APIC or physical-machine result. Boot tables are
limited to 64 enabled MADT records, four-level paging, and eight online
CPUs. The frame allocator uses one usable span, not every RAM region.
IPC is a boot-granted pair, not a desktop service registry. The existing
kernel ELF still has a writable/executable supervisor LOAD segment;
user ELF mappings enforce W^X. No system disk or release was updated.
Next action: review this boundary and its
regressions before extending task migration or the service ABI.

## Stage: Voryael rebrand

Branch: `overhaul/rebirth`, created at
`d2ead5fcda40e2b7a6b92a2c661464f31565feac` from `development/v0.5.0`.
The uncommitted AX200 discovery and firmware-file work came forward with the
branch. Development identity is **Voryael v0.5.0 — Nebula**.

### Completed

- Renamed the boot menu, splash, Kernel, terminal, UI, Search, Settings, About,
  Installer, Graphics and SDK presentation. Browser, Control Center, Afterglow,
  Nebula and the existing art keep their names or appearance. Updater and
  Packages have new names in the architecture and roadmap but no implementation.
- Renamed the five product-prefixed workspace packages to `voryael-*`, updated
  consumers and the root lockfile, and removed the unused nested kernel lockfile.
  Registry packages, versions and dependency sources are unchanged.
- New ISO names use `voryael-` with a `voryael.iso` alias. The ISO contains BIOS
  and UEFI El Torito entries, with graphical, safe graphics and text recovery
  modes. The separate BIOS and UEFI disk images keep their existing layouts.
  Builds stage generated kernels away from the original tracked kernel image.
- `voryael.prefs` takes precedence. If absent, Voryael reads the old
  `desktop.prefs` record. The first explicit save writes the new path and
  leaves the original intact for rollback. The Browser profile is unchanged.

### Provenance and notices

No new third-party Rust source or workspace dependency was imported.

| Component | Pinned input and treatment |
|---|---|
| Limine | The tested Arch package is `limine 12.11.3-1`, upstream tag `v12.11.3` at `7166c8600f2aba95b4ea171f4cf4131515f8ea1e`. Uses the unmodified packaged BIOS and UEFI binaries, including `limine-uefi-cd.bin` for the additional ISO boot entry. Limine is BSD-2-Clause; its shipped `COPYING` and `3RDPARTY.md` accompany new media, including upstream's notes on the legacy OSDev VGA attribution. |
| Servo and Stylo | Servo `394406230be6aacf7afc13a622a3ab27076c0c60` and Stylo `9ff55800b10ca9ba9174b81b175a53bf7cf50369`, MPL-2.0 for the existing modified files. Browser uses the existing native executable and `NOTICES.ZIP`. Its [source and license inventory](../userland/browser/servo/SOURCE.md) records modified files and licenses. No rebrand changes were made to the upstream patches. |
| Browser toolchain | Existing Rust `1.100.0` standard-library patches (MIT/Apache-2.0), Picolibc `2ae376c6cdf4fef90ca2388ecf7a07457fa63cff` (its `COPYING.picolibc`), LLVM `392dfff97d29b59d77e5cac6d4b6ef2585fe7117` (Apache-2.0 with LLVM exception for the runtime). Dependencies and applicable notices remain in the pinned build and Browser archive. |
| anyOS and Intel firmware | Existing PCI candidate IDs from MIT-licensed anyOS `36f395bde2e9ad527e42374b2aa68167d49f4feb`. Unmodified AX200 firmware from `linux-firmware-intel 20261124-1`, under Intel's separate binary redistribution license. The exact IDs, source limitations, hash and notices are tracked in [Wi-Fi bring-up](wifi.md). |

### Compatibility and historical names

- Published ZenithOS release names, download links, images, Git tags,
  release notes, archived screenshots and original artwork filenames remain.
- Voryael FS v5 retains its magic, journal, directory and extent formats,
  disk offsets and existing volume identifiers. The installer still writes
  `/boot/ZENITH.CONF` with the legacy `root=zenith-fs` identifier.
- The native v1 syscall ABI, `zen_*` C declarations, `zenith.h`,
  `zenapp` and its grant flags, `x86_64-zenith` port target, and `/home/zenith`
  in the separate `runelf` experiment stay compatible. `voryael.h` and
  `voryael-app` are the new entry points. `install` and `voryael-install`
  both open the same wizard. The release-title syscall now returns Voryael.
  The Browser's platform source paths, C macros, Rust cfgs, build/probe
  names, and `tools/test_zenith_app.py` also retain their existing identifiers.
- `ZENITH_FB_FLIP` and `ZENITH_ISO_ARCHIVE_DIR` are accepted as fallbacks.
  The display configuration tool accepts both old and new menu titles. The
  mock ACPI header in the driver framework retains its six-byte `ZENITH`
  fixture OEM ID; it is not the live kernel's firmware detection.

### Acceptance results

Baseline ISO SHA-256:
`33ce49ca42836c0f151c97f5bad6d4e3d5d951727be5beed6cfd55ba9e5049c2`
(local Wi-Fi-stage build). Before edits: `cargo build --workspace --locked`,
`cargo test --workspace --locked`, `test_desktop_storage.py` and
`test_servo_desktop.py` passed. The previous BIOS and UEFI disk images also
preflighted to `zenith>` using QEMU snapshots.

**Gate passed.** The final package repeated the locked build, all 52
workspace tests, BIOS and UEFI boots from both the Live ISO and disk images,
prior-release disk and preference migration, and the 512 MiB native Servo
desktop suite. The storage suite preserved an unrecognized disk byte for
byte. The packaged ISO's safe graphics and text recovery entries and the
separately built direct PVH fallback reached the shell. The packaged Browser
also loaded `https://example.org/` using guest Ethernet and TLS.

`test_native_run.py` and `test_zenith_app.py` passed, including both native
boot selectors and process-owned TCP. `test_wifi_discovery.py` passed all
three firmware intake cases. `test_desktop_polish.py` passed, and
`test_nebula_desktop.py --previous zenithos-v0.4.1-aurora-x86_64.iso` verified
the older v4 desktop preference record as well as PS/2 and USB input.

The final Live ISO SHA-256 is
`c37c6d0915e0d46c24579e8ebb66520630780c54eb41e1f31fb58c896d5a3495`.
The versioned ISO and `voryael.iso` alias match in the repository and
`/mnt/data/Voryael-files/All-iso`. The Browser executable, notice archive,
home page and wallpaper were compared byte-for-byte against the baseline.
The packaged Limine and Wi-Fi notices and firmware matched their source files.
The repository URL override and release-title metadata were checked directly.

Reproduction from the repository root (the previous ISO must be kept separate):

```sh
cargo build --workspace --locked
cargo test --workspace --locked
./build_iso.sh
./build_image.sh
./build_uefi_image.sh
python3 tools/test_rebrand.py zenith.iso zenith.img zenith-uefi.img \
    voryael.iso voryael.img voryael-uefi.img
python3 tools/test_desktop_storage.py voryael.iso
python3 tools/test_servo_desktop.py voryael.iso
python3 tools/test_native_run.py
python3 tools/test_zenith_app.py
python3 tools/test_wifi_discovery.py voryael.iso
python3 tools/test_desktop_polish.py voryael.iso
python3 tools/test_nebula_desktop.py voryael.iso \
    --previous zenithos-v0.4.1-aurora-x86_64.iso
```

Tests use disposable raw disks or QEMU snapshots, OVMF, and SeaBIOS. There
is no physical hardware or wireless link verification for this stage. No
website source was present; the in-tree wiki is maintained here.

### Remote rename checklist — completed

1. The owner approved the slug `Voryael`; the host repository was renamed and
   `origin` now points at `https://github.com/18zrr/Voryael.git`. Historic
   tags, assets and the previous release keep their original names.
2. Verify redirects for old clone, wiki and release/download URLs after any
   rename. Preserve historic tags and asset filenames; do not rely on a
   redirect without testing it.
3. Configure the new URL with `VORYAEL_REPOSITORY_URL` as needed, or change
   `workspace.package.repository` once the move is verified. Check it with
   `python3 tools/release_metadata.py repository`; this does not change `origin`.
4. With separate authorization, update Git remotes, CI/webhooks, Pages and
   active documentation links. Verify a fresh clone, tags and historic downloads
   before publishing any new artifact.

Next action: review the completed rebrand and test record before authorizing
any remote work or later Rebirth stage.
