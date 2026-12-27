# Voryael v0.7.1 — Pulsar

## Advanced Kernel Overhaul

- [DONE] Added native `vor_thread_usage()` for live and unjoined threads
  in the caller's process. Kept final counters through failed join copyout.
- [DONE] Fixed a test race that could replace a page before the intended
  IPC receive had blocked. Revocation tests now check wait admission.
- [DONE] Fixed idle CPUs left behind by overlapping thread affinity masks
  in boot programs and fork families. Added a 32-CPU placement regression.
- [DONE] Reduced boot memory by allocating AP interrupt tables at admission
  and leaving unused BSP worker slots unmapped. Restored the 159 MiB
  NVMe/xHCI login test with the existing password hashing parameters.
- [DONE] Fixed a native `wait_u32` race: a competing wake could claim
  an already expired wait before the next timer sweep.
- [DONE] Added x86-64 `SA_SIGINFO` delivery in the ELF runner, including
  sender data, a sanitized register snapshot and nested alternate stacks.
- [DONE] Extended allocation for dense anonymous writes with sufficient
  free memory. Kept the 64 KiB fault limit for processes with swap to
  preserve resident counts and page-out eligibility.
- [DONE] Extended local CPU elections to eligible compute families and
  multithreaded ELF programs. A late CPU sees a pending stop. Exited ELF
  slots no longer make a single survivor eligible for longer turns.
- [DONE] Aligned pipe buffers and restored the starting offset on drain.
  Added regression coverage for wrapped transfers and failed vector I/O.
- [DONE] Added ELF `futex_waitv` for up to 128 words. Requeue preserves
  original indices; wake, interruption and timeout remove sibling waits.
  Fixed premature absolute timeouts and a race when a wake follows an
  already expired futex wait.
- [DONE] Added bounded queued signals within one ELF launch. Realtime
  events retain their values in FIFO order per signal and target.
  Failed synchronous copyout leaves the event pending.
- [DONE] Fixed partial background dispatch across a timer interrupt.
  Ready foreground pipelines now resume after desktop service without
  spending a turn in the idle task. Added forced timer crossings in a
  disposable installed-system test.
- [DONE] Reduced USB polling in software standby. The kernel checks
  completion memory on each wake and checks a quiet controller every
  250 ms. Added tests for reconnect, fresh input, loss of PCI decoding
  and retention of DMA pages when shutdown cannot be confirmed.
- [DONE] Fixed empty crash traces when compiler locals crossed a page.
  Panic tests compare the persisted and printed offsets and symbolize
  the initial return address.
- [DONE] Added bounded CPU-local elections and a shared absolute launch
  budget. A sleeping process and its descendants now stop at the same
  deadline. Short scoped waits can park the boot CPU until an AP finishes.
- [DONE] Added native zero-page reclamation and explicit profile refresh.
  Successful refresh revokes stale destinations. Failed reads, truncation
  and rejected dirty refreshes preserve the old view.
- [DONE] Extended the ELF runner with `select`, `pselect6`, signal waits,
  conditional futex wakes, thread-style `clone3`, nice values, descriptor
  flag controls, vector offsets, memory advice and prefault rollback.
  Added regression coverage for alias cleanup at the epoll watch limit.
- [DONE] Let paired IPC children run independently of their parents.
  Fixed starvation between families pinned to the same CPU. Cancellation
  and parent teardown now charge the final slice before releasing the process.
- [DONE] Added ELF readiness queues, descriptor timers, pipe size queries,
  shared anonymous pages and `memfd` seals. Fixed split counter reads on
  bad destinations and absolute realtime timers that started before boot.
- [DONE] Reduced stack and sparse mapping allocation. Fork can share a
  single frame directly. Dense first writes can use an aligned 64 KiB run.
  Kept the sparse fallback, checked reservations and frame reserve.
- [DONE] Added high-resolution QEMU vCPU runtime accounting and retained
  the original tick counts alongside suspend measurements.
- [DONE] Removed repeated path walks from native profile operations while
  keeping replacement, permission and alias checks. Installed pipelines
  select the active package set once per command. NVMe can read both
  nonadjacent receipts with one submission and return them in caller order.
  Added [paired profile and launch measurements](docs/overhaul-progress.md#profile-access-and-application-launch).
- [DONE] Added installed background pipelines, group weights, affinity,
  stop/resume, foreground transfer, waits and cancellation. The broker
  collects concurrent stages in order and retires jobs at session boundaries.
- [DONE] Moved installed dock order, tiling, overview and panel geometry
  into a bounded user process. Retained Afterglow rendering, local recovery,
  six wallpapers and closed Terminal at graphical startup.
- [DONE] Added a launch-private writable `/tmp`, working directories,
  descriptor limits, sparse snapshots, exclusive mappings, signal stacks,
  futex requeue and non-PI owner-death handling to the ELF experiment.
  Fixed `lstat` argument selection, reduced descriptor limit enforcement,
  clone output preflight and tagged self-links during robust-list cleanup.
- [DONE] Added coherent, non-executable shared views of full `/tmp` and
  `memfd` pages. Descriptor I/O handles overlapping aliases. Futex requeue
  tracks the destination mapping through revocation. Failed fixed replacements
  preserve the original bytes and permissions.
- [DONE] Added demand-zero stacks, sparse paging metadata, versioned paging
  recovery, multiple storage workers and ordered cancellation before claim.
  Grouped adjacent JBD2 writes and streamed up to eight NVMe commands
  while retaining the flush boundaries.
- [DONE] Charged fast queries against the dispatch budget, reduced redundant
  timestamp reads for synchronous calls, saved all AVX high halves and
  parked APs at the periodic worker admission barrier.

### Earlier Pulsar kernel checkpoints

- [DONE] Added shared-address-space parallel execution, per-CPU scheduling,
  affinity, migration, preemption, acknowledged TLB invalidation and
  dynamically sized process and thread records. Native boot applications
  can fork with copy-on-write, exchange messages, share selected segments
  and wait on children. See the [ABI](docs/native-app-abi.md).
- [DONE] Added sparse page tables, a growing guarded kernel heap, sized
  compositor buffers and 4 KiB private pages. Added file snapshots,
  conditional writeback, clean ext4 cache reclamation and optional
  authenticated paging. Paging is disabled by default.
- [DONE] Reduced contention when there are fewer frame banks than CPUs.
  Added a 96 MiB, 32-vCPU regression and checks for a busy low DMA bank,
  allocation fallback and sparse bank assignment.
- [DONE] Added relocatable kernel and program loading, guarded kernel
  stacks, AMD-Vi on supported virtual Q35 machines, interrupt-driven
  storage waits and cancellable file and TCP completion tickets.
- [DONE] Fixed dropped xHCI key events during slow device operations,
  invalidation of open descriptors by lookup cache turnover and stale
  document saves after replacement. Foreground jobs yield to the desktop
  and release their grants on cancellation and lock.
- [DONE] Batched Ethernet notifications and moved the diagnostic echo
  service behind `net-echo` on non-account boots. Fixed loss of datagrams
  in eight-packet bursts. Reduced wake IPIs for back-to-back AP requests,
  kept short exchanges local and added cross-CPU heap stress tests.
- [DONE] Added dynamic TCP, DNS and profile handle tables, configurable
  limits and `vor_tcp_poll` for up to 256 watches. Kept the original mask
  wait. DNS resets invalidate old tickets before their slots can be reused.
- [DONE] Removed the eight-adapter, 64-record and single-leaf MMIO limits.
  Derive the VT-d domain range from hardware and allocate translation
  tables per requester. Verified 18 simultaneous domains on virtual Q35.
- [DONE] Reuse foreground surface buffers and combine changed rows at the
  next desktop refresh. Terminal input no longer forces a synchronous
  desktop repaint per character.
- [DONE] Bound graphical key requests to the PID of a committed surface.
  Corrected nested editor input when a Terminal pipeline also waits for
  keys. Preserve rejected Explorer drafts and queued transfers. Revalidate
  download directories and document identities on the original mount.
- [DONE] Added `cpustat`, topology-aware placement, guarded CPU frequency
  probes, read-only ACPI sensor evaluation and software S0 suspend. Require
  fresh wake input and original-account authentication on installed systems.
  Prevent held keys and pointer buttons from crossing session boundaries.
- [DONE] Fixed USB hub enumeration, HID queue starvation and stale Live
  storage access after replacement. Reject ambiguous disk routes. Drain
  controller DMA before reuse and quarantine unconfirmed stops. Added
  owner-controlled Ethernet rescan and limited i440FX hotplug.
- [DONE] Added fallible admission for mounts, pipe endpoints, tickets,
  shared backing, ext4 lookup grants and credential hashing. Retain the
  desktop on a refused resize and provide a recovery console when the
  initial compositor allocation fails.
- [DONE] Removed the recurring fourth-tick broker return for solitary
  native boot programs. Retained the absolute execution deadline. See
  [paired benchmark results and regressions](docs/overhaul-progress.md#paired-post-ext4-measurements).
- [DONE] Rebuilt and verified the [development Installer and Live media](docs/filesystem-overhaul-progress.md#pulsar-kernel-media).
  Verified seven disposable installations, interrupted-copy recovery
  under KVM and TCG, Linux ext4 interchange and both firmware menus.
- [DONE] Passed all 204 combinations of 17 concurrency tests, six vCPU
  counts and two QEMU accelerators. Verified [32-thread scaling](docs/overhaul-progress.md#same-process-scaling)
  at six CPU counts and two start patterns. Checked 56 stopped profiles
  after installed ATA and NVMe benchmarks. Confirmed five flushes per
  replacement and a drop from 112 to 14 ATA writes. Completed 1,024
  four-stage pipelines in one authenticated [Terminal session](docs/visual-overhaul-progress.md#repeated-foreground-launches).
- [DONE] Measured [aggregate vCPU time](docs/overhaul-progress.md#cpu-time-for-fixed-work)
  and elapsed time over 42 additional boots. Rechecked [power and device
  failures](docs/overhaul-progress.md#power-topology-and-failure-recovery)
  on the packaged Live kernel, including ten cold ext4 recoveries.
- [DONE] Added `tools/test_family_load.py` to exercise COW, TLS, migration,
  shared waits, IPC and quota reuse in one workload. The [12-guest
  run](docs/overhaul-progress.md#repeated-process-families) completed
  99,577 batches and recovered all initial free frames. Five follow-up
  boots added 66,405 complete batches.
- [DONE] Traced [system call accounting](docs/overhaul-progress.md#trap-accounting-cost)
  over eight TCG boots and measured a separate userspace clock control
  over 28 KVM boots. [PARTIAL] The compatibility pipe regression remains.
- [PARTIAL] See the [development evidence](docs/overhaul-progress.md#advanced-kernel-overhaul)
  for exact QEMU configurations, ABI limits and remaining work. Physical
  device support is unverified.

## Installer performance

- [DONE] Extended the development GPT layout to 2 TiB with 512-byte
  sectors, including automatic and manual profile splits. Fixed ATA
  identification of larger disks and added LBA48 transfers.
- [DONE] Added `FRESH` for known new blank disks and preserved `ERASE`
  for exhaustive checking. Bound retry to the confirmation word and
  restricted profile creation to verified ranges.
- [DONE] Removed duplicate profile scans. Added native lazy ext4 groups,
  batched ATA/AHCI/NVMe I/O, concurrent media inspection, phase estimates
  and a [QEMU benchmark](docs/filesystem-overhaul-progress.md#installer-performance).

## Final ext4 Migration

- [DONE] Made native ext4/JBD2 the sole primary filesystem. Removed the
  previous driver, account and raw package fallbacks, format tools, obsolete
  fixtures and Cargo dependency. Kept the FAT32 ESP and external mounts.
- [DONE] Added sparse RAM Live and Try profiles, explicitly selected
  persistent USB storage, disconnection checks and new-file provisioning.
- [DONE] Added account links, octal modes, bounded positional writes,
  sparse Explorer copies and per-mount cache counters. Fixed invalid
  extent-child handling and protected application storage against aliases.
- [DONE] Added checked offline repair on copies of stopped installations.
  Detect declined `e2fsck` fixes even when its exit code is zero.
- [PARTIAL] Offline conversion is limited to eligible stock installations.
  Fixed a missed enrollment check when the update manager had only created
  host state. Preserve the source, its `.updates` directory and the backup.
  See [verification and limits](docs/filesystem-overhaul-progress.md).

# Voryael v0.7.0 — Pulsar

## Kernel

- [DONE] Increased the tested CPU limit from 8 to 32. Added per-CPU
  privilege and double-fault stacks, extended register state, IOAPIC
  routing, weighted preemption, affinity and parallel foreground jobs.
- [DONE] Added multi-region physical allocation, reclaiming slabs, lazy
  anonymous mappings, private service COW and checked supervisor aliases.
  Added process leases, FIFO waits, asynchronous profile reads and IPC
  events. Extended [ABI v1](docs/native-app-abi.md) without renumbering calls.
- [DONE] Fixed early xHCI interrupt setup, doubled IOAPIC timer delivery,
  writable text aliases, cache replacement, stale poll deadlines and
  interrupted diagnostic records. Added `kstats`, bounded crash tracing,
  power-button handling and paired NVMe reads.
- [DONE] Recovered an ATA write slowdown found by comparing installed
  ext4 replacements. Kept the JBD2 barriers and added a [repeatable
  disk comparison](docs/overhaul-progress.md#installed-ext4-transactions).
- [DONE] Fixed a [32-CPU timeout](docs/overhaul-progress.md#frame-allocator-contention)
  by distributing buddy zones across independently locked banks. Fixed
  blank file previews in Terminal and removed redundant VGA text
  scrolling when a framebuffer is active.
- [PARTIAL] Intel VT-d works on the qualified QEMU topology. Other
  configurations can report no DMA isolation. See the [development
  report](docs/overhaul-progress.md#kernel-development-report) for
  measurements, compatibility and physical verification gaps.

## Native networking

- [DONE] QEMU VirtIO-Net, E1000 and E1000e, multi-NIC routing, link
  recovery, DHCP and static IPv4. Added Network Settings and Terminal
  diagnostics for the same interfaces used by Browser.
- [PARTIAL] Ported RustOS Intel Gen3 and station code, added pinned
  firmware, masked prompts and encrypted profiles. [Physical Wi-Fi
  acceptance](docs/wifi.md) remains open.

## Native dock

- [DONE] Ported Noctalia's dock snapshot, item ordering, geometry and
  activation logic to Voryael UI. Launchpad and the dock share pins.
  Added direct drag insertion, F6 navigation and per-app action menus.
  Explorer supports grouped, independently owned windows.
- [DONE] Added Settings → Dock with timed preview, local ZP9 preferences,
  motion profiles, neighboring magnification, live frosted and refractive
  finishes, focus-sensitive hiding, source badges and output selection.
- [DONE] Fixed Launchpad remaining behind a foreground job, stale active
  indicators, hover selection changing during zoom and an empty vertical
  tray still drawing its clock. Restored full glass quality after motion.
- [PARTIAL] Browser supplies a live thumbnail. Other window cards show
  public state. Effects run on the CPU; acceleration depends on the display
  backend for presentation. See the [verification record](docs/visual-overhaul-progress.md#pulsar-native-dock).

## Advanced Afterglow

- [PARTIAL] Shared palettes, contrast and RGB editing; software materials,
  motion profiles, font weights, status bar, three independent widget slots,
  floating window snapping and opt-in position saving. Added launcher filters,
  file previews in Search, notification controls and a local-time calendar.
- [PARTIAL] Scoped Settings search, shell tabs, Explorer transfer progress and cancellation, storage
  usage in Monitor, themed Browser navigation and graphical disk inspection.
  Login and lock render separately from client windows.
- [DONE] Read older preferences, VT1 and VI1. New themes save as VT2.
  Corrected split dock text on mixed-scale outputs and stale Launchpad
  pin order after pointer reordering.
  See the [desktop guide](docs/desktop_manual.md) and
  [verification record](docs/visual-overhaul-progress.md#advanced-afterglow--pulsar-working-tree).

## Installer and first boot

- [DONE] Replaced the previous wizard with native Chromium OOBE screen
  bindings and a fullscreen Slint frontend. Added Try Voryael on RAM,
  English/Spanish setup, keyboard testing, time and region, accessibility,
  optional wired DHCP, editable review, per-phase estimates and service logs.
- [DONE] Separated deployment from local account creation. The first boot
  saves credentials, computer name, appearance and automatic Ethernet policy
  before opening the desktop. Later boots authenticate normally.
- [DONE] Added disk-bound Limine entries for NVMe and ICH9 SATA, manual
  profile sizing, template SHA-256 checks and a root-owned installation log.
  Fixed both boot arguments when they share one FAT sector. Offline update
  trials use the installed disk route and validate the saved partition split.
- [DONE] Increased the signed system bundle limit to fit the installed
  first-run kernel on the existing 16 MiB review medium, reserving one
  header sector. Package snapshots still use 480 KiB banks.
- [PARTIAL] Exact interrupted copies can be retried; interrupted credential
  publication can recover to login. See [recovery and remaining limits](docs/filesystem-overhaul-progress.md#installer-and-recovery-guide).

## Native filesystem work

- [DONE] Raised the blank ATA target limit to 50 GiB (51,200 MiB).
  Verified host recovery in the last group of a 51,024 MiB ext4 profile
  and corrected the safe-graphics test's ESP offset for decimal-GB disks.
- [DONE] Extended the previous 5 GiB limit to 16 GiB for new installations.
  Verified recovery in the final group of a 16,208 MiB ext4 profile.
- [DONE] Replaced the exact 192 MiB target check with a 192 MiB–5 GiB
  range for blank ATA disks. Rebuild both GPTs, expand ext4 profiles and
  locate the shifted ESP and root in setup, login and offline updates.
  Added full-disk batched reads and progress during profile verification.

- [DONE] Switched the Pulsar development installer ISO to the six-partition
  template and matching ext4 kernels. Setup assigns fresh UUIDs and creates
  journals on the confirmed target. Preserved the previous v5 ISO by hash.
- [DONE] Added clean ext4 inspection, `fsinfo`, external `umount` and
  copy-only profile export with metadata and SHA-256 verification.
- [PARTIAL] Added JBD2-backed account volumes, cold `fscheck`, desktop
  and Browser storage dispatch, UUID-aware qualification installation,
  explicit teardown and offline boot-update profile checks.
- Fixed v5-only document creation, stale grants after moves, allocation
  exhaustion reported as corruption, journal-block false positives in
  verification and reuse of failed writers.
- [DONE] Verified a separate qualification system root for account records
  and signed package sets, Linux journal replay and copy-based migration of
  stock v5 images with offline checks and disk-only login.
- [BLOCKED] Production replacement and v5 retirement await wider fault
  and enrolled migration coverage. See [verification](docs/filesystem-overhaul-progress.md)
  and [release history](RELEASE_NOTES.md).
