# Project Rebirth progress

## Advanced Kernel Overhaul

**Voryael v0.7.1 — Pulsar** released on 2026-12-27 from `overhaul/rebirth`
at `3e60610` plus the post-ext4 working tree. [WIP] limits and remaining
hardware work remain. Paths below are relative to `target/p071/k2/`.
The 603-file source reference is `../advanced/before.tar` with manifest
`../advanced/before.sha256`. The reference `base/kernel/native.bin`
matches the preceding Live kernel (SHA-256
`0b114011e33858ee54540fecfd55557b2ffb943282e4fdc441b1c4b2c46493a4`).
Keep `base/` and its seven-sample KVM measurements separate from the
experimental kernels and TCG probes. QEMU results cover virtual devices;
physical hardware remains [UNTESTED].

### Current development checkpoint

[WIP] `k4b` was packaged before the installed pipeline correction.
`k4c` tested the scheduler correction separately. `k4d` adds reduced USB
polling during software standby. `k4e` distinguishes runnable foreground
work from input waits. `k4f` and `k4g` extend this work to ELF and
compute families. The earlier `k3z` evidence and failed `k4a` gate
are retained separately. Paths beginning with `b-`, `c-`, `d-`, `e-`, `f-`, `g-`, `h-`,
`i-`, `j-`, `turns-` or `s0-` below refer to `target/p071/k4/`. The kernel remains
monolithic. User execution has bounded independent elections, with the
broker responsible for placement, shared mappings, grants and teardown.

#### Service placement on k4k

[DONE] The host build checked all targets, including `native-run`,
`installed-system` and `installer-media`. `k-build-check-all` passed the
locked workspace build, 286 tests and the separately run FAT recovery
test. `k-bundle-check` verified 886 entries, including 262 locked crates.
The 19 changes relative to `k4j` include the thread snapshots below.
Rebuilding the applications with Rust 1.100.1 produced the same `apps.tar`
and all 43 notice files matched. The ZIP container changed; `loan-apps`
retains the exact earlier inputs for the `k4j` audit.

[DONE] Scoped service batches could take CPUs 0 and 2 for masks 3, 5, 5
and defer the third service while CPU 1 remained idle. The planner now
assigns 1 to the first service and shares 0 and 2 between the other two.
The same search handles paired service children and installed background
jobs. The latter two keep their election order. `loan-algorithm` checked
all 50,625 four-request patterns against independent enumeration after
each admission. A second test moved 31 assignments along a chain and
excluded a CPU held by a deferred worker.

[WIP] Runtime verification requires the heap gate's three actual CPU
results, the competing paired services and the installed foreground
and background tests. The private `--cross-tick` build constrains the
writer to CPUs 1/2 and the first two readers to 1/3. It checks the
returned writer on CPU 2 and every participating stage's CPU before
settling the first batch. All of these tests use disposable guests.

#### Native thread snapshots after k4j

[DONE] Native call 133 reports a process-local thread's state, affinity,
elapsed TSC, migrations, slices and detach flag. `tid-audit-r2` rebuilt
the freestanding guests and checked 1,318 inputs and results. The private
kernel `tidinfo/native.bin` has SHA-256
`ac0e17cb381fa8ddb47826a0093aba62286e3a3c17054e024d47b4c0ce670c0c`.
The KVM and TCG runs covered 192 concurrency, 72 quota, four file access
and eight persistent mapping boots. All 264 probes with frame counts
balanced. Four stopped ATA/NVMe volumes contained the expected 16 KiB
file. Of the 276 boots, 96 used programs with 64 extra yields before
blocking. The initial delay harness lacked the font needed by the boot
helper. The first independent rebuild omitted the unchanged `zenith.h`.
Both failures occurred before the corresponding test or audit ran.

The lifecycle test requires 80 parked workers, exactly 80 wakes, retained
counters after failed copyout, 10,000 joins, both detach orders and
rejection of stale IDs. A record spanning a read-only page must fail
without changing the writable prefix. The affinity test checks the
migration delta in each placement phase. The roots test holds both IPC
and child waits and checks that the child cannot query the parent's TID.
Interrupting a ticket wait leaves its receive pending until close. Profile
refresh now revokes both a word and a cross-page join in one operation.
`tid-integrate` verified all 12 promoted files against the private inputs
and the pre-change tree. [DONE] The released v0.7.1 Installer and Live
images were rebuilt from the current tree and contain call 133; see the
[release media record](filesystem-overhaul-progress.md#release-v071-media-k4k).

#### Affinity and boot memory on k4j

[DONE] `kernel_affinity.c` keeps three workers runnable on masks 3, 6
and 6 while the leader alternates between CPU 0 and a mask also allowing
the last CPU. In a four-CPU guest the only way to occupy every CPU is
for the leader to run on CPU 3. The old planner failed that check at
4/8/16/32 vCPUs on both accelerators. `j-check-admission` checked 36
affinity trials across the original and two revised kernels using the
same guest bytes. Both revisions passed all 12 placements and recovered
all frames. The second native link is byte-identical to `j/native.bin`.
The 35th permanent probe covers local and fork-family placement. Host
tests compared all 50,625 four-thread mask sets with exhaustive search,
followed a chain to CPU 31 and checked hybrid preferences on two queues.

[DONE] `j-checked-firmware-structure` reconciled 99 IDTRs, 234 bootstrap,
task, privilege and IST guard checks, 120 extended and 60 compact worker
stacks across nine boots. The 32-vCPU 96 MiB case kept AP1's two deep
stacks and 30 compact pairs. The 6 GiB case extended all 31 pairs.
Both ran a second round with all APs pinned to one host CPU. `j-fault-admission`
used a private copy of the bundled source with the reserve raised to
the available page count for AP index 3 only. Both two-CPU controls
admitted all CPUs. The 4/8/32-vCPU guests under KVM and TCG each logged
one refusal, admitted three CPUs, completed both worker lanes per AP
and passed the affinity test with exact frame recovery.

[DONE] `j-build-check-all` passed locked workspace and feature checks,
build, 284 tests and separate FAT recovery. `j-core-gates` passed PVH,
fault handling, VGA, shell, unit, compatibility, platform, DMA and crash
recovery checks. `j-validate-focused` verified 885 source entries, 32
focused boots and six register cases. `j-checked-paging` verified 34
boots, 32 frame recoveries and 26 ext4 volumes. `j-policy-fixed` repeated
the paged, unpaged and constrained controls on both accelerators.
See [login results](visual-overhaul-progress.md#login-and-memory-on-k4j).

[DONE] `j-sustained` completed one million allocator rounds. The
independent service audit checked 24 paired, 24 blocking and 12 temporary
boots with 60 frame balances. `j-check-all-pressure-r2` verified 32
recoveries and 1,032,192 worker operations at 96 MiB with host CPU pairs
8/9 and 18/19. The first audit used the wrong log suffix. The second
checked the command receipt and log hash before verifying CPU assignments.

[DONE] Firmware checks covered 24 boots with synthetic sensors, frequency
profiles and topology. The power suite logged 12 S5 shutdowns, eight
restarts and four refusals across 16 boots. Controller tests checked 50
snapshots from 20 boots and ten recovered ext4 profiles. The DMA suite
verified 102 boots, 168 grants, 280 queue wraps, 769 reordered completions
and 46 ext4 volumes. These are QEMU results.

[DONE] The KVM run and the complete TCG replay used the same `j/native.bin`
and 35 probes at 1/2/4/8/16/32 vCPUs. `j-checked-kvm` and `j-replay-audit`
checked 420 boots, 396 frame balances, 11,286 AP remaps and 83,328
invalidation acknowledgements. Security checks covered 26 additional boots.
`j-vectors-audit` checked a subset of 156 boots including 50 pinned CPU
placements and 2,444 local switches. `j-timeouts-audit` checked the short
deadlines, default deadline and preemption in 40 cases. `j-families-both`
verified 57,231 KVM and 8,478 TCG batches, 525,672 forks and 2,102,688 joins.

[BUG] The original TCG run stopped at `family/32` after 107 successful
boots. The two-fork test reached tick 9,000 and returned 512 with 40,093
free frames before and after. `j-original-tcg-audit` retains that result.
The worker published a flag **before** entering receive. Even 16 yields
could leave the mapping replacement ahead of receive admission. Forcing
this order reproduced the timeout on both accelerators. The failing log
does not identify the order in that boot. `j2-parallel-t` is a separate
replay with the original program, kernel, CPU placement and deadlines.

[DONE] `j-review-receive` checked those two forced failures, 24 unmodified
32-vCPU controls, 12 synchronized trials and 24 further trials with 64
yields before receive. The parent now waits for a sleeping child with
exactly two threads and wakes only its shared-word waiter. Replacing the
mapping must revoke the outstanding receive with `-14`. After the join, a
fresh message must reach the replacement mapping. The synchronized source
and executable are separate from the `k4j` bundle.

[DONE] `retained-fghi.sha256` records 26,023 files across four earlier
checkpoints. A second `sha256sum --strict --quiet -c` passed. All 17
unsuccessful command receipts are retained, including the `k4h` paging
failures and the two `k4i` NVMe login failures and their enclosing runs.
The `k4h` service check read a growing manifest through `alarm/16`;
`retained.py` verified its exact serialized prefix and the final manifest.

[DONE] `j-standby-audit` verified 12 paired keyboard and power-button
wakes on virtual Intel, AMD and UHCI configurations. Host BSP occupancy
fell in all pairs from 0.38862–0.61832% (`k4b`) to 0.15069–0.20802%
(`k4j`). These runs overlapped independent work on other CPUs. The values
measure host execution during software S0 standby, not electrical power.

#### Paired timing on k4j

[DONE] `j-checked-cpu` checked 168 cold boots, 24 test images and
216 files. The first KVM series used host CPUs 0/2/4/6, seven pairs
per case, with the original post-ext4 program in both guests. Values
are guest TSC medians, reference → `k4j`. Timing groups ran serially;
host development work on other CPUs can still affect frequency.

| Work | One vCPU | Four vCPUs |
|---|---:|---:|
| 8,192 scalar calls | 1,741,630 → 1,788,660 | 1,732,894 → 1,964,668 |
| 128 thread creations and joins | 677,588 → 568,902 | 684,404 → 631,764 |
| Touch 2,048 pages | 4,540,934 → 4,813,628 | 4,763,050 → 4,843,558 |
| Map, touch, discard, read and unmap | 5,851,550 → 6,279,934 | 6,195,324 → 6,162,684 |
| Pipe pairs | 2,104,572 → 1,835,524 | 2,155,980 → 1,710,692 |
| Wake median / p95 | 1,591 / 1,684 → 1,502 / 1,610 | 1,674 / 2,140 → 1,479 / 1,720 |
| Round trip median / p95 | 3,190 / 3,380 → 3,005 / 3,230 | 3,350 / 4,290 → 2,972 / 3,446 |
| Timer edge median / p95 | 7,292 / 14,150 → 7,343 / 14,820 | 7,100 / 12,574 → 6,757 / 12,336 |

Weighted execution remained 60:120 ticks. The median maximum gap for
the lighter task rose from two to three ticks. `elapsed-j-phases`
recomputed the memory and scalar deltas. Four of seven one-vCPU touch
pairs improved despite the higher median; only two did at four vCPUs.
[WIP] Keep the repeat with pinned vCPU and emulator threads separate.
These results predate the service changes in `k4k`.

#### Paging correction on k4i

[DONE] `Space::resolve_fault` stops after one aligned 64 KiB run whenever
the address space has a pager. Testing occupancy alone would miss the
first fault before a page reaches disk. `i-residency-audit` reopened 18
four-vCPU KVM/TCG boots, checked the test programs and kernel inside each
ISO, and verified the before/after frame counts. Each guest wrote the
same 32 pages. The two paged columns count resident pages before and
after a 16-page eviction. The last two columns count pages after writing
without a pager.

| Kernel | Before | After | Untouched neighbour | 256 MiB guest | 60 MiB guest |
|---|---:|---:|---:|---:|---:|
| `k4g` | 32 | 16 | `-22` | 32 | 32 |
| `k4h` | 80 | 64 | `-28` | 80 | 32 |
| `k4i` | 32 | 16 | `-22` | 80 | 32 |

The permanent `ASYNC` swap test now aligns the dirty runs and the
untouched neighbour within one leaf. It failed before eviction on `k4h`
under both accelerators (status 28) and passed with identical guest bytes
on `k4i`. The original normal test executable is unchanged. Normal paging
and injected read/write errors passed under both accelerators, including
cold recovery. `i-build-check-all` passed locked workspace build, all-target
and feature checks, 281 tests and the separately run ignored FAT test.
`i-bundle-check` found exactly three changes since `k4h`: the fault
handler, swap fixture and ABI guide. `i-focused-k` and `i-focused-t`
passed all 28 launches. `i-validate-focused` also verified six register
cases. `i-core-gates` covered PVH, demand faults, VGA, shell, unit,
compatibility, platform, DMA and crash recovery. `i-checked-soak`
verified one million allocation rounds. `i-check-all-pressure` verified
32 frame recoveries and 1,032,192 worker operations across two host
placements. `i-usb-lifecycle` passed all eight Intel/AMD xHCI and UHCI
cases across KVM and TCG. The [corrected images](filesystem-overhaul-progress.md#historical-k4i-media)
contain the independently verified binaries.

[DONE] `i-audit-parallel-set` verified 408 concurrency boots and 26
security boots, 384 frame recoveries, 10,944 AP remaps and 83,328
acknowledgements. `i-vector-rebuild` independently rebuilt 12 variants
and verified 144 of those boots, 50 placements and 2,474 local switches.
`i-services-verified` checked 60 frame balances, including 24 paired
service launches. `i-checked-dma` covered 102 boots, 168 grants, 280
wraps, 811 reordered completions and 46 ext4 volumes. Firmware checks
covered 24 boots. Controller and power checks covered 50 snapshots from
20 boots, ten recovered ext4 profiles and 16 power cases.

`i-checked-pci` checked 62,456 translation entries from 22 boots.
`i-exact-deadlines` verified 24 expirations at 96 ticks, four at 9,000
and 12 preemption boots. `i-families-both` recorded 58,718 KVM and
11,587 TCG batches, 562,440 forks and 2,249,760 joins. `i-peripherals`
finished the PCI group and then collided with its own wrapper log.
`i-peripherals-retest` ran the external filesystem and persistence groups
separately. FAT32 writeback, metadata refusals, read-only NTFS/ext4,
USB replacement and local disk protection passed.

[BUG] The `k4i` placement pass can oversubscribe a CPU while another
eligible CPU sits idle. `placement-control-k` and `placement-control-t`
both reproduced status 6 with four runnable threads at 4/8/16/32 vCPUs.
The one- and two-CPU controls completed. A separate [login regression](visual-overhaul-progress.md#installed-desktop-and-live-k4i)
at 159 MiB affected the NVMe/xHCI fixtures.

#### Native wait admission, signal frames and fault handling on k4h

[BUG] `k4g` still let an expired native `wait_u32` join the queue.
With a competing waker, the original one- and four-vCPU tests incorrectly
woke 1,023 of 1,024 calls. `Exclusive::park` now checks the absolute tick
after alignment, access and comparison, before queue publication. The
same guest on `expiry/native.bin` correctly timed out 3,072 of 3,072
calls at 1/2/4/8/16/32 vCPUs under KVM and TCG. The permanent `edges`
probe checks 256 expired calls per launch and error precedence.

[DONE] ELF `SA_SIGINFO` exposes reconstructed siginfo and an x86-64
register snapshot. The broker restores its own context on return. The
`info` and `runs4` tests checked nested alternate stacks, ordinary
senders, red zone, x87, SSE and AVX registers, signal masks and rejection
of a second frame on a 2,048-byte stack. Both accelerators negotiated all
three register formats. The original TCG checker missed a CRLF status
line; the original KVM monitor path included a comma. The corrected
`preview-info-profiles-r2` and `preview-xstate-k-r2` runs are separate.

[DONE] `h-build-check-all` passed the workspace and three feature checks,
locked build, 281 tests and the separately invoked ignored FAT case.
Warnings remain. `h-core-gates` passed PVH, demand faults, VGA, shell,
unit, compatibility, platform, DMA and crash journal tests. `h-verify-core`
checked independent native link equality. `h-validate-focused` verified
28 focused boots and six register cases. `h-checked-soak` verified a
million rounds. `h-check-all-pressure-r3` checked 32 recoveries and
1,032,192 worker operations on hosts 17/18 and 4/6. Two earlier verifier
attempts assumed the historical placements or used the wrong script hash.

[DONE] `h-checked-kvm` and `h-checked-tcg` verified 408 concurrency
boots, 384 frame balances, 10,944 AP remaps, 83,328 acknowledgements,
26 security boots, 732,848 forks and 2,931,392 joins. `h-vector-rebuild`
verified 144 of those boots, 50 placements and 2,466 local switches.
`h-exact-deadlines` verified 24 expirations at 96 ticks, four at 9,000
and 12 preemption boots. These results exclude the failed paging tests.

[PARTIAL] `h-reviewed-costs` reopened 56 alternating boots and their
media. `runs1` and `runs4` differ in the maximum dense allocation on one
fault (64 vs 256 KiB). With hosts 0/2, map/touch/discard/reread/unmap
medians in TSC ticks were 8,993,502 → 8,419,210 at one vCPU and
9,152,574 → 8,894,748 at four. With hosts 0/2/4/6 in reverse order,
normalized to the same direction, they were 5,932,074 → 5,649,016 and
6,903,014 → 6,535,062. Respectively 7, 5, 6 and 4 of seven pairs improved.
The four-vCPU reverse series showed a slower touch phase alone
(5,307,656 → 5,355,250). These were concurrent tests on a shared host.

[BUG] `h-swap`, `h-swap-t`, `h-errors` and `h-errors-t` failed the
residency check on the normal or cold-recovery path. `stream_policy.c`
used the same aligned program under both accelerators. With paging
enabled, touching 32 pages and evicting 16 left 64 pages on `k4h`
versus 16 on `k4g`. A request to evict the untouched neighbor returned
`-28` (full) instead of `-22` (ineligible). Both kernels restored all
bytes and recovered frames. The 60 MiB guest allocated just 32 pages.

`h-disk-partial` verified the remaining 54 storage, network and limit
boots. `h-checked-services-r2` confirmed 60 exact frame balances once the
temporary-file probes had finished. `h-checked-dma` verified 102 boots,
168 grants, 280 wraps, 793 reordered completions and 46 ext4 volumes.
The platform audits covered 24 firmware boots, 50 snapshots from 20
controller boots, ten recovered profiles and 16 power tests.

#### ELF waits and CPU elections on k4f and k4g

[DONE] The previous `k4e` index is sealed. `e-verify-seal` independently
hashed all 12,934 entries and read 204 supporting inputs. The index covers
223 commands and 67 audits, including three unsuccessful receipts
(`e-dock`, `e-display.run`, `e-epoll-second`). SHA-256 of
`target/p071/k4/k4e-evidence.sha256`:
`d0d32427263d05856cdec3dcf4a4b9eec9e81a45f8ed253168b2b4b5476c0b5a`.
`k4e-inputs.tar`:
`9ce168c376ed3586d32c6e6e79f9c9a929310456869d1b2124d8b3d6ee1d5f95`.
This captures the old media hashes before replacement of development images.

[DONE] `k4f` integrated the bounded family and ELF elections, singleton
selection, joined survivor count, aligned pipes and `futex_waitv`.
Its independently linked native SHA-256 is
`60deda47ef976e74acffaf3b9c79b145c3d5a3303fcd5e1aa8ca0e7c0938e2cc`.
No distribution images were made for this intermediate build. Locked
checks and builds passed; 276 tests passed with the ignored FAT test
passing separately. `f-checked-core` reopened 396 concurrency and 26
security boots, with 372 frame balances, 10,602 AP remaps and 83,328
acknowledgements. `f-vector-rebuild` rebuilt all 11 new probes from the
881-entry source bundle and verified 132 of those launches, 50 endpoint
placements and 2,446 switches. The launch tests recorded 24 expirations
at 96 ticks and four at 9,000 ticks. These test the launch limit, separate
from the nanosecond wait deadlines.

The 12 sustained guests on `k4f` completed 106,200 batches, 849,600
forks and 3,398,400 joins. `f-checked-soak` verified one million rounds.
`f-check-all-pressure-r2` confirmed 32 recoveries and 1,032,192 worker
operations. The disk, DMA, service and platform audits checked 88 disk
boots, 102 DMA boots (764 reordered completions), 60 service balances,
24 firmware cases, 20 device boots, ten recovered profiles and 16 power
cases. The first disk, service and platform verifiers expected an
extracted Live image. The retained `-r2` runs used `check_link.py` to
compare the test discs with the two byte-identical independent links.

[WIP] `k4g` fixes a clock conversion found in review. Subtracting a
second time sample from an absolute timeout shortened the wait by the
interval between samples. Monotonic targets now stay absolute; realtime
targets use the fixed RTC origin. Descriptor timers evaluate past periods
and future alarms against one sample. Timed futex admission rejects an
expired wait before another caller can claim it. Cancellation now
removes all expired groups in one pass. Single moves reuse FIFO capacity.

Process and thread signals share one quota for payload and realtime
records. The broker derives PID and UID, keeps the oldest coalesced
standard value, and consumes a queued record only after successful
copyout. Thread exit and ignored dispositions return quota. See the
[ABI](native-app-abi.md) for syscall numbers, scope and errors.
`g-build-check-all` passed locked checks for all three kernel features
and all workspace targets, the locked workspace build and 279 tests
with zero failures. The ignored FAT case passed separately. Warnings
remain. The two `g-focused` runs passed 16 KVM/TCG boots at one and
four vCPUs. Those covered blocked and nested signals, queue exhaustion,
128 retirements per signal probe, absolute sleep, timerfd and futex
deadlines, 128-word waits and pipe reuse. `g-bundle-check` verified
883 entries, including 262 locked crates, with 21 changes and seven
additions since `k4e`. Test logs and staging disks are under
`target/p071/k4/`. All device results are from emulation.

`g-secure-and-k` verified 204 KVM concurrency boots and 26 security boots.
`g-families-both` checked 569,624 forks and 2,278,496 joins. The first
TCG matrix completed 198 checks before the final test's one-vCPU guest
reported a local switch with status zero and full frame recovery. A flag
set before a pipe read left a window in which both threads could run.
The revised fixture proves the subscription via a futex requeue before
disarming the timer, and rearms it before waking the peer. `h-reviewed-private-r2`
confirmed zero elections, requeue, pipe wake and frame recovery on the
unchanged `k4g` kernel in all 12 revised trials. It also checked the 12
dense-stream and 24 signal/blocking intermediate boots. The unsuccessful
`g-parallel-t` record is preserved separately.

[DONE] `g-verified-parallel-t-r2` used the frozen original fixtures for
the complete TCG repeat. Together with `g-secure-and-k` this gives 408
concurrency boots, 384 frame balances, 10,944 AP remaps and 83,328
acknowledgements, excluding partial and revised-fixture runs.
`g-vector-rebuild` checked 144 of those boots, 50 endpoint placements
and 2,467 local switches. `g-exact-deadlines` verified 24 expirations at
96 ticks, four at 9,000 ticks and 12 preemption boots. All 12 paired
software standby samples improved against `k4b`; measured BSP occupancy
fell from 0.43665–0.66329% to 0.14798–0.21453%. These are host execution
times. Electrical power remains unmeasured.

[DONE] The application and update tests used the matching extracted
`g-offline/source` tree. `g-verified-packages-r3` verified 48 owner
launches, 48 layout cycles, 102 replies and 2,048 UDP replies per model.
Simultaneous 128 MiB TCP transfers in each direction measured 92.214 MiB/s
on E1000E and 83.166 MiB/s on VirtIO-Net. The earlier verifier had a
quoting error. The original update trace command failed when indexing
paths outside the extracted tree, after rollback. `g-replay-check-r2`
rechecked the seven original serial hashes, access restrictions, both
package banks, the restored production kernel and the stopped ext4 image
from the repository root. See the [desktop report](visual-overhaul-progress.md#installed-desktop-and-live-k4g)
for the separate boot failures and endurance run.

#### Build and device checks on k4e

[DONE] `e-build-check-all` passed the locked workspace build and tests
(271 passed, zero failed, the ignored FAT recovery case passed separately).
All-target checks passed for the workspace and for `native-run`,
`installed-system` and `installer-media` individually. Warnings remain.
`e-core-gates` passed PVH direct load, demand fault, VGA, shell, counters,
native link, unit, compatibility, platform, DMA and core checks including
the crash journal. `e-verify-core` checked the linked bytes. The
[media record](filesystem-overhaul-progress.md#pulsar-kernel-media)
identifies the three distinct kernel images and staged test disks.

`e-frozen` checked both 876-entry packaged source bundles against the
independently built bundle and working files. The 714-file source snapshot
`k4e.tar` has SHA-256
`ec5eb73528c7e1a76753cb5602e4d90becb7527b1776ed7a55a26cdfcfd5d798`.
It includes 318 changes relative to the reference, including 111 additions.
The nine changed bundle entries since `k4b` cover foreground and background
scheduling, software standby, USB, their tests and the native ABI guide.
Both native and installed links changed since `k4d`.

[DONE] `e-checked-soak` verified 1,000,000 rounds, 3,000,003 remote
operations and restored memory. `e-check-all-pressure` checked 1,032,192
worker operations and exact recovery in 32 constrained-memory guests on
two host placements. `e-checked-storage` reconciled 88 boots, 80 test
media, 34 stopped ext4 volumes and 56 frame recoveries. `e-checked-dma`
verified 102 stream and retirement boots, 168 grants, 280 wraps,
766 out-of-order completions and 46 ext4 volumes.

[DONE] `e-usb-power-proof`, `e-checked-devices`, `e-checked-profiles`
and `e-checked-power` checked 24 firmware boots, 50 snapshots from 20
controller boots, ten recovered ext4 profiles and 16 power tests
(12 S5 transitions, eight restarts and four refusals). The sensor values
come from the synthetic AML fixtures. None establishes physical device
support.

[DONE] `e-checked-core` reopened 132 KVM and 132 multi-thread TCG
concurrency boots, plus 14 KVM and 12 TCG security boots. It checked
240 frame balances, 6,840 AP remaps and 83,328 acknowledgements at
1/2/4/8/16/32 vCPUs. `e-absolute-timeout` found all 24 short launches
ended at tick 96 and all four default launches at tick 9,000. The ten
multi-CPU preemption cases recorded local elections on CPU 0 and the
highest-numbered CPU. At 32 vCPUs KVM warned that its recommended
count on this host was 20.

[DONE] `e-checked-family` verified the ID sequences, sums, periodic
progress and frame balances of 12 sustained launches. KVM completed
66,933 batches and TCG 7,610. Together that is 596,344 forks and
2,385,376 joins. These were stress runs with other guests on the host.
`e-checked-services` checked 24 paired-service boots, 24 blocking cases
and 12 temporary-namespace cases. All 60 frame balances matched.

[DONE] `e-checked-pci` independently walked 62,456 translation entries
in 2,168 tables from 100 snapshots and checked 148 controller states
in 22 KVM/TCG boots. Both emulated remappers supported the 18-domain
fixture. The pressure cases admitted 12 initial Ethernet functions on
Intel and eight on AMD. The outer log name `e-peripherals` collided
with the next exclusive log after the PCI tests had passed. The two
outstanding storage commands were launched separately under
`e-peripherals-followup`.

[DONE] `e-idle-audit` verified three guest CPU snapshots per boot and
recomputed host execution from per-thread `schedstat`. Aggregate KVM
vCPU time occupied 0.422–0.502% of one host logical CPU for the six
guest sizes. TCG used 0.713–0.817% at 1/4/8 vCPUs. The APs took no
timer interrupts in the sampling interval and responded to work and
TLB invalidation afterward. Desktop idle and S0 have separate criteria.

#### Performance on k4e

[DONE] Each column below is the post-ext4 median TSC divided by the
`k4e` median for the same guest size. A value above 1 means less time.
The three independent audits `e-checked-scale4`, `e-checked-scale8` and
`e-checked-barrier` verified 84 cold boots and 2,688 output sums apiece.
Each cell covers seven alternating pairs. All pairs at two or more
vCPUs improved. The four-host run used CPUs 16–19; the eight-host runs
used CPUs 12–19. The number of guest CPUs can exceed both the placement
and KVM's recommended limit.

| 32-thread filter | 1 vCPU | 2 | 4 | 8 | 16 | 32 |
|---|---:|---:|---:|---:|---:|---:|
| Four hosts, ordinary start | 0.9976 | 1.4491 | 2.8597 | 2.3604 | 2.3570 | 2.2706 |
| Eight hosts, ordinary start | 1.0920 | 1.8448 | 3.4048 | 3.7927 | 3.2828 | 3.6490 |
| Eight hosts, common release | 0.9944 | 2.1167 | 3.9316 | 7.2020 | 6.6652 | 6.9149 |

With eight vCPUs the common release takes 167,102,750 TSC and the
ordinary start takes 353,348,696. Releasing all workers together reduces
the time spent running a subset before the others become eligible. The
timings include launching and joining the workers. Additional guest CPUs
on the same eight hosts did not improve either eight-vCPU median.

[DONE] `e-checked-cpu` verified the 168 serial logs in the first
comparison on host CPUs 0/2/4/6. These guests ran alongside other QA
work. The table shows median guest TSC, reference → `k4e`. The message
test reports the lower bound encoded in two service exit statuses.

| Workload | 1 vCPU | 4 vCPUs |
|---|---:|---:|
| 8,192 scalar calls | 2,817,292 → 2,774,502 | 2,737,514 → 2,826,084 |
| 128 spawn/join cycles | 1,216,498 → 938,688 | 1,075,284 → 995,864 |
| Map, touch and retire 2,048 pages | 9,007,602 → 8,732,284 | 9,015,362 → 8,816,304 |
| 4,096 yields | 5,659,574 → 6,266,764 | 6,914,112 → 2,185,846 |
| Wake | 1,856 → 1,770 | 2,110 → 2,054 |
| Round trip | 3,716 → 3,545 | 4,223 → 4,110 |
| Timer edge | 10,853 → 10,010 | 6,962 → 7,964 |
| 1,024 messages | 6,291,456 → 6,356,992 | 30,932,992 → 19,726,336 |
| Eight 4 KiB profile writes | 1,494,999,628 → 1,563,714,096 | 1,652,987,272 → 1,528,500,740 |
| 32 cached 4 KiB reads | 6,321,362 → 3,737,888 | 6,771,304 → 3,697,824 |

Median weighted execution remained 60:120 ticks, with median maximum
gaps of three and one ticks. At four CPUs the timer edge p95 fell
12,688 → 12,306 despite a worse median. `e-checked-paths` examined
785,638 returns and 239 paths from eight TCG boots. The common native
and ELF thread ID paths fell from 262 to 30 and 265 to 27 instructions.
The thread switch fell from 1,434 to 855; version and tick queries grew
from 21/24 to 25/28. The 4 KiB pipe write and read fell from 1,435/1,626
to 484/488. This instruction count alone cannot predict transfer time.

See [disk commands](filesystem-overhaul-progress.md#installed-storage-measurements-on-k4e)
for the timings, read and write counts, flushes and profiles on ATA and
NVMe. The [firmware measurements](filesystem-overhaul-progress.md#cold-firmware-boots-on-k4e)
separate time to kernel entry from time to login.

#### Fixed work on k4e

[DONE] `e-checked-work` verified 42 KVM boots, 1,344 sums and 58 files.
The same 32 lanes of arithmetic ran with one, four or eight vCPUs on
host CPUs 12–19. The observer ran on CPU 8 and QEMU's main thread on
10/11. Each entry is the median of seven cold boots. Aggregate execution
adds the `schedstat` time of the individual vCPU threads between the
workload markers. It excludes emulator main-thread execution.

| vCPUs | Elapsed seconds, reference → k4e | Aggregate vCPU seconds, reference → k4e |
|---:|---:|---:|
| 1 | 3.130944 → 3.123113 | 3.126922 → 3.118882 |
| 4 | 3.125610 → 0.789539 | 3.121818 → 3.146128 |
| 8 | 3.124104 → 0.416802 | 3.119803 → 3.312608 |

At eight vCPUs all seven pairs finished sooner and consumed more vCPU
time. The median increases in execution time at four and eight vCPUs
were 0.78% and 6.18%. These timings do not measure electrical power.

`fixed-compare-link` compared the 35-byte arithmetic loop in the host
control and the guest. `control-arithmetic` verified 85 files and matching
results. At 1/4/8 host workers, median aggregate host execution was
3.081099/3.088822/3.268113 s. Guest/host ratios were
1.01226/1.01855/1.01361. The 6.07% increase in the host control at eight
workers accounts for much of the observed difference. The measurements
do not establish a particular thermal or frequency mechanism.

#### Lower-contention repeats on k4e

[DONE] `lower-rebuild` checked 1,770 files across the repeats. At one and
four vCPUs the 128 spawn/join cycles improved from 612,700 → 513,436
and 623,760 → 509,318 TSC. Scalar calls (8,192 per sample) increased
1,587,880 → 1,607,506 and 1,604,254 → 1,614,184. The 2,048-page
map/touch/retire cycle increased 5,436,636 → 5,460,244 and
5,488,010 → 5,606,484. The four-vCPU touch phase regressed in all seven
pairs, 4,237,286 → 4,423,876. Timer edge median/p95 changed
5,518/8,354 → 5,432/6,996 at one and 5,510/6,984 → 5,572/7,810 at four.

On host CPUs 0/2/4/6, median native TID queries improved from 901.82 to
386.98 TSC, yields from 1,043.22 to 942.27, wakes from 1,514 to 1,446
and round trips from 3,031 to 2,892. Scalar queries rose from 385.87 to
389.69. A 4 KiB pipe pair fell from 1,196.50 to 1,164.49. A separate
direct comparison against `k3z` showed a regression in every 4 KiB pair
(1,070.43 → 1,219.27). That result motivated the aligned pipe tests.
`k3z` → `k4e` family batches in CPU-count order were 39,254 → 40,295,
21,319 → 19,503, 12,335 → 11,096, 10,255 → 10,208, 9,002 → 8,979 and
7,162 → 7,191. These single pairs use only two host threads.

`lower-transfer` verified 2,048 UDP replies and the 128 MiB TCP stream
in each direction per controller. Throughput was 155.585 MiB/s on
VirtIO-Net and 153.540 MiB/s on E1000E. All eight standby comparisons
improved from 0.49808–0.52353% to 0.16349–0.18465% BSP occupancy.
See the [desktop repeats](visual-overhaul-progress.md#desktop-measurements-on-k4e)
and [write measurements](filesystem-overhaul-progress.md#installed-storage-measurements-on-k4e).

#### Installed launch latency on k4e

[DONE] `e-history-audit` matched every input, executable name, PID,
output and prompt in 28 serial logs, with 112 observations per kernel,
command and CPU count. KVM used separate host CPUs for the observer,
emulator and vCPUs (0/2/4/6/8/10). The table shows milliseconds from
Enter to prompt, median / p95. The first call that populated history
was excluded. All seven four-stage pairs improved at both CPU counts.

| Command | vCPUs | Post-ext4 reference | k4e |
|---|---:|---:|---:|
| `run sample` | 1 | 1.555 / 1.848 | 1.495 / 1.629 |
| `run sample` | 4 | 1.567 / 1.919 | 1.466 / 1.634 |
| Four-stage pipeline | 1 | 2.618 / 2.959 | 1.806 / 1.961 |
| Four-stage pipeline | 4 | 2.843 / 3.669 | 2.353 / 2.808 |

`launch-delta.log` rechecked the four-stage serial slices from both
measurement series. The earlier `k4b` four-vCPU p95 was 12.806 ms, with
nine of 112 prompts above 5 ms. On `k4e` none exceeded 5 ms. The maxima
were 2.570 ms at one CPU and 3.775 ms at four. The reference also ran
faster in the second series. The [forced timer tests](#installed-pipelines-and-timer-interrupts)
measure the intervening idle task directly. The ordinary measurements
cannot attribute every outlier to the scheduler.

[DONE] The [desktop regression](visual-overhaul-progress.md#installed-desktop-and-live-k4e)
includes foreground cancellation, all six wallpapers, login, owner
isolation, layout fallback, update and power tests. The 1,024-pipeline
run completed 4,096 launches and 13,312 remote dispatches in 297.555 s
with zero stalls and an unchanged adjusted frame count.

[BUG] One [dock restart](visual-overhaul-progress.md#dock-restart-on-k4e)
missed the original 30 s login deadline. Four subsequent runs passed.
The first run ended without the host samples needed to diagnose it.

#### Private scheduler and pipe comparisons after k4e

[WIP] The following tests used separate links in `target/p071/k4/`.
The distributed `k4e` programs contain neither the experiments nor the
forced arrival delays. `peers` shares a four-tick boundary across fully
placed, uncontested native families after a compute turn. It can also
extend a multithreaded ELF dispatch when there are no outstanding timer
or I/O waits. An unread periodic expiration is already ready; the next
read accounts for elapsed intervals. The first test incorrectly treated
that condition as an outstanding alarm. The revised test retains that
case and adds a future 60-second deadline.

`peers-handoff-check` verified 60 KVM/TCG cases at 1/2/4/8/16/32 vCPUs
and 597 delayed arrivals. `peer-expiration-audit` separately checked
138 files. A host test exercised 131,072 racing admissions over 4,096
rounds. Every admitted CPU was included in the stop mask. The guest
test delayed an AP through the absolute end 12 times per ABI and
accelerator. All 48 expired arrivals received short service on retry.
There were 283 recovered misses including arrivals after an earlier
stop. The AP returns before consuming a continuation. A single atomic
word orders admission and stop publication, and all loans join before
the broker resumes. The host test records intended recipients; the
guest tests exercise real rescheduling interrupts in QEMU.

`peers-audit-primary`, `peers-audit-load` and `peers-resource-review`
covered 264 concurrency boots, 26 security boots, 603,264 forks,
2,413,056 joins, 60 recovered service cases and 32 pressure guests.
One separate pair per CPU count ran on CPUs 8/9 with no per-vCPU
pinning. The table gives completed batches in 4,500 ticks and aggregate
vCPU microseconds per batch between the first and last progress reports.

| vCPUs | k4e batches | peers batches | k4e µs | peers µs |
|---:|---:|---:|---:|---:|
| 1 | 40,319 | 39,988 | 1,113.40 | 1,123.97 |
| 2 | 19,747 | 19,123 | 4,542.43 | 4,692.22 |
| 4 | 10,519 | 10,106 | 8,119.68 | 8,450.14 |
| 8 | 9,071 | 9,328 | 9,314.09 | 9,107.24 |
| 16 | 8,399 | 8,882 | 9,913.35 | 9,358.41 |
| 32 | 7,232 | 7,202 | 11,559.77 | 11,587.62 |

No extended interval in this syscall-heavy workload recorded a local
thread switch. The variant changed both queue construction and admission;
the measurements cannot separate their costs. After ELF exit a freed
slot also remained in the thread vector. Checking vector length can
extend a single survivor and exclude it from the exclusive stream path.

[DONE] `pipe-timing-audit` checked 171 files and rebuilt the timing
summaries for 56 cold boots. Each measurement used five samples of
2,048 write/read pairs inside each of seven paired boots. At 4 KiB,
resetting the start offset when a pipe drained improved median TSC from
1,164.67 to 1,132.50 on hosts 0/2/4/6 and 2,248.63 to 2,175.35 on
12–15. Adding 64-byte alignment changed 1,164.10 → 920.42 and
2,261.66 → 2,133.71 in separate pairs. All 28 page-transfer pairs
improved. Smaller payload results were mixed. This timing probe checks
the return counts and the last byte of each nonempty read.

[DONE] `validation-qa-reconcile` subsequently checked 3,083 files from
232 boots (116 each on KVM and TCG). The 144 thread-reuse cases left
TID 2 alive after the leader exited, reused the leader's slot 128 times
and verified every byte of 256 wrapped cycles per launch. An invalid
second vector left the first destination and stream state unchanged.
`peers` renewed a lone survivor with zero switches. `survivor` counted
live contexts during the joined signal and wait scan, including parked
peers. The instrumented `observe` link recorded 2,305 local transfers
per eligible launch and none with a parked peer, a future timer or an
epoll interest. The other 60 placement cases checked 96 pinned handoffs,
TLS, SIMD, grant exclusions and both periodic timer states.

The 28 pipe inventory cases used an eight-descriptor ceiling. They checked
256 allocation rollbacks, 256 wraparounds, duplicate endpoint lifetime,
EOF, EPIPE, descriptor replacement during a parked transfer and changes
to the original iovec. Sixteen cases injected an actual allocation failure
at the 4,096-byte, 64-aligned buffer, pipe table, descriptor table or
description table. Each returned `-12`, left the output canaries intact,
restored cursors 3/3/0 and then succeeded on retry. The first refusal
manifest recorded two intermediate source hashes. `pipe-reject-reconcile`
verified both intermediate and final states, all 613 extracted inputs per
copy and byte-identical links. Keep `validation-inputs.log` with the
corrected proof. The refusal injection is confined to disposable kernels.

`queue-control-correctness` compared three host implementations on
51,840 placements and 355,760 weighted selections each. CPU masks, winners,
virtual-time floors and slice counts matched for lists of up to 1,024
members. Separate packed-storage tests exercised shrinkage, reuse and
growth to 65,536 entries, and refusal of an unrepresentable capacity.

`queue-elections` checked 60 timing rows. At 521 members on 32 CPUs
the packed and singleton variants respectively reached 5.389×/6.666×
for uncontested demand, 2.090×/1.037× pinned, 1.613×/1.022× mixed and
0.905×/0.990× crowded. The subsequent matched-compiler guest comparison
verified 81 workload files and 705 independent inputs. `peers` → `flat`
batches were 40,483 → 40,423, 19,982 → 19,764, 10,764 → 10,740,
9,767 → 9,874, 9,113 → 9,119 and 7,301 → 7,293. No run recorded local
switches. The integrated version skips allocation only for uncontested
CPUs. These data do not establish a general family throughput gain.

#### Earlier evidence on k4b

[DONE] `k4b-evidence.sha256` reconciled 13,306 files, 203 commands and
61 audits before the next media build. SHA-256:
`7c2c5ee0167472662c04f8c7695c73268349e1b6e8ba722c71f263f9a68d2979`.
The 163 supporting inputs in `k4b-inputs.tar` hash to
`994994ecfc0006e5ff4711177b13b0ac72e5ef94598dc67badc783fcfa9c552e`.
The index includes 16 unsuccessful command records, including failed
groups, individual attempts and an ambiguous output substitution in
`lower.py`. `lower_replay.py` restricted that edit to the call-cost
destination. The next run retained the original failure separately.

#### Build and crash regression on k4b

[BUG] `build/k4a/core.log` ended at the intentional Rust panic check.
Its journal `crash/crash.bin` had a valid CRC, sequence 1, reason 256 and
line 207, but all eight trace slots were empty. The serial line ended in
`trace=`. The fresh link changed the call stack: the walker's frame began
at page offset `0x80` and compiler locals moved RSP to `0xf40` in the
preceding page (`a-frame-offsets-r2.log`). The previous `k3z` offsets
were `0xb00` and `0x9c0` on one page. This was an actual reporting defect.
The failed build ID was `4054122404b18869730afa1e5b00e945ccaefa6c`.
Its 712-file source archive `k4a.tar` has SHA-256
`4744af38dec0bf98c2c966b377efd67ebd2ca6556a49fce1267e63e8614953e7`.

[DONE] A naked SysV entry now captures RBP and the first return address
before allocating locals. The walker still rejects out-of-page frames,
non-increasing pointers and PCs outside kernel text. The test waits for
the entire line and journal publication, checks each emitted offset and
verifies the first caller against the linked symbols. `trace-cases.log`
and `b-crash.log` cover Rust panic, invalid opcode, double fault, redaction,
two-slot rotation, CRC and torn-record recovery. `trace-matrix.log` covers
24 additional KVM boots of the intermediate crash correction.

[DONE] `b-host-checks-r2.log`: locked workspace build, all-target checks
and three independent feature checks passed. The workspace passed 271
tests with zero failures, and `b-fat.log` passed the one ignored FAT case.
Warnings remain. The first all-target checks failed because two parser
tests used the host prelude's `format!`; they now use `alloc::format!`.
`b/native.bin` and `build/k4b/native.bin` match at 9,958,496 bytes,
SHA-256 `f2b16513ba5b0aa82b2dfc02f168a65cd41767c46b9a071319cf67d07d3101d2`,
build ID `5227a4bbde78eda3d41adaa2b76fcdfbca53088a`.

[DONE] `b-gate.log` passed PVH direct load, VGA and demand faults,
native link, unit tests, compatibility, platform, DMA, core and hardware
gates. The full gate ran alongside the image build, so its two packaged
Live boots alone cannot identify the exact media revision. The independent
[image inspection](filesystem-overhaul-progress.md#pulsar-kernel-media)
compared the embedded payloads. The 714-file build snapshot `k4b.tar`
has SHA-256 `3d8811bcd183da0c0c65a12c8a00dc6ea09b3ecb366b8d3addfb26b454a15e62`.
`k4b-initial-changes.json` records 318 changes, including 111 additions,
against the 603-file post-ext4 reference.

#### Scheduling, memory and compatibility on k4b

[DONE] `b-limit-k` and `b-limit-t` each passed three workloads at 1, 2,
4, 8, 16 and 32 vCPUs. All 24 timed launches returned 512 at 96 ticks.
The native cases park at the deadline, run two threads on a single AP
or fork after 32 ticks and wait past the original deadline. The ELF case
blocks in an empty two-second poll. Four pinned CPU-bound threads also
made progress without yielding over 48 ticks. At 2–32 vCPUs the two
active queues each recorded 39 local renewals, with 37–39 actual switches
on KVM and 28–39 on TCG. The timer, pending placement, broker stops,
trap allowance and launch limit remain separate checks. Invalid or repeated
`max-run-ticks` values restore the resource defaults.

[DONE] The ELF runner gained `select`/`pselect6`, `rt_sigtimedwait`,
`FUTEX_WAKE_OP`, thread-style `clone3`, nice values, positional vector
I/O, descriptor flag controls and memory advice. A wait snapshots its
arguments, temporary mask and output ranges. A mapping change can revoke
those ranges. Opening and rolling back descriptors uses vacancy cursors;
epoll handles duplicated descriptions together. Clock reads are shared
within one broker pass where possible. See the [compatibility inventory](../INTERFACES.md#elf-compatibility-and-posix-scope)
for the limits on processes, signals, the namespace and mapping types.

[DONE] Native calls 131 and 132 reclaim private resident zero pages and
refresh profile mappings. The pressure scan rotates across sparse tables,
leaving shared, executable, inaccessible, COW and swapped pages alone.
`b-historical-maps-r2.log` rebuilt the ordinary and read-only mapping
programs from all three source bundles and checked 113 files. The first
audit wrongly assigned the old fixture to `a-parallel`. Only `a-mapped`
and `a-mapped-t` used the old program. Both `a-parallel` matrices, the
separate parked-word runs and the new disk tests used the replacement
with parked-word and cross-page join checks. `a-swap-oracle.log` also
rebuilt the sparse and asynchronous swap programs from source.

[DONE] `b-concurrency-replay` checked 502 files: 22 workloads × six CPU
counts × KVM and TCG, 240 frame balances, 6,840 AP remaps, 83,328
acknowledgements and 26 additional security boots. `b-checked-services`
checked 24 paired-service boots, the 12 blocking and 12 temporary-file
boots from the matrix and 12 further blocking boots. All 60 frame
balances matched. `b-first-family-audit` verified 52,752 KVM and 7,442
TCG batches (481,552 forks and 1,926,208 joins in twelve guests). These
concurrent test runs are functional evidence. Their throughput was lower
than `k3z` under different host load. Four independent 1/4-vCPU launches
stopped at exactly the default 9,000 ticks.

[DONE] `b-checked-soak` verified one million rounds on four KVM CPUs,
3,000,003 remote operations and restored memory. `b-audit-pressure`
checked 32 separate 96 MiB guests with 32 vCPUs on two host placements:
1,032,192 operations, 32 exact recoveries and a maximum observed queue
of one ticket (`b-pool-audit`). `b-checked-storage` verified 88 KVM/TCG
boots, 80 test media, 34 stopped ext4 volumes and 56 frame recoveries
across mappings, profile I/O, limits, networking, swap and error handling.

#### System call measurements on k4b

[DONE] `b-checked-paths` audited two TCG captures per kernel and ABI,
785,644 returns, 229 distinct paths and the saved AVX layout. The common
native and ELF thread ID paths fell from 262 to 30 and 265 to 27 guest
instructions. The thread switch fell from 1,434 to 855, yield from 432
to 381 and 4 KiB pipe write/read from 1,435/1,626 to 484/488. Version
and tick queries grew from 21/24 to 25/28, empty wake from 340 to 425
and mismatched wait from 369 to 463. Instruction counts include repeated
string instructions as decoded by the tracer; they do not measure
hardware cycles.

The first seven paired KVM trials (`b-calls`, `b-calls-e`) overlapped
other guests. Each timed iteration makes two calls. Native thread ID
medians per iteration were 1,310.40 → 580.38
TSC on host CPUs 0/2/4/6 and 3,415.40 → 757.33 on 12–15. Corresponding
ELF ID medians were 1,285.52 → 600.34 and 3,475.89 → 749.00. Scalar
queries took 558.96 → 582.67 and 771.79 → 759.25. A 128-byte pipe
write followed by a read took 1,427.49 → 1,245.79 and 3,698.23 → 2,224.21.
The four-thread host placements produced different wake and transfer
tails. `b-before` and `b-before-e` compare directly with `k3z` using
separate boots. The first placement's scalar median rose from 719.57
to 782.56; the second fell from 910.78 to 845.71. These noisy pairs do
not support a general speedup claim.

#### Installed pipelines and timer interrupts

[BUG] The original eight-vCPU `k4b` background test failed even though
the eight programs completed. Group 10 reached five simultaneous loans
on CPUs `0x3e`, leaving two eligible APs unused. `b-job8-r2` passed
with the same disk, placement and command. The first log and serial
remain in `b-run-jobs-8.log` and `b-jobs8/serial`.

The broker checked the PIT after each submission. When the tick changed,
the next visit could collect and settle a partial set of returns. A pipe
reader could then block before the remaining stages had been dispatched.
`b-pit-source` deliberately crossed a tick after submission five on a
private build from the frozen source. All six eight-vCPU KVM/TCG runs
reproduced the five-loan result.

[DONE] A single active group now publishes to the remaining eligible
APs from the initial free mask before collecting returns. CPU 0 stays
available to the desktop. Each AP can receive at most one stage during
that pass. Other groups still compete by weighted service. No spin or
interrupt masking was added to the production path. `c-pit-fixed` and
`c-pit-clean*` covered three chains per guest at 8, 16 and 32 CPUs on
KVM and TCG, with and without forced crossing. All 36 chains reached
seven or eight loans and recovered their adjusted frame counts.
The installed binaries built in the private and project directories
have different hashes: the generated Slint source has identical contents
but its absolute pathname is embedded in the binary. Keep their results
separate. `c-gate-pair` verified byte identity for the PVH and native-run
builds against `k4b`.

[DONE] `c-audit-jobs-prod` checked seven corrected production-link
guests across 1/2/4/8/16/32-vCPU KVM and two-vCPU TCG. The eight-stage
chain reached masks `0xfe` at eight CPUs and `0x1fe` at 16/32. All seven
adjusted frame balances matched. Weighted runtime ratios were
1.9534–2.0353. These runs used the harness in `c/preparse.zip`. The
first forced-IRQ harness failed to recognize a CRLF serial record even
though the guest recorded all seven loans. `c/payload.zip` changes
only that line-ending comparison. `--cross-tick` builds its own private
kernel and disk; neither the forced wait nor its marker is in production.
`c-audit-jobs-forced` verified both private builds, four complete
eight-vCPU sessions, 38 files and the original CRLF rejection. All four
sessions used mask `0xfe`, reached seven concurrent loans and recovered
their adjusted frame counts.

[BUG] The four-stage foreground test had a separate delay. A timer
boundary ended the current pass even when more stages could run. The
shell and heartbeat both yielded, admitting the idle task until another
interrupt. In `turns-original`, a disposable build of `d/payload.zip`
crossed a real PIT boundary once per command. The idle task accumulated
service in all 32 intervals across one- and four-vCPU KVM and TCG.
The test excludes time in the compositor and interrupt waits on the
broker's own stack. This establishes a mechanism for a long tail; the
original uninstrumented `b-history` trials did not record task service.

[DONE] `Schedule::Ready` keeps the foreground broker runnable after
the compositor pass. `Schedule::Wait` allows idle when input or another
group must make progress. Timer preemption has a separate accounting
path. The 64-round cap, PIT boundary and heartbeat remain. In the
private `turns-ready` counterpart, all 32 intervals recorded zero idle
service. `turns-independent` verified both binaries, serial records and
frame recovery. Median elapsed TSC in those deliberately interrupted
intervals:

| Accelerator | vCPUs | Original | Corrected |
|---|---:|---:|---:|
| KVM | 1 | 27,417,839 | 3,790,348 |
| KVM | 4 | 27,050,438 | 3,881,799 |
| TCG | 1 | 59,310,149 | 31,402,642 |
| TCG | 4 | 53,790,036 | 25,183,332 |

These instrumented intervals exclude normal launch cost. The permanent
`tools/test_apps_stage.py --cross-tick` exercise also forces a background
PIT crossing after five loans. `e-verify-forced-r2` confirmed eight
foreground returns without idle service and seven background loans on
mask `0xfe` in each eight-vCPU KVM and TCG guest. Adjusted frame counts
returned to 489,167 and 489,165 respectively. The first independent parser
missed an echoed command split by scheduler heartbeat lines. The second
removed only those lines from the echo comparison. It also checked that
the two instrumentation markers were absent from the packaged system.

#### Software standby and USB wake

[DONE] `standby-recompute` independently checked the six original KVM
boots, per-thread `schedstat` samples, serial, media and eight additional
USB lifecycle boots. The isolated test used CPUs 5/7/9/10/11. AP execution
was zero. BSP percentages of one host core during the quiet interval:

| Controller | Keyboard trial, k4b → experiment | Power trial, k4b → experiment |
|---|---:|---:|
| Intel Q35, xHCI | 0.30671 → 0.14899 | 0.35653 → 0.14537 |
| AMD Q35, xHCI | 0.37588 → 0.14592 | 0.38506 → 0.15862 |
| i440FX, UHCI | 0.30420 → 0.12119 | 0.25057 → 0.13419 |

These are paired virtual CPU observations, one per configuration and
wake source. Both builds met the 0.46% threshold in this placement. The
earlier [six misses](visual-overhaul-progress.md#installed-desktop-and-live-k4b)
remain recorded. The experiment used 38–39 full USB passes in the longer
cycle and 24 in the shorter one. It preserved the standby PIT rate.
The production source comparison in `d-source-check` verified the three
Rust files against `s0/source` and identified `tools/test_kernel_sleep.py`
as the only other bundled change since `c/payload.zip`.

`--usb-wake` checks keyboard removal with Shift held, a fresh attachment,
non-wake keys, black output, fresh Escape, resumed typing and shutdown.
A separate guest loses the controller's PCI decoder while asleep. The
power button still wakes it. A subsequent suspend is refused and all
11 xHCI or two UHCI DMA pages remain pinned through shutdown. Normal
shutdown released every grant. These tests cover device detach and
controller decoder loss on virtual Q35. Firmware S3/S4, physical USB
controllers and electrical energy measurements remain open.

[DONE] `d-gate-confirm` rechecked the independently linked native image
against the gate and experiment. All three SHA-256 values were
`4a6230b6eeef0fa6e327dbfd052936d82a93c06b387a45b672e37afd8da4a932`.
`d-audited-concurrency` checked 264 concurrency and 26 security boots,
240 frame recoveries, 6,840 AP remaps and 83,328 acknowledgements.
`d-audited-firmware` checked firmware, power, DMA ownership and ten
recovered profiles. The initial storage verifier looked for a packaged
`k4d` Live binary. `d-dma-replay` used the verified native link instead
and rechecked 102 boots, 168 grants, 280 wraps, 758 out-of-order
completions and 46 ext4 volumes. `k4d` was never packaged.

[DONE] `d-rechecked-standby-r2` verified 1,225 files from 12 alternating
`k4b`/`k4d` boots plus 16 controller replug and quarantine cases. Each
boot measured keyboard and power wake. All 12 paired BSP observations
improved, from 0.34462–0.57687% to 0.13475–0.19941% of one host core.
Eight old observations exceeded 0.46%; every new observation stayed
below it. AP time remained zero. The first audit ran before the last
measurement had published its index; that failure remains recorded.

[DONE] `e-standby-audit` checked the packaged Live kernel against `k4b`
in 12 alternating boots on CPUs 12/13/17/18/19, plus 16 controller
scenarios. It checked 1,227 files. Per-thread `schedstat` showed no AP
execution. Each row covers two keyboard and two power-button intervals;
readings are percentages of one host logical CPU on the BSP.

| Virtual controller | k4b range | k4e range | Samples above 0.46%, k4b → k4e |
|---|---:|---:|---:|
| Intel Q35 xHCI | 0.58191–0.66342 | 0.18605–0.20751 | 4 → 0 |
| AMD Q35 xHCI | 0.56971–0.64662 | 0.20428–0.21307 | 4 → 0 |
| i440FX UHCI | 0.40617–0.47589 | 0.13601–0.15718 | 2 → 0 |

All 12 pairs improved. Each USB replug case released its DMA pages at
shutdown. Each decoder-loss case kept two UHCI or 11 xHCI pages pinned.
This tests software S0 in QEMU. Electrical power and firmware sleep
remain unmeasured.

#### Scaling and desktop results on k4b

[DONE] `b-checked-scale4`, `b-checked-scale8` and `b-checked-barrier`
each verified 84 cold boots and 2,688 sums. Ratios divide the original
median TSC by the candidate median. Each configuration used seven pairs.

| Host cores and filter start | 1 CPU | 2 | 4 | 8 | 16 | 32 |
|---|---:|---:|---:|---:|---:|---:|
| Four, ordinary | 0.9968 | 1.8326 | 3.0934 | 2.6605 | 2.7042 | 2.6463 |
| Eight, ordinary | 1.0313 | 1.9737 | 3.3809 | 3.1552 | 3.3696 | 3.3275 |
| Eight, common release | 1.0243 | 1.9377 | 3.6858 | 7.4559 | 6.1523 | 7.1954 |

All pairs at two or more vCPUs improved. Simultaneous release separates
worker execution from much of the cost of staging 32 threads. Normal
launch remains slower at high counts. `b-checked-desktop` found live
heap use of 101,286,208 → 11,173,987 bytes and committed capacity of
167,772,160 → 15,130,624 bytes. Four-vCPU median/p95 in milliseconds:
move 14.1/26.1 → 14.3/25.0, resize 13.8/22.6 → 14.0/17.4, workspace
44.8/53.1 → 45.0/53.2, overview 42.2/56.6 → 42.5/59.7, Settings
15.6/17.1 → 15.0/17.9. These small median changes were mixed.

[PARTIAL] `b-history-audit` verified 61 files. At one and four vCPUs
the single-stage prompt medians were 1.649 → 1.421 and 1.569 → 1.541 ms.
Four stages took 2.766 → 1.968 and 2.967 → 2.491 ms. The latter p95
rose from 5.244 to 12.806 ms, despite a lower median in six of seven
pairs. The tests overlapped other guest activity.

#### CPU time and repeated comparisons on k4b

[DONE] `b-checked-work` reopened 42 pinned boots and 1,344 sums.
The same fixed set of 32 workers ran eight passes each. Elapsed and
aggregate vCPU service are medians in seconds for seven alternating
pairs. The dedicated host CPUs for the workers were 12–19.

| vCPUs | Elapsed, original → k4b | Aggregate service, original → k4b | Pairs with lower elapsed / service |
|---|---:|---:|---:|
| 1 | 3.737207 → 3.595939 | 3.719291 → 3.583618 | 2 / 2 |
| 4 | 3.520911 → 0.872022 | 3.503955 → 3.464198 | 7 / 1 |
| 8 | 3.300407 → 0.474633 | 3.288561 → 3.761643 | 7 / 1 |

The eight-CPU run completed 85.6% sooner with 14.4% more aggregate
service at the medians. At four CPUs the median service fell by 1.1%
although six individual pairs increased. Host execution time includes
virtualization overhead and depends on host frequency. It does not
establish energy savings. No AP time accrued in the separate idle windows.

[PARTIAL] `b-audit-pairs` rechecked the serialized benchmark groups,
their placements, media and raw outputs. Other test jobs could still run
on this host. One/four-vCPU medians in TSC units, original → k4b:

| Probe | One vCPU | Four vCPUs |
|---|---:|---:|
| 8,192 scalar calls | 1,752,110 → 1,704,072 | 2,113,694 → 1,773,254 |
| 128 spawn/join cycles | 654,390 → 523,330 | 822,918 → 527,426 |
| Map, touch and retire 2,048 pages | 5,757,050 → 5,736,810 | 6,959,996 → 5,635,866 |
| Timer edge, median / p95 | 10,101 / 19,504 → 8,613 / 16,008 | 7,682 / 12,358 → 7,149 / 10,760 |
| Round trip, median / p95 | 3,164 / 3,958 → 3,250 / 4,446 | 3,172 / 4,038 → 2,930 / 3,244 |
| 1,024 messages, lower bound | 4,521,984 → 4,587,520 | 24,576,000 → 15,073,280 |

The native ID pair on CPUs 0/2/4/6 fell from 960.20 to 398.19 TSC
and the ELF ID pair from 990.93 to 430.12. Scalar pairs took 409.88 →
405.34 TSC (five of seven improved). On 12–15 the ID pairs fell from
2,829.85 to 603.03 and 2,770.73 to 632.68. Scalar pairs took 631.04 →
611.96, with only one individual improvement. Against `k3z` the 4 KiB
pipe write/read pair increased from 1,120.24 to 1,316.98 on 0/2/4/6
and 2,200 to 2,409.83 on 12–15. These observations retain both
the original comparison and the more recent regression.

`b-lower-family` alternated `k3z` and `k4b` on host CPUs 8/9 for
45 guest seconds per launch. Completed batches at 1/2/4/8/16/32 vCPUs:
26,446 → 30,002; 19,639 → 16,190; 11,220 → 10,481; 9,590 → 9,267;
8,038 → 8,366; 6,696 → 6,610. All sums, identities and frame balances
matched. One pair per count is insufficient for a throughput guarantee.

The paired ATA profile test improved all seven samples for stat, byte,
block and EOF probes (118,299 → 62,257, 121,812 → 66,306, 121,330 →
67,653 and 118,242 → 61,679 TSC per operation). Durable write medians
rose from 137,399,806 to 139,048,996; only two pairs improved. On the
network repeat, both cards returned all 2,048 UDP replies and transferred
128 MiB of verified payload in each direction. `low-net-recheck`
confirmed 141.690 MiB/s on VirtIO-Net and 152.832 MiB/s on E1000E.

#### Storage, devices and installed software on k4b

[DONE] `b-matrix-audit-fresh` verified seven fresh installations:
BIOS ATA and AHCI on KVM, BIOS NVMe on TCG, UEFI ATA on TCG, UEFI
AHCI on KVM, UEFI NVMe on both. `b-checked-install` covers 42 stopped
volumes, 81 screenshots, the six-entry GPTs and the embedded system
kernel. `b-offline-qa` rebuilt the extracted sources without network
access. `b-linux-control` checked Linux-written 16/32/64 MiB ext4
images, ATA and NVMe exchange and wrapped JBD2 replay. `b-recovery-proof-r2`
verified corrupted media refusal, interrupted copy, retry guards and
publication recovery on KVM and TCG. The TCG retry and Linux exchange
used a process-local QEMU event-monitor control. Initial empty serials
remain recorded. `b-receipt-damage-r3` checked four receipt groups and
eight damaged ATA/NVMe package records.

[DONE] `b-installed-checks` covered 24 firmware boots, 50 controller
snapshots, 20 device boots, ten recovered profiles and 16 power tests
(12 S5 shutdowns, eight restarts and four refusals). Streaming and
retirement included 102 boots, 168 DMA grants, 280 wraps, 754 reordered
completions and 46 ext4 volumes. `b-pci-audit` checked 63,366 translation
entries in 2,196 tables across 100 snapshots. `b-apps-proof` covered
48 launches as owner, a reboot, Browser failover, account policy,
hotplug, Servo, 48 layout cycles and network transfers. `b-update-traces`
verified the separate test signing roots, rollback and restoration.
These are emulated devices and disposable disks.

[DONE] In the original seven-pair installed file test, medians for
`put` at 1/4 vCPUs changed from 120.003/122.048 to 109.338/105.587 ms
on ATA and from 49.579/46.698 to 46.628/43.496 ms on NVMe. The same
57,344 bytes required 112 → 10 ATA and 14 → 10 NVMe writes with all
five flushes preserved. `cat` at 1/4 vCPUs took 1.322/2.158 →
2.119/1.521 ms on ATA and 1.723/2.350 → 1.244/2.395 ms on NVMe.
`b-checked-ata` and `b-checked-nvme` each checked 28 transcripts and
28 stopped ext4 volumes. The overlapping `b-run-net` runs returned
2,048/2,048 UDP replies on each model. Bidirectional 128 MiB TCP
transfers reached 27.801 MiB/s each way on VirtIO-Net and 30.672 on
E1000E. Concurrent host work limits the timing comparison.

#### Separating firmware delays from kernel startup

[DONE] `b-read-extent-recheck` verified 13 actively observed disk-only
UEFI boots. Each had a distinct kernel and direct-map layout. Counting
aligned 32 KiB reads entirely inside the actual FAT extents gave 714
for `system.bin` and 2,534 for `browser.elf`. The first verifier used
the wrong size-only estimate. KVM times to the first kernel banner
were 45.991–47.402 s on ATA, 4.332–5.606 s on AHCI and 3.521–4.556 s
on NVMe. Login took another 0.148–0.305 s. The ATA Browser interval
alone occupied approximately 30.06–30.85 s before kernel entry.

[BUG] `b-host-verifier-r3` checked 80 pre-monitor observations, retaining
another 24 invalid EFI verdicts separately. In the latter the observer
had reloaded the OS markers before testing a standalone EFI program.
On the system QEMU, 13/16 default runs and 16/16 process-local epoll
controls passed. During two misses the main thread slept in `ppoll`,
ring 8 advanced on another thread, and eventfd 7 remained pending
without a poll registration. The system emulator was left unchanged.

Two private builds used the signature-checked QEMU 11.2.0 tarball and
the [upstream AIO test and rearm proposal](https://lists.gnu.org/archive/html/qemu-devel/2026-12/msg03171.html).
Stock failed `/aio-gsource/event/poll-rearm` and passed the remaining
27 AIO cases. The patched build passed all 28. Both passed six thread-pool
cases. Stock passed 11/12 installed NVMe boots and 11/12 corrected
standalone EFI trials. The rearm build passed all 24. Stock trial 4
stalled before Voryael entry with eventfd 7 pending for 18.137 s.
Standalone trial 9 failed discovery after 147,456 bytes and a 20.153 s
pending interval. This reproduces a host problem independently of the
guest kernel. No modified emulator or test hook ships in the images.

[DONE] `b-legacy-evidence-r2` independently checked 83 files for a
different failure mode. All six isolated BIOS boots on host CPUs 5/7
reached the required prompt in 10.223–12.840 s. With three guests
sharing those two logical CPUs, all six missed the unchanged 45 s
deadline across stock and epoll controls. Five had empty serial logs:
the CPU was still in firmware (`CS=f000`), the screenshots showed
Limine loading Browser, and reads advanced in the final two seconds.
The sixth reached kernel entry after 43.343 s and was starting the
desktop. No failed read or prolonged pending notification was observed.
This explains the controlled contention failures. Earlier empty serials
without register or I/O samples remain unattributed.

### Previous reconciled checkpoint: k3z

The local Voryael v0.7.1 — Pulsar build `k3z` and its
[Installer and Live payloads](filesystem-overhaul-progress.md#pulsar-kernel-media)
are distinct from the earlier checkpoints below. `z-*` logs are under
`target/p071/k3/`, installed disks under `target/p071/k2/tests/k3z-*`.
The 706-file build snapshot `k3z.tar` has SHA-256
`3ebf00809eb62c94e09f65a51efad01f0a70005f3fe4be449013028f120a27fc`.
Against the 603-file post-ext4 reference, `k3z-initial-changes.json`
records 207 modified files and 103 additions, including 167 changed or
new paths under `kernel/`. This comparison excludes the earlier migration
from the Git base. The subsequent reports and host-only OVMF diagnostic
are outside the snapshot.

[DONE] `z-host-build`, `z-host-tests`, `z-fat`, `z-all`, the three
feature checks and `z-gate` passed. The locked workspace passed 265 tests
with zero failures; the one ignored FAT case passed separately. Warnings
remain. The kernel checks included a direct PVH boot with VGA output,
demand paging and shell, and Limine, compatibility, core, platform,
DMA and hardware gates. The final experimental Live link `z6/native.bin`,
frozen link `z/native.bin`, independently linked `build/k3z/native.bin`
and extracted Live image agree byte for byte.

#### Scheduling, memory and compatibility on k3z

The intermediate links tested individual changes before packaging:

| Link | Change and regression coverage |
|---|---|
| `z0` | Inode seals and quota-backed anonymous shared mappings. Twelve KVM/TCG temporary-file guests covered alias permissions, futex wake and partial reuse. |
| `z1` | Inline single-frame backing and one private page for short stacks. Sixty guests covered sparse backing, temporary files, lifecycle, families and fork failure. |
| `z2` | Collapse sparse metadata on removal, share the single frame across fork, resolve private COW and publish aligned demand-zero runs. Seventy-two guests included shared mappings and directory reuse. |
| `z3` | Clear unpublished direct-map pages with `rep stosq`. In 14 cold KVM pairs, spawn/join improved in all 14, the complete mapping cycle in 13 and first touch in eight. Separate KVM/TCG security, mapping, I/O and paging suites passed. |
| `z4` | Transfer a boxed service through a typed mailbox, retain its lease at the broker and interrupt cancelled remote slices. Twenty-four paired guests checked affinity, concurrent progress, ownership and recovery. |
| `z5` | Stream and counter readiness queues, descriptor timers, pipe queries, masked waits and revocation. Thirty-six blocking, compatibility and temporary-file guests passed. |
| `z6` | Elect the oldest eligible child across both parents, account cancelled work, preflight split reads and account absolute realtime overruns. Rechecked below with the production Live bytes. |

[DONE] `z-verified-services.log` checks the strict rebuilt fixture, both
modules in each test ISO, the Live kernel and every transcript. Two runs
per accelerator and CPU count (1, 2, 4, 8, 16, 32) exercised a 36-child
family competing with a second parent for the same CPU. The two families
completed 8,208 and 1,980 remote dispatches. Parents ran 2,132 turns
while their first family's children were away. The single-CPU cases
ran locally. The deliberate child protection fault was contained and all
24 boots recovered their starting frame count. A reschedule IPI requests
cancellation; the broker waits for ownership before teardown. Parent
exit, quota refusal and orphan retirement use that same rule.

[DONE] The same audit verifies 24 blocking and 12 temporary-file boots,
including the blocking and temporary rows in the full matrix. It checks
256 reverse-queued watches, final-close removal, short event batches,
level/edge/one-shot operation, mask restoration, failed split-counter
copy-out, realtime overruns, write seals and shared futex aliases.
All 36 recovered their starting frame count. The [ELF inventory](../INTERFACES.md#elf-compatibility-and-posix-scope)
lists the supported operations. Nested pollers and general persistent
shared mappings remain unsupported.

[DONE] `z-checked-core.log` covers 19 probes at six CPU counts on
each accelerator: 228 boots, 204 measured frame recoveries, 5,814 AP
remaps and 83,328 TLB acknowledgements. Another 26 security boots passed.
`z-checked-deadlines.log` verifies four deadline boots separately.
One process-tree test reached 521 simultaneous processes. The sustained
family workload completed 61,632 KVM and 7,598 TCG batches across 12
guests: 553,840 forks and 2,215,360 joins (`z-verified-families.log`).
These totals depend on the time each guest spent running.

[DONE] Four KVM CPUs completed one million allocator rounds and 3,000,003
remote operations (`z-soak.log`, `z-checked-sustained.log`). At 96 MiB,
32 vCPUs repeated the historical fork-failure test 16 times on host CPUs
8–9 and 16 times on 10–11. Both sets alternated placing all APs on one
host CPU and sharing both CPUs. All 32 recovered frames and completed
1,032,192 worker operations under the original 300-tick join bound.
The first auditor assumed 10–11 for both placements and failed. The
corrected check verifies the recorded host pair and each vCPU mask
(`z-reaudit-pressure`, `z-previous-placement-verified`). The
[historical worker timeout](#small-memory-smp-verification) reproduced
three times on the old allocator under higher contention.
KVM warns when 32 vCPUs exceed the host's 20 logical CPUs.

#### Storage, devices and power on k3z

[DONE] Each of `z-verified-disks-k` and `z-verified-disks-t` checks 44
boots, 17 stopped ext4 volumes and 28 measured recoveries across mapping,
asynchronous I/O, limits, networking, swap and error injection. The
Intel and AMD streaming tests on both accelerators checked 30 boots, 280
ring wraps, 788 out-of-order completions and ten stopped volumes. Another
36 controller stops and 36 recovery boots checked 108 DMA grants and
36 volumes (`z-checked-stream`, `z-checked-retire`).

[DONE] `z-checked-firmware` verified 24 topology, frequency and synthetic
sensor boots and 14 rendered frames. `z-checked-power` verified 16 boots,
12 S5 transitions, eight restarts and four refusals. The 20 controller
fault boots retained 50 translation snapshots. Hardware power transitions,
EC data and GPU, radio, storage and DMA operation remain [UNTESTED].
TCG masks AMD TOPOEXT; the extended AMD profile used KVM.

[DONE] `z-checked-idle` compares three snapshots per guest against nine
raw transcripts. Over the quiet interval the sum of vCPU execution times
as a fraction of one logical CPU was 0.353–0.417% on KVM and 0.853–0.936%
on TCG. `z-sleep-cost` places four KVM vCPUs and the main thread on
separate logical CPUs, alternating `k3y` and `k3z` for Intel and AMD.
Each kernel supplied eight suspended intervals. Per-thread `schedstat`
gave 0.35156–0.40679% and 0.33747–0.40520% BSP execution respectively;
all AP deltas were zero. Coarse task ticks reached 0.909% on `k3z`.
Keep both readings. A 10 ms tick is 0.45 percentage points in 2.2 s.
These are host execution measurements. They cannot establish electrical
power or physical idle-state residency.

[DONE] `z-checked-pci.log` covers 22 boots, 148 states, 100 snapshots,
2,224 translation tables and 64,276 leaves. The full Intel and AMD Q35
cases held 18 domains each. `z-checked-profiles` verified cold recovery
of all ten fault-injection profiles. Network checks returned 2,048 of
2,048 UDP replies and transferred 128 MiB of TCP data each way. Recorded
rates were 81.88 MiB/s on VirtIO-Net and 72.39 MiB/s on E1000E.
See the [installation and recovery tests](filesystem-overhaul-progress.md#pulsar-kernel-media),
[firmware failures and controls](filesystem-overhaul-progress.md#cold-firmware-boots-on-k3z)
and [installed application checks](visual-overhaul-progress.md#installed-desktop-and-live-k3z).

#### Performance on k3z

These are paired QEMU/KVM medians from the post-ext4 reference to `k3z`.
Each condition used seven alternating cold pairs. Timings in TSC units
are guest time-stamp counter deltas. They include periods when a vCPU
was descheduled. The original qualification overlapped other tests.
Keep the initial, individually pinned and lower-contention runs separate.
`z-verified-all-bench.log` reconciles 238 serials and 464 distinct files
for the original CPU, storage and desktop groups. The baseline image,
guest binaries, placement, sample counts and proofs are retained locally.

| Workload | 1 vCPU, reference → k3z | 4 vCPUs, reference → k3z |
|---|---:|---:|
| Initial bench boot through shell, seconds | 2.624 → 2.424 | 2.825 → 2.524 |
| 4,096 yields | 6,940,414 → 6,448,460 | 6,500,778 → 2,032,078 |
| 2,048 compatibility pipe transfers | 4,115,360 → 3,237,892 | 4,183,382 → 2,994,514 |
| 1,024 messages, rounded down | 8,781,824 → 9,306,112 | 94,502,912 → 42,139,648 |
| Installed ATA `put`, ms | 124.448 → 106.904 | 117.132 → 101.359 |
| Installed NVMe `put`, ms | 48.962 → 45.943 | 46.719 → 44.977 |

Both storage tests wrote the same 57,344 bytes with five flushes. The
number of writes fell from 112 to ten on ATA and 14 to ten on NVMe.
On the one-vCPU ATA profile workload (`z-profile`), stat, byte read,
block read and EOF fell from 172,710, 174,850, 176,876 and 170,919 to
93,136, 98,098, 116,547 and 94,959 TSC respectively, lower in every
pair. The write median rose from 175,497,806 to 180,531,924 despite
four lower pairs.

`z-fixed` and `z-lower` each have a 285-file proof. The latter repeated
the four workloads on logical CPUs 0, 2, 4 and 6 with QEMU's main thread
on 8 after the large parallel groups completed.

| Lower-contention workload | 1 vCPU | 4 vCPUs |
|---|---:|---:|
| 8,192 version queries | 1,663,730 → 1,732,706 | 1,693,628 → 1,655,446 |
| 128 spawn/join pairs | 626,074 → 514,694 | 652,968 → 500,418 |
| First touch of 2,048 pages | 4,728,086 → 4,410,334 | 4,562,450 → 4,459,270 |
| Map, touch, discard, read and unmap | 5,966,094 → 5,654,824 | 5,889,352 → 5,673,032 |
| Timer edge, median / p95 | 5,888 / 9,400 → 5,896 / 9,360 | 5,634 / 8,290 → 5,801 / 8,812 |
| Parked peer wake, median / p95 | 1,524 / 1,700 → 1,498 / 1,534 | 1,582 / 1,822 → 1,496 / 1,610 |
| Round trip, median / p95 | 3,054 / 3,402 → 3,000 / 3,066 | 3,168 / 3,660 → 2,996 / 3,224 |
| 1,024 messages, rounded down | 8,060,928 → 7,733,248 | 28,114,944 → 20,578,304 |

The timer test brackets two clock calls across a tick. The handoff test
includes the userspace calls. Neither isolates a bare context switch.
Spawn/join improved in all 14 pairs of each pinned series. The complete
mapping cycle improved in 12 of 14 lower-contention pairs. Version calls
improved in six, and only four in `z-fixed`. The initial one-vCPU pinned
wake p95 rose from 2,942 to 3,036 and round trip from 5,800 to 6,066.
The timer median and tail changed direction between runs.

`z-lower-cost` and `z-lower-cost-e` each recorded 28 boots with one
vCPU pinned to each listed host CPU. The inner loops below time **two**
calls per iteration. A pipe iteration writes and reads 128 bytes.

| TSC per iteration | CPUs 0,2,4,6 | CPUs 12–15 |
|---|---:|---:|
| Native TID | 912.09 → 400.90 | 2,538.63 → 577.60 |
| Compatibility TID | 926.76 → 404.60 | 2,540.77 → 590.77 |
| Native ABI version | 395.57 → 398.86 | 568.92 → 572.04 |
| Compatibility pipe | 994.38 → 826.78 | 2,694.27 → 1,718.33 |

Both TID and pipe tests improved in every pair at each placement. Version
queries improved in two of seven pairs on the first placement and none
on the second. `z-cost` and `z-cost-e` also measured higher version medians
(706.19 → 718.29 and 759.36 → 809.70). Eight TCG trace boots checked
785,640 returns across 250 distinct paths. Typical guest instruction
counts changed from 262 to 34 for native TID, 265 to 28 for compatibility
TID, 21 to 27 for version and 24 to 30 for ticks. The scalar gate checks
the pending placement, user addresses and shared trap budget. Wake grew
from 377 to 560 instructions; a switch fell from 1,434 to 1,395. Counts
alone do not predict KVM latency. `z-abi-path-check.log` preserves a failed
assertion expecting the older XSAVE sequence. `z-abi-path-recheck.log`
verified the original traces with checks for the current legacy save,
all 16 AVX high halves, state clearing and restoration.

The 32-thread filter uses the same guest program per pair. A separate
Rust calculation checks every sum. Speedup is reference median elapsed
TSC divided by current median at the **same** vCPU count.

| Host cores and release | 1 | 2 | 4 | 8 | 16 | 32 vCPUs |
|---|---:|---:|---:|---:|---:|---:|
| Four, start as created | 0.987× | 1.076× | 1.976× | 2.241× | 2.448× | 2.551× |
| Eight, start as created | 1.025× | 1.142× | 1.780× | 2.524× | 2.730× | 2.898× |
| Eight, time after common release | 0.991× | 1.186× | 2.906× | 6.065× | 5.884× | 5.832× |

The three groups cover 252 cold boots and 8,064 sums. The eight-pass
workload adds 42 boots and 1,344 sums (`z-verified-work`). At 1, 4 and
8 vCPUs, elapsed medians were 5.695 → 5.825, 6.969 → 2.247 and
7.046 → 1.199 s. Total host vCPU time rose 2.26%, 27.72% and 30.44%.
Every four- and eight-vCPU pair took less elapsed time and more total
execution time. At eight vCPUs the reference itself varied from 3.28
to 7.70 s. This variation limits comparisons with earlier checkpoints.

`z-lower-work-check` independently matched 42 more guests, 1,344 sums,
the program and all host task counters. At 1, 4 and 8 vCPUs elapsed
medians were 3.546 → 3.583, 3.306 → 0.937 and 3.467 → 0.507 s.
Aggregate execution changed by +1.01%, +11.47% and +10.09%. In all
14 parallel pairs the elapsed time fell and total vCPU execution rose.
All APs used zero sampled execution time during the subsequent three
idle seconds. These repeats serialized the benchmark groups. Host load
was uncontrolled; some development builds and functional probes ran
during the desktop and fixed-work groups.

The installed NVMe history test measured Enter to serial prompt after a
warm-up, 16 samples per workload per boot. `z-checked-history` checked
each byte range and all 85 launch IDs per guest. The one-stage median
rose from 1.872 to 1.903 ms at one vCPU and 1.689 to 1.898 ms at four.
Four stages took 4.320 → 3.871 ms and 3.222 → 4.199 ms respectively.
The four-vCPU pipeline p95 rose from 9.031 to 17.374 ms.

`z-lower-history-check` repeated all 28 boots with the same observer,
main-thread and vCPU placements and verified 61 files. The one-stage
median fell from 1.396 to 1.298 ms at one vCPU (six lower pairs), and
1.302 to 1.275 ms at four (four lower pairs). All 14 four-stage pairs
were faster: 2.282 → 1.626 ms and 2.422 → 1.833 ms. The corresponding
pipeline p95s were 4.165 → 2.709 and 3.291 → 2.407 ms. At four vCPUs
the first launch marker moved only 0.949 → 0.874 ms. The improvement
therefore extends past accepting Enter and starting the first program.
The earlier four-vCPU slowdown did not recur under lighter host load.

At 1024×768 the desktop used 101,286,208 → 11,173,987 live heap bytes
and 167,772,160 → 15,130,624 committed bytes in both initial comparisons.
The table gives median milliseconds. The pinned column used hosts
0, 2, 4, 6, 8 and 10; the last column gives the pinned p95.

| Action | Initial | Pinned | Pinned p95 |
|---|---:|---:|---:|
| Move | 16.9 → 16.5 | 13.8 → 15.8 | 28.6 → 30.8 |
| Resize | 17.2 → 15.8 | 14.4 → 13.4 | 26.5 → 23.9 |
| Workspace | 50.2 → 50.0 | 46.4 → 48.2 | 55.1 → 89.0 |
| Overview | 45.6 → 44.4 | 41.6 → 42.7 | 57.3 → 64.9 |
| Settings | 22.3 → 17.6 | 16.2 → 19.6 | 18.4 → 32.9 |

Settings has only seven samples per side; its p95 is the maximum.
In the pinned run three seconds of idle used 0.0072 → 0.0076 aggregate
vCPU seconds and pointer movement used 0.0213 → 0.0220. The unpinned
move and Settings tails also regressed. Neither run measures electrical
power or physical display latency.

`z-lower-placed-check` verified a further 14 boots and 88 files on the
same pinned placement. Move and resize medians were 13.0 ms for both
kernels, with p95s of 19.1 → 22.4 and 18.4 → 22.1 ms. Workspace,
overview and Settings medians were 42.9 → 43.0, 39.8 → 40.7 and
13.6 → 13.9 ms, with p95s of 50.3 → 49.7, 44.9 → 46.6 and
13.8 → 14.9 ms. Idle used 0.0096 s on both kernels and pointer
movement used 0.0240 → 0.0244 s. All seven pairs reproduced the heap
reductions. The unusually high workspace p95 did not recur; movement
and resize still have slower tails in this control.

### Previous checkpoint: k3y

[DONE] `k3y-evidence.sha256` indexes 10,911 files, 99 commands and
52 audits; `k3y-inputs.tar` preserves 107 supporting inputs. The index
hash is `3326071f758c928313dc4e92b324b6142f47ea327878ade1e6f1c3da42f2ed83`.
It retains the 4K timeout, empty first TCG pressure transcript, two
pre-entry OVMF failures and three coarse suspend samples over the 0.46%
historical ceiling. Repeat tests and functional checks have separate
records. The original filenames in the distribution directories now
identify newer local builds.

`k3y` follows `k3w` with two changes to the file and application
paths. It uses the same post-ext4 reference for comparisons. Local files
named `y-*` are in `target/p071/k3/`; `k3y-*` installation records are
in `target/p071/k2/tests/`. These are internal checkpoints for the same
unpublished version.

[DONE] The locked workspace build passed, as did all targets and separate
kernel checks for `native-run`, `installer-media` and `installed-system`.
The 265 passing tests include 77 kernel core cases. The single ignored
FAT generation test passed separately. Warnings remain. `y-gate.log`
records the PVH direct boot, VGA output, Limine link, compatibility
ELF startup, platform, DMA, core and hardware gates.

#### Profile access and application launch

[DONE] A native profile operation used to walk the same path more than
once while holding a mount lock. `SelectedFile` combines an owned path
reference with the expected mount, inode and generation. Each operation
checks the entire path, ancestor search, single-link and symlink policy,
identity and requested access. The resulting inode stays inside the
locked operation. A conditional save also compares size and original
bytes before committing. `x-selected2.log` covers stale tokens, evicted
lookup entries, replacement, remount, chmod, aliases and truncation.

`profile_cost.py` used the same program and initial ATA data in seven
alternating cold KVM pairs at one vCPU. QEMU and its vCPU were pinned
to host CPUs 1 and 3. Each boot reports the median of five trials of
64 queries or one write. `y-pread/verified.json` indexes 82 files,
including the checked program, boot media, placements and stopped
filesystems. The output bytes and `e2fsck -fn` passed for all 14.

| Guest TSC units per operation | Post-ext4 | k3y | Pairs with lower cost |
|---|---:|---:|---:|
| Stat | 123,979 | 63,789 | 7/7 |
| One byte | 126,985 | 65,587 | 7/7 |
| 4 KiB | 127,901 | 70,619 | 7/7 |
| EOF | 124,332 | 63,272 | 7/7 |
| Write | 138,482,676 | 138,083,018 | 3/7 |

The read path improved consistently. These samples do not establish a
write speedup. They include the existing journal durability barriers.
The earlier `w-pread` and `x-pread` runs each have their own paired
reference; the absolute timings between those runs are not comparable.

[DONE] The installed broker selects the active package receipt once per
synchronous pipeline, on the first bundled stage. It checks every bundled
stage against that selection. The selection expires at the end of job
construction, including on failure. Committing a removal therefore affects
the next command, while staging alone leaves the active set unchanged.
NVMe reads sectors 2049 and 3970 through independent DMA slots with one
submission doorbell. The driver preflights the entire address list and
routes each completion by CID to its caller's output position.

`tools/bench_launch.py` submits a command from history, records the first
launch and waits for output and the next prompt. There is one warm-up
per workload per boot followed by 16 measured launches. Each row pools
112 observations per kernel from seven paired cold boots. The QMP
observer, QEMU main thread and vCPUs have separate placements on host
CPUs 0, 2, 4, 6, 12 and 13 as needed. `y-checked-history.log` recomputes
the distributions and checks serial offsets, expected output and 85
consecutive PIDs per boot across 28 boots. The NVMe disks use the same
enrolled profile. This is Enter-to-serial latency, including QMP input.

| vCPUs | Stages | Median to first launch, ms | Median to prompt, ms | Prompt p95, ms | Lower prompt median |
|---:|---:|---:|---:|---:|---:|
| 1 | 1 | 1.103 → 0.994 | 1.517 → 1.420 | 1.885 → 1.664 | 6/7 |
| 1 | 4 | 1.129 → 1.015 | 2.549 → 1.778 | 3.156 → 2.018 | 7/7 |
| 4 | 1 | 0.942 → 0.928 | 1.383 → 1.381 | 1.709 → 1.677 | 4/7 |
| 4 | 4 | 1.057 → 0.981 | 2.671 → 2.062 | 3.312 → 2.366 | 6/7 |

The four-stage regression reproduced on `k3w` at both CPU counts
(`w-checked-history2.log`: 2.561 → 3.412 and 2.818 → 3.717 ms).
The new four-stage medians are 30.2% and 22.8% below their own
post-ext4 controls. The four-vCPU one-stage result is effectively flat.

### Previous checkpoint: k3w

[DONE] The `k3w` [distribution record](filesystem-overhaul-progress.md#previous-images-k3w)
identifies all three payloads. The Live kernel, the independent release
link `build/k3w/native.bin` and `../k3/w/native.bin` have identical bytes.
The installed system and installer have separate feature sets. References
to `s0z` below describe the preceding checkpoint. Its 690 source files
were saved in `../k3/s0z.tar` before this increment. The benchmark baseline
remains the 603-file post-ext4 reference.

#### Kernel and concurrency verification

[DONE] Evidence here uses `target/p071/k3/` unless stated otherwise.
`w-host-build`, `w-host-tests`, `w-all`, `w-nat-targets`, `w-all-features`
and `w-inst-targets` record the offline locked workspace build, tests,
all-target checks and the three kernel configurations. There were 263
passes, zero failures and one ignored FAT generation test. `w-fat` ran
that test separately and passed. Warnings remain. `w-gate` records PVH
link and direct boot, Limine link, unit tests, compatibility ELF startup,
platform, DMA, core and hardware tests. The last three exercise QEMU.

| Test | Result on the Live kernel |
|---|---|
| `w-parallel`, `w-parallel-t` | 19 workloads × 1/2/4/8/16/32 vCPUs × KVM/TCG. 228 passes, 204 measured frame recoveries, 5,814 AP remaps and 83,328 invalidation acknowledgements. |
| `w-security`, `w-security-t` | 14 KVM and 12 TCG boots. ELF layout variation, entropy availability, RELRO, inaccessible stack guard, NX and service isolation checked against the guest fault records. |
| `w-deadline`, `w-deadline-t` | Both 1 and 4 vCPUs reached status 512 on the final broker call and recovered all measured frames. |
| `w-soak` | 1,000,000 allocation rounds, 3,000,003 remote loans, 207,557 direct handoffs. Recovered 253,313 free frames, 180,583 live bytes and 4,194,304 committed bytes. |
| `w-pressure` | Sixteen 96 MiB KVM boots with 32 vCPUs on host CPUs 10–11. Alternated forced BSP/AP separation with shared placement. Every guest completed 32,256 lane operations, recovered its original frame count and retried after 32 failed forks. |

`audit.py` reopens the per-test boot media, checks the embedded program,
kernel and configuration and parses the hashed serial transcripts. The
parallel/family overlap handshakes use `--pin-overlap` to keep their two
endpoints on distinct host CPUs. Other cases include oversubscription;
32 vCPUs exceed the host's 20 logical processors. `storage_audit.py`
also checks the pressure-test placement and QMP counters. The two
dispatches each use a different physical frame. Removing the final mapping
causes the third invalidation. The 300-tick admission and join bounds
are unchanged. Both lanes now report arrival before the BSP releases the
APs by IPI. See the [later timeout replay](#small-memory-smp-verification).

[DONE] `w-family` and `w-family-t` ran six CPU counts each for at least
4,500 ticks per guest. Every guest checked its arithmetic and reclaimed
its starting free frames. Each batch contains eight forks, 32 worker
joins and 16 messages. The runs measure sustained correctness under load;
host activity varied and the totals are unsuitable for speed comparisons.

| Accelerator | Batches | Forks | Joins | Messages |
|---|---:|---:|---:|---:|
| KVM | 77,620 | 620,960 | 2,483,840 | 1,241,920 |
| TCG | 7,667 | 61,336 | 245,344 | 122,672 |
| Total | 85,287 | 682,296 | 2,729,184 | 1,364,592 |

#### Changes since s0z

- [DONE] The BSP can loan independent installed pipeline roots to free
  APs through typed mailboxes. Each eligible job gets a placement
  opportunity before expansion. Per-stage results are charged and settled
  in order after the last stage returns. Cancellation discards outstanding
  work before a redirection can publish it. Storage requests have distinct
  submitted and claimed states and run only on CPUs with deep stacks.
  See [job control](terminal_manual.md#background-jobs) and
  [session ownership](../DECISIONS.md#voryael-v071--pulsar-session-and-worker-ownership).
- [DONE] The new `budget` probe distinguishes the 4,096-call dispatch
  budget from time-based preemption. Native and compatibility scalar TID
  queries charge the same allowance as Rust syscalls. A single-threaded
  ELF stream transfer charges one continuous interval. All 16 XMM/YMM
  registers are checked across scalar calls, yield and migration.
- [DONE] Large stacks commit 16 private hot pages. Anonymous ELF memory
  and sparse private file holes use immutable zeroes. The new `temporary`
  probe covers 128 GiB sparse offsets, 128 MiB lazy and sparse mappings
  in 96 MiB guests, failed replacement with partial reservations, retry,
  permissions, working directories, descriptor ceilings and 512 atomic
  appends. Shared `/tmp` and `memfd` pages retain aliases across unlink
  and close. Wait matching uses shared word identity; cancellation follows
  the virtual address, including after requeue. `blocking` exercises signals,
  alternate stacks and non-PI owner death. See [ABI scope](../INTERFACES.md#elf-compatibility-and-posix-scope).
- [DONE] `w-swap`, `w-errors`, `w-io`, `w-mapped`, `w-network`, `w-limits`
  and corresponding `-t` runs cover 88 boots. The checks include 544
  restored pages with a 32,768-slot limit, fragmented reuse, failed
  eviction, mandatory page-in failure (518), interrupted paging and cold
  reclamation. Paging remains off by default. Capacity, grant, cancellation,
  TCP, DNS link reset and conditional writeback checks passed. The audit
  reran `e2fsck -fn` on 34 extracted, stopped filesystems.
- [DONE] `w-stream{,-t}` exercised 30 write, injected timeout and cold
  read boots. QEMU SQ/CQ traces recorded 280 ring wraps and 768 reordered
  completions. Eight commands used 20 DMA pages at 256 MiB. The constrained
  guests used two commands and eight pages. All 30 retired their grants;
  the ten final disks retained the full sentinel and the original file.
  `w-retire{,-t}` checked 36 controller stops and 36 recovery boots;
  uncertain resets retained only the affected requester's pages.
- [DONE] The independent `platform_audit.py` replay checked 24 topology,
  synthetic sensor and frequency boots, eight resets, twelve S5 transitions
  and four duplicate-FADT refusals. Ten suspend fault injections on KVM
  (Intel and AMD remapping) had ten successful cold recoveries. `session_audit.py`
  verified 22 keyboard and power wake cycles, two secondary-account denials,
  three lock tests and four pairs of rejected/admitted logins. Its checks
  cover PCAP gaps, 162 screens, device grants, heap and frame balances.
  The highest sampled host vCPU use during these S0 intervals was 0.454%.
  The separate one-vCPU TCG idle run measured 0.868% host busy and
  4.7806% guest non-HLT. Neither is an electrical measurement.
- [PARTIAL] The [installed layout process](visual-overhaul-progress.md#pulsar-kernel-media-checks)
  makes decisions in its own user address space. The broker still controls
  input, real window identities, drawing, grants and administrative commands.
  Independent global CPU scheduling beyond the supported execution groups,
  CPU hotplug, memory compaction, coherent persistent shared file paging,
  general POSIX process semantics and additional controller classes remain
  open. S0 preserves powered RAM. Firmware S3/S4 needs resume entry and
  controller support. [UNTESTED] Physical platforms, radio, remappers,
  thermal sensors, HWP, storage durability and power consumption.

#### Performance measurements on k3w

The original post-ext4 and `k3w` kernels ran seven alternating cold KVM
pairs per workload. `w-bench-audit.log` reconciles 522 files, 266 serials,
42 screenshots and 56 stopped profiles. Median guest TSC units at four
vCPUs on host CPUs 0, 2, 4 and 6:

| Workload | Post-ext4 | k3w |
|---|---:|---:|
| Bench boot through shell, seconds, 100 ms sampling | 2.323 | 2.023 |
| 8,192 scalar calls | 2,391,184 | 2,235,618 |
| 128 spawn/join pairs | 904,618 | 875,646 |
| Map, touch and retire 2,048 pages | 7,601,574 | 7,536,902 |
| 4,096 yields | 6,330,772 | 2,025,000 |
| 2,048 compatibility pipe exchanges | 3,759,980 | 2,833,284 |
| Parked peer wake / round trip | 2,678 / 5,367 | 2,390 / 4,794 |
| 1,024 messages, tick-derived lower bound | 36,438,016 | 15,400,960 |
| Timer edge median / p95 | 10,126 / 15,358 | 10,236 / 14,440 |
| 32 profile reads of 4 KiB | 6,197,502 | 6,697,496 |
| Eight profile writes of 4 KiB | 1,478,709,678 | 1,522,699,464 |

The isolated pair-of-calls probe found a smaller but repeatable version
query regression (395.93 → 398.34 TSC on the first CPU set; 566.83 →
578.45 on CPUs 12–15). Native and compatibility TID pairs improved
916.88 → 399.78 and 891.08 → 399.94 on the first set, and 2,532.37 →
569.93 and 2,551.75 → 589.57 on the second. `w-cost` and `w-cost-e`
retain the controls. Both fast and full calls count against the
dispatch allowance and per-CPU totals.

At four vCPUs the installed `put` median on ATA fell 86.210 → 76.875 ms
and on NVMe 49.400 → 43.221 ms. The transaction wrote 57,344 bytes
with five flushes in every case. The write operation counts fell from
112 to 10 on ATA and 14 to 10 on NVMe. These are separate controller
comparisons on different host CPU sets.

| 32-thread filter speedup vs. same-size post-ext4 guest | 1 | 2 | 4 | 8 | 16 | 32 vCPUs |
|---|---:|---:|---:|---:|---:|---:|
| Four host CPUs | 1.28× | 0.93× | 2.10× | 1.96× | 3.02× | 2.07× |
| Eight host CPUs | 0.98× | 1.66× | 2.07× | 2.42× | 2.94× | 2.99× |
| Eight host CPUs, simultaneous release | 0.96× | 1.73× | 2.58× | 6.22× | 5.88× | 5.63× |

Each row includes 84 boots and 2,688 oracle checks. Repeating one and
two vCPUs on CPUs 16–19 gave 1.00× and 1.64×. The smaller results
depend on placement. In the separate eight-pass test, four-vCPU elapsed
time fell 3.408 → 0.933 s and aggregate service grew 8.44%. At eight
vCPUs, elapsed time fell 3.490 → 0.481 s (7.25×), aggregate service
grew 3.80% and average occupancy reached 7.51 vCPUs. Idle host vCPU
busy time rose from 0.346% to 0.355% at eight. These counters cannot
establish energy savings. See `w-verified-work.log`.

The retained `k3w.tar` contains 703 source files and `k3w-changes.json`
records 304 changes against the 603-file post-ext4 snapshot. The
`k3w-evidence.sha256` manifest covers 9,188 files, 92 commands and
45 audit indexes. SHA-256:
`36cbd621cbfe08ecc336639ce7535b02d5d0a09a7cc5316753696b6eed84744a`.
`k3w-inputs.tar` preserves the check scripts and manifest inputs.
Canonical development ISO paths in this historical manifest were
checked before replacement. The hashes identify that build only.

### Previous checkpoint: s0z

[DONE] The `s0z` checkpoint connects the [linked-kernel tests](#linked-kernel-qualification)
to the [earlier images](filesystem-overhaul-progress.md#previous-images-s0z).
The largest measured gains were lower desktop heap use, less contention
on small SMP guests and concurrent computation within one process.
See the [CPU and IPC comparison](#paired-post-ext4-measurements),
[elapsed time and CPU use](#cpu-time-for-fixed-work),
[thread scaling](#same-process-scaling), [installed storage](#installed-storage)
and [desktop measurements](#installed-desktop-and-applications).

#### Comparison with the post-ext4 reference

The table summarizes paired QEMU/KVM medians at four vCPUs unless
otherwise indicated. Each measurement used seven cold boots per kernel.
The timing sections below identify the CPU placements, programs and
sample counts. The reference already used native ext4/JBD2.

| Workload | Reference → current | Interpretation |
|---|---:|---|
| [Benchmark boot to prompt](#paired-post-ext4-measurements) | 1.924 → 1.725 s | Includes QEMU startup and the benchmark. Disk-only OVMF startup is [controller-dependent](filesystem-overhaul-progress.md#disk-only-firmware-timings). |
| [32 threads, eight passes, eight vCPUs](#cpu-time-for-fixed-work) | 3.154 → 0.474 s elapsed | 6.65× speedup. Aggregate vCPU time rose 12.9%. No electrical power measurement. |
| [Installed desktop, 1024×768](#installed-desktop-and-applications) | 101.3 → 11.2 MB live heap | 89% less live heap. Committed capacity fell 91%. Other memory is accounted separately. |
| [Map, touch and retire 2,048 pages](#paired-post-ext4-measurements) | 6.075 → 5.652 million TSC units | First-touch results varied across trials. |
| [1,024 service messages](#paired-post-ext4-measurements) | 31.72 → 15.47 million TSC units | All seven pairs improved. |
| [2,048 compatibility pipe exchanges](#trap-accounting-cost) | 2.028 → 2.401 million TSC units | All seven pairs regressed. Two extra clock samples per full call are a likely contributor. |
| [Parked-peer round trip](#system-call-and-wakeup-controls) | 4,524 → 4,796 TSC units | Median increased, p95 fell. Follow-up results varied with CPU placement. |
| [Installed file replacement](#installed-storage) | ATA 86.8 → 78.9 ms; NVMe 42.9 → 42.4 ms | ATA backend writes fell from 112 to 14. Both controllers retained five flushes. |
| [Window resize](#installed-desktop-and-applications) | 16.4 → 17.2 ms | Slower in five boot pairs. The p95 increased from 27.8 to 33.7 ms. |

[PARTIAL] The BSP still coordinates address-space changes, resource
grants and placement. General scheduling of independent applications,
broader POSIX semantics and desktop privilege separation remain open.
The [implementation roadmap](../ROADMAP.md#pulsar-kernel) also identifies
limits on paging, controllers, hotplug and firmware support. The
[synchronization audit](#audit-against-the-post-ext4-reference) records
the assumptions behind the safety checks.

#### Implementation and remaining limits

| Area | Verified in this increment | Remaining work |
|---|---|---|
| Execution | [Per-CPU queues, preemption, migration and TLB invalidations](#linked-kernel-qualification). Native thread groups and the ELF compatibility runner can execute on multiple CPUs in one process. | [PARTIAL] The CPU mask covers 32 processors. The boot processor still joins participating CPUs for broker work. CPU hotplug and scheduling unrelated background jobs are open. |
| Process lifetime | [Private fork, explicit shared memory, IPC and accounting](#process-trees-and-grants). [Concurrent lifecycle stress](#repeated-process-families) checked teardown and reuse. | [PARTIAL] The native family calls apply to boot programs. Installed pipelines and Browser have separate grants. General POSIX process and job control are unavailable. |
| Memory and ext4 | [Guarded dynamic heap, sparse backing, COW, conditional file writeback, clean-cache eviction and authenticated paging](#execution-and-memory). Linux interchange and replay passed on copies. | [PARTIAL] File views are snapshots. Swap is opt-in for private anonymous pages. Crash residue, broader reclaim, compaction and other allocation failures still need work. |
| I/O and devices | [Completion tickets](#protection-and-devices), [interrupt-driven Ethernet](#ethernet-transfers), [requester isolation](#pci-inventory-and-dma-domains), checked ownership and retirement. | [PARTIAL] AP1 services deferred filesystem requests. Protocol work still uses the broker. Hotplug, DMA translation and recovery cover particular devices and topologies. |
| Security and desktop | Randomized loading, guarded stacks, W^X, SMEP/SMAP and restricted user copies. [Foreground presentation](visual-overhaul-progress.md#foreground-presentation) continues while the desktop services input. | [PARTIAL] Browser and installed programs have user address spaces. The compositor, window policy, panels, dock and administrative shell retain kernel privileges. |
| Power | [Topology checks, software S0, authenticated wake, reset and shutdown](#power-topology-and-failure-recovery). | [UNTESTED] Physical clocks, sensors, power consumption, storage durability, Wi-Fi and remappers. [TODO] Firmware S3/S4. |

The historical evidence index is `s0z-evidence.sha256` in `target/p071/k2/`.
It covers the source comparison, selected test inputs, manifests, raw
logs, screenshots, measurement data and both copies of the images.
Canonical development filenames have since changed. Only compare those
entries with the corresponding historical bytes. The list includes
failed attempts for diagnosis. A matching hash establishes that a file
has not changed since indexing; the test results are recorded below.
`s0z-changes.json` lists old and new hashes by path relative to the
603-file reference, including the distribution checksum file. There are
194 modified paths, 87 additions and no removals against this reference.
They include 153 kernel paths, 61 under `tools/`, 14 under `drivers/`
and nine under `filesystem/`. The branch also contains earlier, separate
ext4 migration changes. A comparison with Git HEAD includes that work.

### Audit against the post-ext4 reference

[DONE] `tests/s0x-scope.log` rehashed every file in `../advanced/before.tar`
against the 603-entry manifest (SHA-256
`fb43d3d4528e59c9a1597b4e23dfc2aef9fd63de1fb3e582449e0c845efd136f`).
`tests/s0x-scope.json` and `tests/s0z-scope.json` record per-file counts. In `kernel/src/**/*.rs`
the file count changed from 125 to 175. Whole-word `unsafe` matches
changed from 425 to 364, `static mut` from 42 to 23, `asm!` from 74
to 64 and explicit `lock`, `try_lock` and `with_irqs_masked` method
calls from 391 to 537 (535 before the last allocator change).
These are textual counts, including comments and
test configurations. The increases include more independent device and
registry locks. They do not measure contention or prove freedom from races.

[PARTIAL] The remaining four unsafe implementations cover the global
allocator, two allocator free-list owners and `SpinLock<T>: Sync` for
`T: Send`. Mutable static storage remains for entry tables, CPU state,
stacks, bootstrap page tables and the bootstrap arena. `native/window.rs`,
`limine.rs` and `smp.rs` have the highest `unsafe` counts. Review the
following invariants when changing those paths:

| Risk | Ownership rule and evidence | Remaining constraint |
|---|---|---|
| Concurrent access to a trap frame or stale mapping | Per-CPU entry state, exclusive context loans, joined CR3 transitions, per-sender ranges and target acknowledgements. `tlb`, `parallel`, `shared`, `revoke`, `roots`. | The broker must join before retiring a mapping or stack. |
| Interrupted owner waiting for itself | Pin before ticket acquisition, mask local IRQs for shared interrupt paths, leave completion handling to task context. See [lock order](../INTERFACES.md#lock-order-and-memory-ownership). | Ticket locks can spin behind a slow owner. No general priority inheritance or formal deadlock proof. |
| Stale descriptor, queued write or peer exit | Generational identities, retained mount leases, deferred owned copies, joined validation before delivery. `aio`, `blocking`, `edges`, `family`. | Control operations and a single deferred filesystem worker still limit parallelism. |
| DMA after reset or replacement | Validate identity and decoder, drain, invalidate before release; retain backing on uncertain stop. Independent translation-tree captures and forced decoder failures. | Quarantined allocations remain until restart. Only selected virtual platforms have been exercised. |
| Publication during memory pressure | Reserve metadata and owners before mutation. `kernel/tests/allocation.rs`, `forkoom`, `s0p` login tests and desktop mode refusal. | These checks cover named paths. Other allocations can still fail fatally. |

The [ELF compatibility inventory](../INTERFACES.md#elf-compatibility-and-posix-scope)
separates the POSIX subset from native family IPC, installed application
grants and Browser capabilities. The desktop compositor and administrative
console retain kernel privileges.

### Small-memory SMP verification

[BUG] `tests/s0x-parallel2/forkoom/32/serial` reached frame exhaustion
and reclamation at 96 MiB, then panicked at `smp.rs:445` in `join()`
before the user fixture ran. That boot had 15,751 buddy pages. The
300-tick deadline covers an individual join. Total elapsed time through
two rounds and the user fixture cannot establish which join expired.
`s0x-full` subsequently passed all 102 KVM cases. The two-guest experiment
below did not reproduce the panic. A seven-guest replay did.

[DONE] `paging/pool.rs` spreads CPU preferences over the populated prefix
of 32 banks. It tries other unlocked banks before waiting for a ticket.
The new host tests hold the preferred lock during a successful allocation
elsewhere, require low-address allocation to remain possible and check the
rotation of 32 slots over 17 populated banks. Existing tests cover reserve
races, DMA limits, reference accounting, remote frees and coalescence.

`tests/s0z-pressure-audit2.log` covers 56 KVM guests in seven alternating
pairs of runs. Each run launched two 32-vCPU guests on host CPUs 8–11,
first with each BSP on 8 and all 31 APs on 11, then with all vCPUs free
to use 8–11. QMP verified placement before boot. `bank_pressure.py` used
the relocated IDT and ELF symbols to sample bank tickets, PIT ticks and
lane counters at roughly 45 ms intervals. Both versions used the original
`forkoom` executable and command line. The updated kernel populated 17
or 18 banks. All guests completed 32,256 iterations, three remaps per AP,
32 failed forks, retry and exact frame recovery. The independent recheck
covered 187 files including the embedded binaries, serial and QMP data.

| Median of 14 observations per kernel | `s0x` → `s0z`, APs on 11 | `s0x` → `s0z`, shared 8–11 |
|---|---:|---:|
| Highest sampled outstanding tickets per bank | 15 → 0 | 16 → 0 |
| Seconds to observe all 32,256 iterations | 3.1385 → 0.2025 | 0.9705 → 0.1075 |
| Seconds to shell prompt | 4.034 → 1.169 | 1.884 → 1.024 |

Times start at the first QMP sampling interval after IDT initialization.
The maximum sampled backlog fell from 16 to 2 across both placements.
Shorter queues can escape sampling. Separately, `build/s0z/platform.log`
verified 1,024 jobs per AP lane with all APs on one host CPU and exact
recovery of 13,123 frames at 96 MiB and 1,547,677 at 6 GiB.

[DONE] `k3/z-audit-contended.log` checked 24 further frozen 96 MiB
guests. Four separate BSPs shared a single host CPU across their 124
APs. All passed, but the original allocator reached 15 outstanding
tickets and up to 169 observed PIT ticks after BSP completion with
APs still working. `k3/z-audit-split.log` checked 42 boots in groups of
seven, with QEMU main threads on CPU 10, BSPs on 11–17 and 217 APs
alternating between 18 and 19. The original `s0x` binary reproduced
the panic in 3/14 boots, all in round one, at the same build ID and
line. Each had all APs started, all 256 BSP operations complete and at
least one AP unfinished over sampled intervals of 297–300 ticks.
Bank zero had at least eight outstanding tickets in 62 of 63 samples
in **each** failed interval. Its serving counter advanced by
10,990–11,531, consistent with slow progress under contention. Sampling
does not capture the precise expiration instant or establish the host
placement of the first incident. Both `s0z` and `k3z` passed 14/14
under the same 300-tick limit, with at most one outstanding ticket
sampled. The replay returned failure to retain all three panics.
`z-split-join-verified.json` checks 311 files, including those failures.

[DONE] A separate two-vCPU `s0x-parallel/family/2` failure returned
status 12 at 50 parallel rounds with correct frame recovery. Replaying
the ISO at 1 GiB gave seven passes with host CPUs 8 and 10 and seven
failures with both threads on 8. `tools/test_parallel.py --pin-overlap`
uses paused QEMU startup to pin the two participating host threads,
retaining the handshake workload and tick limits. The normal family
matrix still uses 192 MiB. See `family_pinned.py` and `tests/s0x-peers`.

### Linked kernel qualification

[DONE] `build/s0z/native.bin` is 9,498,896 bytes, SHA-256
`c237ae5f153e8f6f83d9536180a090bc18747e68411858bec58220ba1c93b6ff`.
The locked build, workspace all-target check and three separate kernel
feature checks passed with warnings. `tests/s0z-count.log` recorded 250
passed, zero failed and one ignored; `s0z-fat.log` passed that integration
test separately. The direct PVH boot, native link, core host tests,
compatibility, platform, IOMMU, crash and hardware gates passed.
`build/s0z/platform.log` recorded nine distinct kernel addresses and
nine distinct direct-map addresses across nine BIOS and UEFI boots.
The same tests covered the power button, S5 and PIC/IOAPIC operation.
`tests/s0z-recheck-build.log` repeats the locked checks offline with the
same totals. `tests/s0z-release-id.log` verifies the version, codename,
kernel lockfile entry, distribution names and documentation.

`tests/s0z-full-audit.log` verifies **204 runs** of 17 probes at
1/2/4/8/16/32 vCPUs on both accelerators. It covers `s0z-kvm2` and
three TCG groups: `s0z-tcg2` (1/4/16), `s0z-tcg-middle` (2/8) and
`s0z-tcg-wide` (32). All six KVM process weight tests split 180
epochs 60/120. TCG recorded 61/119 at 16 and 60/120 elsewhere.
The 426-file manifest `tests/s0z-full-verified.json` includes all 68
test ISOs. Each probe used identical configuration, program and kernel
bytes across groups. The separate TLB workload recorded 83,328
acknowledgements in total, including 31,744 on each 32-vCPU run. All
180 user-program runs recovered their initial free frame counts. Every
heap test reported 96 huge leaves. The 20 multicore overlap tests
recorded distinct host CPUs for the two peers. The one-CPU controls
serialized those same handshakes.

The earlier `tests/s0z-mataudit2.log` verified 319 distinct files,
including the initial 153 runs and the following additional tests.
`s0z-security` covered 14 boots including six layouts, protection faults,
entropy variants and a paired launch. `s0z-deadline` reached the last
broker call and timed out with status 512. `s0z-soak` completed one
million rounds, 3,000,003 remote loans, 417,989 direct handoffs and exact
frame recovery. Initial `s0z-kvm`, `s0z-tcg`, `s0z-pressure` and
`s0z-extras` commands preceded the link and did not launch guests.

`s0z-io` and `s0z-mapped` verified ATA and NVMe write/read and mapped
views. `s0z-swap` and `s0z-swap-err` exercised paging, exhaustion,
interruption, failed writeback, status 518 on mandatory read failure and
cold recovery. `s0z-live-support` tested USB remount, ambiguous and
protected media, replacements and unchanged local disks. `s0z-apps`
passed private-root application signing, CPL3 programs, scripts, streams,
document isolation, budgets and reboot. `s0z-update2` used a separate
private signing root for HTTPS interruption, offline staging, Settings
approval, replay refusal, key rotation, interrupted package writes,
failed boot and rollback. Neither private root is a distribution key.
The first update run timed out awaiting a login prompt. The second
passed with six recorded boots on host CPUs 16–17.

`tests/s0z-userland.log` records a successful release application build.
The first `test_build.sh` run fell back to the host after a compiler
failure. `s0z-test-build2` passed both the workspace and bare-metal
build with one Cargo job and the cached sysroot. The [source and
interoperability checks](filesystem-overhaul-progress.md#source-and-interoperability-checks)
cover all four kernel features separately from the extracted source tree.
The [Installer and recovery checks](filesystem-overhaul-progress.md#installer-and-recovery-checks)
identify the seven fresh installations and the two interruption runs.

`tests/s0z-network.log` verified Browser failover from VirtIO-Net to
E1000e and back after DHCP, absence of pre-login traffic, secondary
account restrictions, DNS recovery and hotplug under both accounts.
`tests/s0z-check-ui.log` rechecked six S0 cycles with keyboard and power
button wake, 12 DMA snapshots, silent packet intervals, frame and heap
recovery and refusal for the secondary account. The Intel KVM and AMD
TCG remappers retained only 11 xHCI pages during S0 and no grants after
shutdown. Installed owner tests used an NVMe snapshot under KVM.
The two lock cases covered xHCI on KVM and UHCI on TCG. Four controller
and accelerator combinations each refused hashing twice at 157 MiB and
admitted login at 159 MiB. These values depend on layout and device
configuration. See the [rendered results](visual-overhaul-progress.md#pulsar-kernel-media-checks).

#### Power, topology and failure recovery

[DONE] `verify_platform_final.py` compared the kernel embedded in each
test ISO with the extracted Live kernel. The four `tests/s0z-platform-*-verified.json`
manifests cover the following QEMU checks:

- `firmware`: 24 boots and 14 screenshots. Both accelerators ran six
  sensor cases. Only the timeout case wrote to the emulated EC ports:
  command `0x80` and offset `0x32`, once each. The kernel disabled further
  commands on that boot. The other cases included absent permission,
  conflicting tables, a busy port, duplicate definitions and truncated
  AML. Values labelled `firmware` came from the injected SSDT. The
  separate SMBIOS inventory reported zero batteries on these guests.
- The same manifest covers six CPU-frequency tests. All 11 deliberate
  invalid MSR reads faulted and recovered under KVM. TCG returned without
  faulting. The policy stayed with firmware. Four multi-CPU guests also
  compared TSC rates to a userspace probe. The six topology cases checked
  guest masks and placements, using QMP for hardware relationships where
  topology was exposed. The eight-vCPU extended AMD profile used KVM and
  selected leaf `0x8000001e`. QEMU warned about `cmp-legacy` and vPMU.
- `power`: 16 PC and Q35 cases across KVM and TCG. Eight restarts
  reached a second shell (i8042 on PC and CF9 on Q35). The traces
  confirmed 12 S5 transitions including four malformed-AML cases that
  used the qualified virtual chipset fallback. Four duplicate FADTs left
  the VM powered on without PM1 writes. See `tests/s0z-platform-power-confirm.log`.
- `devices`: 20 boots, 50 snapshots of DMA mappings, 14 screenshots and
  956 distinct files. `s0z-faults-ki` (Intel VT-d, KVM) and `s0z-faults-ta`
  (AMD-Vi, TCG) exercised failed filesystem sync, uncertain network,
  touch and GPU stops and replacement during sleep. Sync failure left
  the original mappings in place. At first shutdown only the uncertain
  requester retained backing: 130, 2 or 1,203 pages respectively.
  The replacement case retained eight NVMe pages during sleep. Peer
  traffic and cold recovery succeeded in all ten cases, with no grants
  left at the recovery shutdown.
- `profiles`: `tests/s0z-platform-disk-check2.log` verifies the stopped
  images after recovery. The initial checker passed a whole developer
  disk to `e2fsck`, which reported bad magic at that offset. The corrected
  check validated the marker, capacity, CRC and UUID and extracted the
  16 MiB ext4 volume at sector 4,096 into a temporary file. `e2fsck -fn`
  passed ten times. `debugfs` found `/profile/suspended` containing
  `original`, mode 0600, UID and GID 1000. All disk hashes were unchanged.

[UNTESTED] Live EC sensor data, hardware frequency control, power draw
and firmware S3/S4. The tests used emulated devices and private images.

#### Repeated process families

[DONE] A separate 192 MiB test repeated the same lifecycle for at least
4,500 PIT ticks per guest, within the original 9,000-tick program deadline.
One parent forks eight children. Each creates four writers, for 41 live
threads across nine processes at the barrier. A ninth fork must fail
with `-11`. The 32 writers check TLS and TID, wait on a shared page,
update 16 inherited private pages per child and change affinity. They
verify data on the destination CPU. Each child joins in reverse order,
checks stale TIDs, switches to read-only protection, checks all values,
restores write access and discards the pages. A request and reply with
the parent precede exit. The parent checks its original bytes, reaps
all children and rejects stale PIDs before starting the next batch.

| Completed batches | 1 CPU | 2 CPUs | 4 CPUs | 8 CPUs | 16 CPUs | 32 CPUs |
|---|---:|---:|---:|---:|---:|---:|
| KVM | 24,308 | 16,236 | 15,380 | 16,011 | 9,103 | 8,253 |
| TCG | 1,399 | 2,076 | 1,707 | 2,002 | 1,918 | 1,184 |

`tests/s0z-family-confirm.log` covers 99,577 complete batches, 796,616
successful forks, 3,186,464 worker joins and 1,593,232 messages. Each
guest reached the graphical shell and recovered its initial free frame
count. All multicore guests recorded rounds dispatching distinct
processes on different CPUs. The four test groups used host CPU sets
0–3, 4–11, 12–19 and 0–3, with oversubscription and concurrent host
workloads. Each accelerator and CPU count has a single observation in
this table. These are stability checks. The short, frequently blocked
operations scale differently from the [compute test](#same-process-scaling).

`verify_family_load.py` rebuilt `tools/fixtures/family_load.c` and
compared the executable byte for byte with the module on each test ISO
(SHA-256 `90ea0a92d24b6626b6fb2505322fcdfdd478649b1cbbc10e08de3c14106a0766`).
It also checked the actual Live kernel, QMP identities, cumulative
return values, PID sequences, progress intervals and serial hashes.
`tests/s0z-families-verified.json` indexes the 32 inputs and records.
`tools/test_family_load.py` accepted all 12 transcripts and rejected
84 copies with altered results. See the [reproduction instructions](wiki/Development-Guide.md#verification-baseline).

The new test driver was also run directly. `tests/s0z-family-pin`
pinned 1, 2, 4 and 8 KVM vCPUs individually from host CPU 12 upwards,
completing 19,774 / 14,105 / 16,160 / 13,699 batches. A separate four-CPU
TCG run completed 2,667. `tests/s0z-family-driver-confirm.log` and the
18-file `tests/s0z-family-driver-verified.json` verify both boot modules,
the CPU assignments, outputs and exact frame recovery. The initial and
reformatted C fixtures produced the same ELF. Together the 17 guests
completed **165,982 batches, 1,327,856 forks, 5,311,424 worker joins and
2,655,712 messages**. The aggregate counts include repeat configurations.

### Execution and memory

- [DONE] `tests/cq-concurrency/` passed eleven probes on 1, 2, 4, 8, 16
  and 32 KVM vCPUs. `tests/cq2-tcg/` passed the same workloads on 1, 4
  and 16 TCG vCPUs with the subsequent AP wake accounting change.
  The fixtures check simultaneous shared-root handshakes, 80 waiters,
  10,000 spawn/join cycles, interrupted joins, peer exit, permission
  revocation, discard, 40 compatibility clones, 80 pipes, masked waits,
  signal nesting, cancellation, stale buffers and the free-frame counts.
  The matched reference serializes the handshake even with multiple CPUs.
- [DONE] Physical frames use 32 buddy banks. Large virtual heap allocations
  prefer 2 MiB leaves. `tests/heap2-stress/` and `tests/heap2-emulation/`
  exercised 192 MiB, 96 large leaves, cross-CPU frees, rollback and frame
  recovery. `tests/heap2-vga/` saw 11,011,647 live / 14,979,072 committed
  bytes at 1024×768 and 101,214,892 / 105,074,688 at 3840×2160. Rejecting
  4K left the existing 1280×800 desktop intact at 96 and 128 MiB.
- [DONE] `build/sparse1/native.bin` (SHA-256
  `ebc189f02c4cd6da3040d02e8da2ec298cb7f11b0a02cc3bc109eb5a58ffb32e`)
  passed `tests/sparse1-ram/` at all six KVM counts and `tests/sparse1-tcg/`
  at 1/4/16. In a 96 MiB VM, 2,046 isolated writes across a 128 MiB
  reservation acquired exactly 2,046 pages. Densifying 256 runs, dropping
  their interiors and copying across page boundaries kept both surviving
  pages in each run intact. The host split test checks reuse of alternating
  pages, a retained reference and final buddy coalescence.
- [DONE] `tests/map1-{ram,ram-tcg,disk,disk-tcg}/` verified profile
  snapshots, page-level COW, zero padding, conflicting edits, denied
  writes and content after a cold boot. `build/cache1/` passed native
  link, kernel tests, compatibility ELF, DMA, core and hardware gates.
  `tests/cache1-ram/` covered 1/2/4/8/16/32 KVM CPUs and `tests/cache1-tcg/`
  covered 1/4/16 TCG CPUs, including busy-mount exclusion, clean eviction
  and root reread. The host journal test races fills against reclamation
  and checks that pinned replay bytes survive.
- [DONE] `build/swap1/native.bin` (SHA-256
  `6cf663de6016d5f1521499d64db2c5eab5d351383aaf8cec517d1e3b47a084ce`)
  passed PVH, native, unit, compatibility, platform, DMA, core and hardware
  gates. `tests/swap1-{kvm,tcg}/` verified opt-in encrypted ext4 paging on
  NVMe and ATA. A 96 MiB VM evicted and restored 128 pages automatically.
  The normal fixture wrote 67 and restored 35 pages; discard, replacement,
  unmap and exit disposed of the rest. The RAM, missing-entropy and
  default-policy controls refused paging. After interrupted execution the
  new process left the old encrypted file byte-identical.
- [DONE] `tests/swap3-{kvm,tcg}/` added asynchronous swapped-buffer reads,
  writes and protection checks. `tests/hid1-swap/` and `tests/hid1-swaptcg/`
  passed eleven cases each. Under automatic pressure a 17-slot store filled
  exactly, explicit eviction returned `-28`, and further demand terminated
  that process with 517. `tests/hid1-swaperr{,tcg}/` throttled reads or
  writes on a disposable NVMe image after 128 committed pages. The write
  failure retained all 65,536 bytes of the resident run. A failed broker
  copy preserved the old slot; mandatory page-in returned 518. Both paths
  restored the frame count and cold-booted with the abandoned ciphertext
  unchanged. See `tools/test_kernel_swap.py --errors`.
- [PARTIAL] Swap covers private native anonymous pages on persistent
  installed or developer volumes. Stored ciphertext from an interrupted
  session can require offline removal. The pressure test uses an emulated
  developer volume. It does not qualify physical storage or hibernation.
- [PARTIAL] CPU masks still span 32 logical processors. Placement uses
  CPUID topology and hints. Native and compatibility processes use scoped
  CPU loans with a joined broker. Independent foreground jobs still depend
  on the desktop launcher. Full system-wide process scheduling, VM pressure
  management and long-duration qualification remain in progress.

### Process trees and grants

- [DONE] `build/grants1/native.bin` (SHA-256
  `0ebd2ed4af817b3f431edc2cde5ebb02a288922660af137932a55de4ee466b34`)
  passed native linking, kernel tests, compatibility ELF, platform, DMA,
  core and hardware gates. `tests/grants1-kvm/` contains all 17 probes
  on 1/2/4/8/16/32 vCPUs. `tests/grants1-tcg/` covers 1/4/16. All 153
  serial hashes matched their evidence files. KVM warns at 32 vCPUs on
  this 20-logical-CPU host; these are correctness runs.
- [DONE] The family fixture forked 44 children with a peak of 41 registered
  processes. It checked independent COW, explicit inherited segments,
  peer communication, waiting, termination and privilege boundaries. The
  separate process-weight test saw 60/120 PIT epochs at all six KVM counts,
  60/120 or 61/119 under TCG. The concurrent handshake requires separate
  CPUs and has an explicit serialized one-CPU control.
- [DONE] The initial supervisor directory filled at 512 simultaneous
  processes (`tests/tables1-control/`). Sparse table pairs, counted frames
  and growable directories now allow `roots` to reach 521 live processes,
  retire the second directory and refill it. All 532 forks succeeded in
  192 MiB. On four KVM CPUs it recovered all 40,865 initially free frames.
  At 96 MiB `forkoom` forced 32 partial allocation failures before a
  successful retry. The tests retain the parent's bytes and admission
  quota. This does not establish that every configured quota fits in RAM.
- [DONE] The 18 storage library tests included file identity through 132
  intervening creations, replacement and remount. In `aio` and `mapped`,
  detached mount leases, a paging handle and a stale document all failed
  against a new RAM mount. The fixtures also checked conflicting edits,
  directory replacement and a permission change. `tests/grants1-disk/`
  and `tests/grants1-map/` verified cold NVMe/ATA readback by independently
  extracting the resulting ext4 files.
- [DONE] `build/grants1-installed/system.bin` (SHA-256
  `861d53737465be04c7376f635396d7fa055d42fb906125fc9f6c8cb30d30a96a`,
  22,611,200 bytes) retained the first 102,760,448 bytes of the NVMe
  snapshot when staged. `tests/grants1-fg{1,4}/` recorded 13 prompts,
  compositor progress during a busy loop, cancellation in about 151 ms
  including host key injection, nested Terminal input, lock and rejection
  of an alternate login. Seven fewer committed heap pages balanced seven
  additional free frames after lock. The user had no surviving processes.
  `tests/grants1-browser/` captured a request interruption on VirtIO-Net,
  successful rendering over E1000E, then return to VirtIO-Net after DHCP.
  `tests/grants1-eth/` and `tests/grants1-peer/` checked route changes and
  bidirectional ICMP over isolated Ethernet.
- [PARTIAL] The native boot family, Browser, paired services, compatibility
  runner and installed launcher have different capability sets. The
  installed launcher runs one interactive job with its pipeline and nested
  Terminal child. Desktop composition and grant checking remain privileged.

### Protection and devices

- [DONE] `build/reloc/` qualified a relocatable Limine kernel. `build/aslr/`
  verified eight distinct runtime kernel and direct-map bases across eight
  BIOS/UEFI boots. `tests/cq-security/` covers six application layouts,
  RELRO, NX, guards, four CPU entropy combinations and paired-service isolation.
  `build/guard/` checks live TSS and page tables, including the direct
  aliases. An installed ASLR snapshot ran 47 launches at 1 and 4 CPUs.
- [DONE] `tests/cq2-disk/` and `tests/cq2-disk-tcg/` wrote and reopened
  disposable ATA and NVMe profiles. Independent ext4 extraction confirmed
  all 16,384 expected bytes. NVMe forwarded 24/25 AP wakeups during the
  asynchronous writes, zero during synchronous cold reads. `tests/cq-net2/`
  saw 10 VirtIO-Net MSI-X and 11 E1000E MSI interrupts, `tests/cq-nettcg2/`
  saw 8 and 12; both polling configurations recorded zero interrupts.
- [DONE] `build/amd1/native.bin` (SHA-256
  `af99db55c1e607b8ceb4c518ee7a01fff533975ff58f3b737902b71e08033110`)
  passed the link, unit, DMA, core and hardware gates. In `tests/amd1-extra/`
  and `tests/intel1-extra/` QMP walked the live translation trees and
  checked disjoint requester grants and table ownership. After 13 keyboard
  detachments each engine had three domains, 143 mapped pages and 78
  revoked pages. VT-d FSTS was zero; AMD-Vi reported status `0x18`, zero
  events and 177 completed invalidations, crossing the ring boundary.
  Both declined an extra bridge, acquired DHCP with `ACCESS_PLATFORM`
  and stopped bus mastering on a VirtIO NIC without it.
- [DONE] `build/hid1/native.bin` (SHA-256
  `351c3f63d7e0361c55b5af5845bce597831e38f69add2b60ad494c21be987ac4`)
  passed PVH, native, unit, compatibility, platform, DMA, core and hardware
  gates. With one outstanding xHCI input transfer `tests/hid-control/`
  lost characters during delayed USB reads. With disjoint receive buffers
  `tests/hid1-input{,k}/` passed 364 key edges and 385 reports each,
  wrapping the ring, detaching the keyboard and taking PS/2 input. TCG
  and KVM saw 100 and 97 xHCI sleeps; both counted 36 armed IRQs.
  `tests/hid1-iommu/` repeated the extended Intel and AMD checks above.
- [PARTIAL] Only the qualified Q35 topology is supported. Interrupt
  remapping, PCIe bridges, aliases and firmware-owned units are excluded.
  The storage worker is AP1; single-CPU systems service submissions
  synchronously. Network protocol work still runs in the broker.

### Ethernet transfers

- [DONE] `tests/s0z-long` repeated the long test with the Live kernel
  on private test ESPs. Under KVM with one guest CPU and 2,048 MiB, both
  VirtIO-Net MSI-X and E1000E MSI returned every datagram in 256 batches
  of eight. Each echoed 128 MiB of TCP data in each direction, with zero
  reported TX drops. `s0z-long-audit.log` independently checked the
  embedded kernels, test disk and serial hashes, packet counts and TCP
  digest. Throughput was 115.654 and 113.035 MiB/s per direction, with
  8,943 and 8,590 network interrupts respectively. These are individual
  QEMU NAT loopback observations. The diagnostic listeners require an
  explicit `net-echo` test boot.
- [DONE] `build/net1/native.bin` (SHA-256
  `88df7325077684d5a073dab9d223643d16e0a7300fcf781cc87c394e1e34d8dd`)
  passed PVH, native link and unit tests. The original compatibility
  fixture checked for remote exit immediately after a local yield. It
  failed with status 8. `tests/net1-signal/` passed 12 KVM and 12 TCG
  boots with the corrected clear-TID/futex handshake and full frame
  recovery. The separate `net1-compat`, `net1-platform`, `net1-core`,
  `net1-hardware` and extended `net1-iommu` tests passed on this binary.
- [DONE] `tests/base-flow2/` and `tests/grants1-flow2/` each received only
  72/192 datagrams per adapter. The diagnostic socket held three full
  datagrams. `net1` uses 16-entry queues, drains bounded bursts and batches
  notifications. `tests/net1-flow/` and `tests/net1-flowtcg/` received all
  192 on all four adapters, with zero TX drops and identical 8 MiB TCP
  echoes (SHA-256 `d553a4103d10815045fd1c4dc5347c9ebfe997d63c154f1cb935bea9895cd789`).
  Each measurement below is one QEMU NAT loopback transfer, in MiB/s per
  direction. KVM NIC interrupt counts come from `devices`.

| Adapter | Baseline KVM | `net1` KVM | `net1` IRQs | `net1` RX/TX notifications |
|---|---:|---:|---:|---:|
| VirtIO-Net MSI-X | 1.525 | 58.286 | 598 | 562/558 |
| E1000E MSI | 1.521 | 55.648 | 671 | 560/557 |
| E1000 polling | ~1.52 | 1.526 | 0 | 556/555 |
| VirtIO-Net polling | ~1.52 | 1.525 | 0 | 557/555 |

- [DONE] `tests/net1-long/` waited five serial heartbeat markers with
  Terminal closed, then measured 0.02 host vCPU-seconds over two idle
  seconds for each interrupt-driven configuration. Both returned 2,048
  of 2,048 UDP datagrams, then 128 MiB of verified TCP data each way
  at 59.937 and 59.136 MiB/s respectively. `tests/net1-steady-tcg/`
  measured 11.339, 13.669, 1.525 and 1.524 MiB/s in the table order
  on 8 MiB transfers. Each idle sample was 0.02 vCPU-seconds. Earlier
  idle samples included initial rendering. CPU time does not measure watts.
- [DONE] `build/net1-installed/system.bin` (22,612,352 bytes, SHA-256
  `b27c7aa1fc3be362f17f16e40491e0a53a1e4ba73f7f87cca454de019238915a`)
  passed KVM and TCG `tests/net1-{browser,policy}{,tcg}/` with two NAT
  captures, interrupted HTTP, recovered rendering, login-gated traffic,
  no diagnostic listener, policy refusal, DNS interruption and renewal.
  `net1-peer` and `net1-eth` covered isolated ICMP, invalid routes and
  failover in TCG. The separate `net1-tls{,tcg}` QA boots passed the
  positive and three negative certificate cases on both MSI-capable NICs.

### Short CPU handoffs and sustained allocation

- [DONE] `build/copy1/native.bin` (SHA-256
  `0642364f1211a93536f2b265ab2462a3a95122334a9f1462844ee7799dace22b`)
  passed link, unit, ELF and core gates. `tests/copy1-io/` also checked a
  pipe wrapping at byte 4092 with an inaccessible second page. Invalid
  writes queued nothing and invalid reads changed neither the destination
  nor the queued bytes. The fast copy path requires a present nonzero
  user leaf and hardware write permission for destinations. Larger,
  lazy, COW and swapped buffers retain the full preparation path.
- [DONE] `build/burst1/native.bin` (SHA-256
  `d0c1afcb7cebbda101d445a720d6afd414ecae1d47889ac9e4e9bb799e70fe36`)
  passed PVH/VGA, native link, host tests, ELF, platform, DMA, core and
  hardware gates. The extended `xstate` case preserves user AC and DF
  through scalar and brokered calls and timer delivery, along with the
  existing FS, SSE/AVX, migration, remote fault and AP timer checks.
- [DONE] `probes/burst1-service/` alternated `copy1` and `burst1` on host
  CPUs 12–19 for five KVM cold boots of each. The two services exchanged
  1,024 numbered messages. Median elapsed guest TSC units (rounded down
  to 65,536) were 9,699,328 → 9,699,328 at one CPU, 31,850,496 → 16,056,320
  at two, 40,370,176 → 20,185,088 at four and 58,916,864 → 30,408,704 at
  eight. This comparison isolates changes to AP dispatch. The original
  post-ext4 reference is a separate kernel.
- [DONE] `build/burst2/native.bin` (SHA-256
  `910a75d577b39d2e5b73910181ff501477e4777e7dc4308c02a70a76de734110`)
  passed native, unit, ELF and core gates. `tests/burst2-{soak,rest}/`
  passed all 17 regular probes and 4,096 allocation rounds at 1, 2, 4,
  8, 16 and 32 KVM vCPUs. `tests/burst2-io-tcg/` covered eight probes
  including 256 allocation rounds at 1, 4 and 16 TCG vCPUs. All nine
  process-weight checks reported 60/120 epochs. Both accelerators passed
  the separate layout, protection, isolation and normal paging suites.
- [DONE] `tests/burst2-million/` exercised one million rounds at four
  KVM CPUs, with rotating ownership, page-stride and tail checks, small
  and large allocations, batch reclamation every 16 rounds and a halt
  every 128 rounds. The run joined 3,000,003 remote loans, 100,186 without
  a wake IPI, and returned exactly to 253,650 free frames, 179,759 live
  bytes, 4,194,304 committed bytes and zero large heap leaves. All 133
  serial SHA-256 values across these four test directories matched.
  Repeat with `tools/test_parallel.py KERNEL WORK --cpus 4 --probes soak
  --soak-rounds 1000000`. This is a bounded stress test; continuous
  desktop use and physical power consumption remain separate checks.

### Descriptor limits and readiness

- [DONE] `build/limits2/native.bin` (SHA-256
  `fdcc0f82fbed8218186ce2e333734833c3e2420330435b9c3e18b241ffc2f772`)
  passed native link, host, ELF, platform, IOMMU,
  core and hardware gates. The resolver test cycled 128 application
  queries plus both reserved clients through 64 resets, including stale
  cancellation and sequence exhaustion. `tests/limits2-threads/` passed
  eight probes on 1, 4 and 16 KVM CPUs.
- [DONE] `tools/test_kernel_io.py --limits` exercised denied grants,
  descriptor growth, lowest-slot reuse, exhaustion, mapping and completion
  at high descriptor numbers. The call 130 probes include cross-page output,
  expired deadlines, interruption, replacing a destination page, closing
  and reopening the watched descriptor, changing interests from a peer,
  FIN and EOF. `tests/limits2-count{,tcg}/` passed ten cases each at 192 MiB.
  `tests/limits2-drain{,tcg}/` passed twelve cases each, with TCP and reset
  tests at 96 MiB. Four DHCP restarts kept a stale ticket until after its
  resolver slot was reused. One TCP slot delivered 64 complete requests
  through graceful close. All cases recovered the starting frame count.
  The separate maxima were 256 profile files, 128 DNS queries and 256
  simultaneous TCP connections. These tests run a granted boot program.
- [DONE] `tests/limits2-net{,tcg}/` covered denied grants, two IRQ and
  two polling adapters; `tests/limits2-{io,mapping}/` checked NVMe and ATA
  content independently after a cold read. `tests/limits2-tls{,tcg}/`
  verified local Browser content and three certificate errors per NIC.
  Installed kernel `build/limits2-installed/system.bin` is 22,624,432
  bytes, SHA-256 `d3aa91966fd2733e384f48b9b7bd2a50c85676d1c5d86cc8d1d86fe585f924bc`.
  Only the ESP changed on the two enrolled QA copies. Browser failover
  and login policy passed on both accelerators, including fresh DHCP/DNS.
  `tests/limits2-fg{1,4}/` passed cancellation, nested input, compositor
  progress and session lock on NVMe. `tests/limits2-apps/` passed the
  disk-only application, document, runtime, package and reboot checks.
- [DONE] `build/limits3/native.bin` (SHA-256
  `195bd2ed5e12bd0fedf28a8223f83667b1e40984dbfdac1f5824711a88c6c589`)
  passed PVH, native, unit, compatibility, platform, DMA, core and hardware
  gates. Reserve driver storage and socket infrastructure before probing.
  Default socket metadata on diagnostic boots fell from 253,920 to 8,160
  bytes per NIC. Installed defaults still reserve 520 application streams.
  `tests/limits3-hashes.log` verified 34 capacity and completion cases on
  KVM and TCG. NVMe/ATA cold checks, Browser failover and policy tests
  passed. See the [foreground presentation record](visual-overhaul-progress.md#foreground-presentation)
  for the delayed Terminal frame in `limits3-apps` and follow-up checks.

### PCI inventory and DMA domains

- [DONE] `tests/s0z-pci-{k,t}` repeated inventory and translation on
  KVM and TCG. The rescan preserved all 66 records and 578 MMIO pages.
  At 96 MiB each Q35 test had 18 requester domains with 130 data pages
  each and 85 translation table frames in total, excluding the controller
  structures. At 42 MiB the two KVM tests admitted 13 adapters on Intel
  and 10 on AMD. Both reached the recovery console and passed two
  retries, replacement, failed restart and recovery. The sum of free
  frames, committed heap pages, domain tables and data grants stayed
  constant through seven snapshots per remapper. `s0z-pci-audit2.log`
  covers 1,179 files, including the saved tables. The first audit assumed
  the inventory-only case printed `kstats`. That case checks repeated
  `devices` output and a gateway reply; the domain tests also check stalls.
- [DONE] `tests/pci-control` reproduced eight registered NICs and 64 driver
  records. `build/pci1/native.bin` (SHA-256
  `91e0482406ffe4f6ba8ca8d509d120a7044277b0e7d5c5cf63933338aaa21740`)
  passed native, unit, compatibility, platform, DMA, core and hardware gates.
  The new sorted inventory caches discovery during startup. Configuration
  identity is rechecked before a callback. A failed reservation switches
  enumeration to live scans. `pci` and IOMMU coverage always scan live.
- [DONE] `tools/test_pci.py` compared QMP BARs with the actual slot 508
  page tables. `tests/pci2-racks{,tcg}` saw 66 unique recognized functions,
  18 leases and 578 uncached NX pages in two leaf tables, including all
  576 Ethernet pages. A rescan preserved the mappings and start counts.
  Adapter 17 reached its own private gateway. Claims reserve whole decoders.
  The permanent MMIO window has a 1 GiB virtual limit.
- [DONE] `tests/pci1-intel` stopped at 15 domains despite CAP.ND=6.
  `build/pci2/native.bin` (SHA-256
  `93edeb067adffce6f61a1dc43773d67f48029e8defdd7ac8824b9f79c398654d`)
  uses hardware-sized IDs and requester-owned tables. In 96 MiB,
  `tests/pci2-{intel,amd}{,tcg}` each admitted 18 E1000E functions with
  256 TCP and 128 DNS slots per NIC. QMP verified 2,340 disjoint granted
  pages. Each kernel reported 85 per-domain table frames, VT-d reported
  FSTS zero and AMD-Vi reported zero events. `tests/pci2-hashes.log`
  verified the six kernel, media and serial hash sets.
- [PARTIAL] The qualified remappers still require a covered virtual Q35
  root bus. A PCI rescan alone cannot reassign live decoders. No physical
  adapter, firmware-owned remapper or secondary bus was qualified.

### Device ownership and memory pressure

- [DONE] `tests/restart4-{intel,amd,itcg,atcg}-restart` checked 13
  Ethernet transitions per run, nine DHCP leases and 784 revoked DMA
  pages. Administrative shutdown drains the endpoint and frees its queues.
  The interface index, address policy and socket handles survive restart.
  A failed reset keeps the buffers and blocks reuse. At 42 MiB an earlier
  18-NIC test panicked during allocation. The driver now leaves 512 frames
  for system progress, and `net rescan` can retry safely stopped adapters.
  Low-memory compositor startup can fall back to the framebuffer console.
- [DONE] `tests/hp2-{pc,uefi,tcg,etcg}` exercised i440FX hotplug on the
  emulated root bus. Each run checked 13 states and 11 leases including
  MAC and model mismatch, BAR collision, administratively disabled NICs,
  quarantine and traffic on the surviving interface. `sensor1d-owner`
  and `sensor1d-ownertcg` exercised owner authorization. Q35 root-bus
  insertion is unsupported. New decoder claims must exclude firmware RAM.
- [DONE] `lease1` passed the link and integration gates, 72 concurrency
  runs and 12 capacity scenarios. Mount owners, completion states,
  immutable profile paths, shared mappings, foreground pipe ends and
  wireless controller references use fallible shared allocation.
  The registry lock is released before failed admission finishes a mount.
- [DONE] `build/s0n` and `tests/s0n-routes-{k,t}` exercised 26 disk
  selections against four disposable writable ext4 fixtures per case.
  Each valid selection changed only its target. Rejections preserved all
  four images. QMP also checked the ICH9 AHCI ports. ATA validates its
  primary-channel owner and capacity before I/O. There is no late ATA
  channel reset or diagnostic sector dump.
- [DONE] `tests/s0o-ret{ik,it,ak,at}` checked 36 shutdown, restart and
  failed-decoder cases under Q35 Intel VT-d and AMD-Vi. Before QEMU reset,
  the tests read command words and walked the DMA trees. Normal retirement
  revokes grants. A failed controller fence retains its pages: NVMe 8,
  AHCI 2, xHCI 11, E1000E 130, GPU 1,203 or touch 2 on these fixtures.
  The tests also check failed writes, suspend refusal and cold recovery.

### Firmware, scheduling and power

- [DONE] `tableguard1` covered eight BIOS/UEFI configurations. Firmware
  reads are restricted to validated handoff regions. `aml1` exercised
  eight power-button shutdowns and `aml2-parse` interpreted six captured
  PC/Q35 DSDTs. SSDT loading is transactional. The namespace supports
  bounded pure evaluation and `_S5_`. General AML control flow and
  arbitrary firmware I/O remain unsupported.
- [PARTIAL] `sensor1-kvm` and `sensor1-tcg` used generated ACPI tables
  and captured EC port accesses. The fixtures reported 25% discharging
  (mWh), 75% charging (mAh), absent battery, online supply, 41.5 °C and
  a 100.0 °C critical trip. Missing consent, disagreement between ECDT
  and AML, duplicate or truncated definitions, busy and timeout paths
  were exercised. `ec-read` permits only qualified read transactions.
  These are synthetic inputs. Physical EC and thermal control are untested.
- [DONE] `topo1c-{kvm,extended,tcg}` exercised structured, fallback and
  missing CPU topology against QMP. TCG filtered AMD TOPOEXT; the extended
  AMD case ran on KVM. `topo1-parallel` passed 48 runs at 1/2/4/8/16/32
  vCPUs. Weighted 180-epoch shares were 60/120 or 59/121. Placement
  respects affinity and queue depth before sibling, package and class
  preferences. A class hint cannot change hardware frequency.
- [DONE] `topo1-residency-kvm` measured 0.277–0.831% BSP host CPU and
  0.9298–2.0124% guest non-HLT time across six CPU counts.
  `topo1-residency-tcg` measured 0.555–0.868% and 3.5897–3.926% at
  1/4/8 CPUs. Parked AP time rounded to zero. A prior single-CPU TCG
  outlier (`idle1-tcg`: 50.355% host, 55.5489% guest) remains unexplained.
  None of these counters measure electrical power.
- [PARTIAL] `rates1b` covered six authorization and CPU-set profiles.
  KVM delivered 11 deliberate invalid-MSR faults; TCG returned zero faults
  for that probe. Recovery applies only at the two guarded instruction
  sites. Actual Intel HWP EPP writes, APERF/MPERF and thermal margin still
  require suitable physical hardware.

### Sleep, authentication and USB

- [DONE] `tests/s0o-power-{k,t}` captured PM1 and reset-port traces for
  16 firmware cases. The BSP verifies FADT register banks and chipset
  decoders before writes. `suspend` enters software S0 idle. It drains
  deferred work, saves preferences, syncs writable filesystems and retires
  Ethernet, touch and GPU DMA. It keeps RAM, storage and USB wake available.
  The PIT drops to 20 Hz and returns to 100 Hz on wake. The installed
  desktop and devices resume only after the original account authenticates.
  Enabled Wi-Fi, failed sync or save and uncertain DMA can prevent entry.
  Firmware S3/S4 and resume after loss of controller state remain [TODO].
- [DONE] `build/s0p/native.bin` SHA-256
  `6e5d60d22fa6cb8c300f7c7e1bab405dd35d44c66290b82a2d17ab41c51a1902`;
  installed `build/s0p-installed/system.bin` SHA-256
  `55773120ed63944e5bc7f4ab0a847cd152df6fd5915ee107d33106d3a08b3dbe`.
  `tests/s0p-set{1..5}.log` covers 29 invocations including firmware and
  keyboard wake, PIC, primary and secondary accounts, display, UHCI, xHCI
  and both remappers. In the sleeping translated fixture only the xHCI
  requester retained its 11 pages. The original owner had to log in again.
  Tests held keys and buttons across transitions and checked fresh input,
  traffic silence, preference save failures and peer recovery.
- [DONE] The isolated 19 MiB Argon2id workspace is reserved fallibly and
  erased on release. In `s0p-login7` through `s0p-login12`, all 12
  KVM/TCG × ATA/NVMe × PS/2/UHCI/xHCI combinations refused credential
  allocation at 157 MiB and reached the desktop at 159 MiB. At 158 MiB
  the KVM ATA PS/2 fixture admitted with 5,397 initial free pages and
  refused with 5,373. These are fixture observations, not a RAM minimum.
- [DONE] `verify_s0.py` → `tests/s0-verify2.log` independently checked
  1,470 hashes, 353 screenshots, 232 DMA grant sets and 201 serial records
  across the above checkpoints. It covered 36 successful login tests,
  32 memory refusals, three locks, 28 sleep cycles, 20 suspend faults,
  36 controller retirements, 26 disk routes and 16 power tests.
- [DONE] `s0m-uik`, `s0m-uat`, `s0m-uit` and `s0m-uak` passed 12
  UHCI cases. Firmware DMA is fenced before translation. The two-page
  schedule includes 16 interrupt transfers per endpoint. `s0o-in-{k,t}`
  and `s0r-input-{k,t}` passed delayed xHCI storage with 364 key edges,
  385 reports, ring wrap, detach and fallback. The `s0r` kernel exposed
  two regressions: OVMF's 64-byte VirtIO SCSI BAR was treated as a
  possible alias (`s0r-bars/pci.json`), and the hub's own reset raised
  an enable change (`build/s0r/hardware.log`). Treat `s0r` as an
  experimental benchmark input.
- [DONE] `s0s` corrected the BAR size and acknowledged the observed
  enable/reset pair after checking the downstream port. Live waits for
  discovered hubs to power up before choosing persistence. `s0s-usbk`
  and `s0s-usbt` covered Intel and AMD UHCI handoff, replacement during
  reset, UEFI, quarantine and 36 controller retirement cases. The Live
  suites refused duplicate volumes across a root port and a hub, verified
  a cold downstream remount and left replacement disks untouched. Both
  `s0s-input` runs captured all 364 key edges and 385 HID reports. `s0t`
  additionally checks the hub monitor and port ownership for cached reads.

### Foreground and wireless allocation

- [DONE] `s0r-host` passed 240 workspace tests, with the ignored FAT
  recovery integration test passing separately in `s0r-fat`. Four
  `kernel/tests/allocation.rs` tests use a thread-local allocator to
  refuse individual allocations in production code. Pipe queue and
  reference ownership fail together. Retried command diagnostics preserve
  every byte including the newline. A failed station allocation cannot
  downgrade secured association to open. Retry/association failures
  clear the association ID. `s0r-fg4` verified nested input, prompt
  ownership, lock and cancellation (0.151 s) on the installed fixture.
- [PARTIAL] The Intel Gen3 transport validates PCI ownership before work,
  retains newly published queues on failed fencing, handles simultaneous
  firmware errors before replies, and separates reconnect delays from
  firmware lifetime. Borrowing immutable sections avoids copying
  1,456,864–1,546,992 bytes of firmware data before DMA staging on the
  pinned inputs. The 66 WLAN tests include association, replay,
  token lengths and saved-profile envelope compatibility. These tests
  cannot establish RF behavior, DMA stop or recovery on a physical card.

### Storage, input and application checks

- [DONE] `s0t` reserves completion owners, shared backing and mount leases
  before publication. Registration failure closes the unused backend
  once, after releasing the registry guard. `s0t-swap` preserved resident
  bytes on failed writeback and returned 518 on a failed required read.
  `s0t-swap-normal` covered disabled paging, entropy refusal, exhaustion,
  interruption and recovery. The mapping probe discards 518 interior pages
  of a 520-page mixed-protection region across table boundaries, checks
  both neighbors and verifies full frame and table recovery.
- [DONE] `s0u` binds the Browser profile and download directory to the
  selected account lease. A window owns up to eight immutable snapshots.
  The broker reserves both queue entries before publication and leaves
  a failed event copy available for retry. `s0u-browser` exercised link
  loss, failover and return after DHCP. `s0w-servo` ran the packaged
  Browser on four TCG CPUs with 512 MiB. It checked guest HTTP, DOM
  input, tabs, reload, maximize, reopening from Explorer, duplicate
  names, cancelled and failed downloads, SQLite contents, cold bookmarks,
  diskless operation, scrolling and reduced motion.
- [DONE] `s0v-grant` includes eleven deterministic allocation tests.
  Refusing file or directory grant storage leaves the volume unchanged.
  The session clipboard validates before replacing and erasing text.
  `s0w-conflict-{k,t}` verified refusal after another writer changed
  the bytes or replaced the inode with identical bytes. A colliding
  Save As left each draft available. Independent ext4 reads recovered
  `new`, `olddraftx` and `newdraftx` from the intended files.
- [DONE] `s0v-apps` passed CPL3 isolation, signed package, runtime,
  stream, private document and reboot checks. `s0v-fg4` ran on the
  staged NVMe fixture: 16 prompts, 0.151 s to cancel including key
  injection, no adjusted frame loss. It rejected a second graphical
  stage and checked Code input ahead of a blocked raw Terminal reader.
  `s0v-policy` covered authentication, secondary account policy, link
  loss, DNS timeout and a fresh lease. `s0v-io` and `s0v-mapped` checked
  independent NVMe and ATA ext4 readback. `s0v-external` checked external
  filesystems including damaged metadata and dirty/hibernated refusals.
  `s0w-dirty-{ata,nvme}` used the separate `ext4-probe` build for dirty
  remount, clean detach, `e2fsck`, UID/GID, mode and content on copies.
- [DONE] `s0v-soak` completed 1,000,000 rounds across four KVM CPUs,
  3,000,003 remote loans, restoring 253,542 free frames, 180,583 live
  heap bytes and 4,194,304 committed bytes. `s0w-tcg-audit.log` verified
  the fixture, media and serial hashes for 102 KVM and 51 TCG runs of
  `s0w`. The 17 probes ran at 1/2/4/8/16/32 KVM and 1/4/16 TCG vCPUs.
  The process-weight fixture measured 59/121 to 62/118 epochs. With
  `--probes deadline --cpus 4`, the lone boot program issued a final
  broker call after 8,980 ticks and exited on timeout (512), with all
  frames recovered. `s0w-security` passed six randomized layout boots,
  RELRO, guard, NX, entropy combinations and the paired-service test.

### Paired post-ext4 measurements

[DONE] `probes/s0z-audit-cpu.log` verifies the kernel shipped in
[the s0z Live ISO](filesystem-overhaul-progress.md#previous-images-s0z)
against the post-ext4 reference. Each workload used the same executable
on both sides, seven alternating pairs of cold KVM boots, 2,048 MiB
of RAM, host CPUs 0–3 for timing and 8–11 otherwise. The verifier
reopened 28 boot images, compared the embedded inputs, parsed all
196 serial logs and recomputed results across 252 files. `shell_s`
includes QEMU startup and the named probe, sampled at 100 ms intervals.
The guest timings below are TSC units. CPU residency, VM exits, host
load and SMT affect the results. Median and p95 for handoff and timing
pool respectively 128 and 96 samples per boot.

| Post-ext4 reference → `s0z` | 1 vCPU | 4 vCPUs |
|---|---:|---:|
| Benchmark boot to shell, seconds | 1.925 → 1.824 | 1.924 → 1.725 |
| 8,192 scalar native calls | 2,039,024 → 1,804,892 | 1,733,318 → 1,612,796 |
| 128 spawn/join pairs | 791,618 → 746,386 | 675,932 → 692,942 |
| Map, touch and retire 2,048 pages | 6,951,376 → 5,953,640 | 6,074,674 → 5,652,460 |
| First touch alone | 5,205,908 → 4,653,456 | 4,605,608 → 4,458,224 |
| Discard, read and unmap | 1,634,312 → 1,311,820 | 1,373,452 → 1,200,042 |
| 4,096 yields | 3,568,784 → 3,567,876 | 3,357,116 → 1,174,200 |
| 2,048 compatibility pipe exchanges, 128 bytes | 2,060,634 → 2,375,014 | 2,027,818 → 2,400,798 |
| 8 native writes of 4 KiB | 1,178,481,460 → 1,179,171,492 | 1,148,545,072 → 1,167,346,982 |
| 32 native reads of 4 KiB | 4,076,842 → 4,317,930 | 3,896,266 → 3,979,688 |
| Parked peer wake / round trip | 1,851 / 3,704 → 2,174 / 4,350 | 2,260 / 4,524 → 2,394 / 4,796 |
| Round trip p95 | 4,500 → 4,876 | 5,648 → 5,154 |
| Timer edge median / p95 | 8,468 / 17,326 → 8,433 / 13,774 | 8,682 / 13,786 → 8,030 / 13,342 |
| Weighted epochs, 1:2 | 60/120 → 60/120 | 60/120 → 60/120 |

The 1,024-message paired services report elapsed TSC rounded down to
65,536. At 1, 2, 4 and 8 vCPUs, medians changed from 6,815,744 /
25,165,824 / 31,719,424 / 41,549,824 to 6,815,744 / 12,910,592 /
15,466,496 / 14,876,672. At four CPUs all seven pairs improved for
messages and yields (median costs down 51.2% and 65.0%). All seven
regressed for pipes (up 18.4%). The handoff test confirms two actual
unblocks on CPU 0; a voluntary yield can reelect the caller. Four-CPU
timer edges grouped by index modulo four had medians 8,087 / 7,878 /
8,103 / 7,959. First-touch cost fell in four of seven pairs at each CPU
count. It and the timer tails changed direction from the earlier run.

[PARTIAL] `probes/s0z-pipe-audit.log` rechecked 700 observations from
28 additional boots on host CPUs 12–15. `pipe_cost.c` uses the ELF
compatibility ABI, five repetitions of 2,048 pairs per boot and rotating
buffer sizes. Median TSC per pair of `gettid` calls rose 3,515.79 →
3,928.60 on one CPU and 3,561.88 → 3,925.30 on four. A 128-byte
write/read rose 3,663.14 → 4,253.80 and 3,778.46 → 4,137.02. After
subtracting each boot's `gettid` control, the median additional cost
at four CPUs was 216.59 → 249.01 for 128 bytes and 819.79 → 773.54
for 4 KiB. Much of the difference is visible even without a buffer.
The shared compatibility trap and accounting path merits profiling.
The experiment does not isolate a single instruction or justify removing
extended state preservation, pointer checks or return validation.

#### System call and wakeup controls

[DONE] `probes/s0z-calls-audit.log` independently checked 56 additional
KVM boots, eight ISOs, both rebuilt workloads, placement and 8,428
measurements. Each run used 2,048 MiB, four vCPUs pinned in order to
the indicated logical host CPUs, XSAVE/AVX, WP, SMEP and SMAP.
`call_cost.c` uses native ABI v1 on guest CPU 0. `pipe_cost.c` is the
same ELF executable as above. Values are the median of seven boot
medians on each side, in TSC units. Each boot timed five groups of
2,048 pairs per control and collected 128 confirmed two-way handoffs
in the native test.

| Operation | Host CPUs 0,2,4,6 | Host CPUs 12–15 |
|---|---:|---:|
| Two v1 version calls | 405 → 387 | 592 → 604 |
| Two v1 thread ID calls | 961 → 1,083 | 2,660 → 2,843 |
| Two ELF thread ID calls | 962 → 1,072 | 2,692 → 2,881 |
| One ELF pipe write and read, 128 bytes | 1,075 → 1,169 | 2,825 → 3,102 |
| v1 wake with no waiter, tick read and failed value check | 1,154 → 1,294 | 3,098 → 3,252 |
| v1 round trip with two confirmed unblocks | 3,131 → 3,320 | 7,116 → 6,998 |

Both thread ID calls pass through the full trap handler. Their median
cost rose by 11–13% in the first placement and about 7% in the second.
The short assembly version query changed by −4.5% and +2.0%. Subtracting
the ELF thread ID pair within each boot gave a median additional pipe
cost of 94 → 67 and 163 → 212 respectively. The sign of this residual
and of the handoff change depends on placement. The original 18.4%
pipe regression above remains part of the record. The results point to
work shared by full calls on both ABIs. In particular `lane.rs` accounts
for time on entry, checks for stops and rebalancing, and samples the
clock again before resuming.

#### Trap accounting cost

[DONE] A host-side QEMU plugin (`syscall_path.c`) recorded kernel
instruction addresses from each test `syscall` through the next user
instruction. The two sets of four single-vCPU TCG boots reused the
unchanged paired ISOs, including both earlier test programs. The
`s0z-path2` and `s0z-path3` records include switches where a different
thread resumes. `probes/s0z-path-audit.log` checked 785,640 returns
and 230 per-boot path records against the actual ELF disassemblies,
allowing for the load address. Both runs agreed on the most frequent
path for each operation. Each row describes one call. Instruction
counts here are QEMU callbacks; the KVM timings are separate.

| Common path | Instructions, reference → current | `LFENCE; RDTSC` pairs | Lock-prefixed instructions |
|---|---:|---:|---:|
| Native ABI version | 21 → 21 | 0 → 0 | 0 → 0 |
| Native thread ID | 262 → 262 | 0 → 2 | 1 → 1 |
| Compatibility thread ID | 265 → 257 | 0 → 2 | 1 → 1 |
| Compatibility pipe write, 128 bytes | 593 → 643 | 0 → 2 | 1 → 1 |
| Compatibility pipe read, 128 bytes | 647 → 641 | 0 → 2 | 1 → 1 |
| Voluntary yield | 432 → 304 | 1 → 2 | 1 → 1 |
| Wake during handoff | 377 → 514 | 0 → 2 | 1 → 1 |
| Wait returning to the other thread | 1,434 → 1,332 | 1 → 2 | 1 → 2 |

Both kernels saved and restored extended state once on each full
path in the table. The extra locked increment during a switch counts
the change of owner. In `native/lane.rs`, `Execution::handle` samples
`task::timestamp()` before charging local service and samples again
before resuming. The assembly version query bypasses this code.

[DONE] `clock_control.c` compared four five-byte NOPs with four
`LFENCE; RDTSC` sequences in userspace, two samples per call. Each
64-byte-aligned loop timed 2,048 pairs. Twelve passes rotated and
reversed the order of the six loops. `probes/s0z-clock-audit2.log`
verified the rebuilt program, matching loop bodies after resolving
relative addresses and the four control sites, all four boot images,
QMP placements, 28 KVM boots and 2,016 timings. Each placement used
seven alternating pairs of four-vCPU guests. The columns give TSC
units per pair. The last two columns use the median within-pass
difference on each boot, followed by the median across boots.

| Host CPUs | Operation | Reference → current with NOPs | Extra reads on reference | Extra reads on current |
|---|---|---:|---:|---:|
| 0,2,4,6 | Two `gettid` calls | 892.77 → 1,022.55 | +149.68 | +148.55 |
| 0,2,4,6 | 128-byte pipe write/read | 957.54 → 1,098.28 | +150.02 | +143.56 |
| 12–15 | Two `gettid` calls | 2,540.17 → 2,770.70 | +223.98 | +230.84 |
| 12–15 | 128-byte pipe write/read | 2,708.49 → 2,942.29 | +227.01 | +230.33 |

[PARTIAL] The `s0z` kernel took longer in all 14 boot pairs for
both operations. On the reference kernel, the four additional user
clock reads cost about as much as the observed difference. The
similar size of the `gettid` and pipe changes makes accounting a
useful optimization target. Read placement, privilege transitions,
cache behavior and intervening work differ. This comparison cannot
assign a fraction of the regression to kernel timing. Retain the
[accounting boundaries](../DECISIONS.md#voryael-v071--pulsar-trap-accounting)
until a replacement preserves service, preemption and migration semantics.
The independent manifests are `tests/s0z-paths-verified.json` and
`tests/s0z-clock-verified.json`. The first trace command used an
ambiguous plugin argument; QEMU appended `=on` to the output path.
The two verified runs used explicit `out=` arguments. The first
clock verifier missed a second operand on two RIP-relative accesses;
the corrected comparison resolves both to the same buffer offsets.

#### Idle utilization

`tests/s0z-idle.log` measured 0.277–0.579% host BSP usage and
0.8419–2.4631% guest BSP non-HLT across 1/2/4/8/16/32 KVM vCPUs.
Parked AP host usage rounded to zero. This is a utilization proxy;
there is no physical energy measurement.

#### CPU time for fixed work

[DONE] `probes/s0z-work-time-audit.log` checks 42 additional cold KVM
boots, alternating the two kernels within each of seven pairs at each
CPU count. Each 2,048 MiB guest used the first 1, 4 or 8 host logical
CPUs from 12–19. The 32 threads each ran eight passes of the
[common-release filter](#releasing-all-workers-together), for a total of
2,147,483,648 samples per boot. `verify_work_time.py` rebuilt the test
and the separate Rust oracle, read both boot images and checked all
1,344 sums, placements, raw counters and derived timings.

| vCPUs | Elapsed seconds | Sum of vCPU seconds | Average busy vCPUs | Desktop idle CPU, % of one host CPU |
|---:|---:|---:|---:|---:|
| 1 | 3.163 → 3.185 | 3.156 → 3.179 | 0.998 → 0.998 | 0.437 → 0.469 |
| 4 | 3.171 → 0.876 | 3.165 → 3.441 | 0.998 → 3.928 | 0.448 → 0.451 |
| 8 | 3.154 → 0.474 | 3.145 → 3.551 | 0.998 → 7.476 | 0.454 → 0.456 |

Each cell is a separate median, reference → `s0z`. At four and eight
vCPUs every pair finished sooner and consumed more aggregate CPU time.
The speedups were 3.62× and 6.65×, with 8.7% and 12.9% higher vCPU
time respectively. At one vCPU the elapsed median rose 0.7%, with four
of seven pairs finishing sooner. This longer run is separate from the
single-pass scaling comparison below.

The host sampled the first counter in `/proc/PID/task/TID/schedstat`
for each QEMU vCPU thread at serial markers immediately before thread
creation and after the last join. It timed each group of reads with a
monotonic clock and used its midpoint. Guest TSC per host nanosecond
ranged from 2.6862 to 2.6886. Counter reads took 41–312 µs per group.
After the graphical shell appeared, the test allowed 1.3 seconds to
settle and sampled another three seconds. No AP runtime accrued in any
idle interval. These are host observations of vCPU threads, including
virtualization overhead. They exclude other host threads, and provide
no measurement of joules, clock changes or physical package residency.

#### Same-process scaling

[DONE] `scale.py` runs a fixed workload on each kernel: one initial
thread and 31 children in a single address space. Each applies a
fixed-point filter to 8,388,608 samples. The timer spans thread
creation, all compute work and joins. `scale_oracle.rs` computes the
32 expected sums independently. `verify_scale.py` rebuilt the C program
and Rust oracle, read the boot ISOs and checked all 5,376 outputs from
168 KVM cold boots. The two sets used 2,048 MiB and seven alternating
pairs per CPU count. QMP recorded the mapping of vCPU threads to host
CPUs, assigned round-robin before guest execution.

| vCPUs | Host 16–19: reference → `s0z`, million TSC | Ratio | Host 12–19: reference → `s0z`, million TSC | Ratio |
|---:|---:|---:|---:|---:|
| 1 | 1,123.3 → 1,113.8 | 1.01× | 1,248.3 → 1,272.0 | 0.98× |
| 2 | 1,224.4 → 1,156.4 | 1.06× | 1,246.0 → 704.5 | 1.77× |
| 4 | 1,141.0 → 508.0 | 2.25× | 1,144.0 → 364.3 | 3.14× |
| 8 | 1,162.3 → 499.3 | 2.33× | 1,251.3 → 382.5 | 3.27× |
| 16 | 1,179.0 → 498.1 | 2.37× | 1,117.5 → 379.4 | 2.95× |
| 32 | 1,117.8 → 479.0 | 2.33× | 1,094.6 → 369.0 | 2.97× |

Each ratio divides the reference median by the `s0z` median **at the
same guest CPU count**. From four vCPUs up, `s0z` finished
sooner in every pair. At two vCPUs it won three of seven in the first
set and all seven in the second. Other work shared host CPUs 16–17
during the first experiment. Timings depend on placement and host load.
In both sets elapsed time leveled off around four vCPUs. The reference
reported a single CPU at all filter endpoints. The new kernel observed
every guest CPU through eight and 10–13 CPUs for the larger guests.
Endpoints do not count simultaneous execution. Separate handshake
tests establish overlap. Counts over the available host cores are
oversubscribed; QEMU also warned at 32 vCPUs on this 20-thread machine.
See `probes/s0z-scaling-audit.log` and the 357-file manifest
`probes/s0z-scaling-verified.json`.

##### Releasing all workers together

[DONE] A second workload, `barrier.c`, requires all 31 children to
announce arrival before any thread filters samples. The parent then
releases them with a store and a wake. This changes when work becomes
runnable. It reuses the filter, CPU observations and result checks
from `scale.c`. The table includes creation, waiting at the barrier,
computation and joining, measured separately from the preceding runs.

| vCPUs | Reference → `s0z`, million TSC | Ratio | `s0z` CPU IDs seen at filter entry or exit |
|---:|---:|---:|---:|
| 1 | 1,076.3 → 1,064.6 | 1.01× | 1 |
| 2 | 1,076.6 → 616.1 | 1.75× | 2 |
| 4 | 1,081.3 → 318.5 | 3.39× | 4 |
| 8 | 1,065.0 → 165.4 | 6.44× | 8 |
| 16 | 1,069.0 → 201.8 | 5.30× | 16 |
| 32 | 1,083.5 → 204.2 | 5.31× | 32 |

`probes/s0z-barrier-audit.log` verified 84 more boots on host CPUs
12–19, both embedded executables, 2,688 independent sums and every
phase total. Each kernel saw all 31 arrivals. The reference woke 31
parked children and saw only CPU 0. With multiple vCPUs `s0z` woke
30 parked children; the remaining child continued without parking
on the release word. All seven pairs improved at each count from
two up. At eight vCPUs the median time to the last arrival rose from
0.288 to 2.166 million TSC units. Release through the final join fell
from 1,064.8 to 163.0 million. These are separate medians. The
staggered-start and common-release tests show that the timing of
work availability matters. They do not isolate placement from the
cost of returning to the broker or changes in host load.

#### Installed storage

[DONE] `probes/s0z-installed-audit.log` checked 277 distinct files for
storage, launch and desktop. It covers 84 boot logs, 42 PNGs and 56
stopped ext4 profiles. The initial account range and SHA-256 matched
within each controller pair. The two controllers used different profiles.
For each configuration the test alternated seven pairs of cold KVM
boots, 2,048 MiB, host CPUs 4–7 for ATA and 0–3 for NVMe. Each boot
replaced one file seven times, read every value, checked ext4 and
logged out. `e2fsck -fn` and `debugfs` rechecked all final copies.

| Controller | vCPUs | `put` median, ms | `put` p95, ms | `cat` median, ms |
|---|---:|---:|---:|---:|
| ATA | 1 | 84.753 → 79.575 | 92.701 → 86.297 | 0.763 → 0.731 |
| ATA | 4 | 86.776 → 78.931 | 113.982 → 87.375 | 0.747 → 0.749 |
| NVMe | 1 | 43.667 → 44.982 | 58.336 → 56.948 | 0.771 → 0.781 |
| NVMe | 4 | 42.904 → 42.372 | 49.168 → 48.865 | 0.739 → 0.768 |

Times cover Enter to the next prompt. `cat` hit the cache throughout.
For each ATA replacement, backend writes fell from 112 to 14. NVMe
stayed at 14. Every replacement wrote 57,344 bytes with five flushes,
counted at the ATA backend or NVMe namespace. ATA `put` improved in
six of seven boot medians at both CPU counts. At four CPUs the median
ATA backend write time fell from 2.934 to 0.656 ms; backend flush time
remained about 41.5 ms. NVMe `put` improved in three pairs at one CPU
and four pairs at four CPUs. `probes/s0z-cfg` traced seven additional
replacements per image at four vCPUs. The new driver checked 11 PCI
configuration fields before each of 19 NVMe commands (209 reads versus
zero). These checks guard against a changed endpoint. The timings do
not isolate their cost. See `probes/s0z-disk-summary.log`.

#### Installed desktop and applications

[DONE] `s0z-audit-desktop.log`, `s0z-launch-audit.log` and
`s0z-response.log` under `probes/` cover seven alternating KVM boot
pairs per workload, four vCPUs and 2,048 MiB. Both NVMe images had
the same enrolled account profile. `system.bin` in the current ESP
matched the Installer payload. Launch used host logical CPUs 10–11
(two siblings); desktop used 12–15 (four separate cores). Each timing
includes the host's input and observation costs.

| Probe | Reference median → current | Reference p95 → current |
|---|---:|---:|
| Single `sample` process, ms | 1.503 → 1.448 | 3.572 → 2.522 |
| `echo` and three `upper` stages, ms | 2.717 → 2.669 | 5.685 → 3.886 |
| Window move, ms | 16.9 → 17.0 | 27.9 → 31.4 |
| Resize, ms | 16.4 → 17.2 | 27.8 → 33.7 |
| Change workspace, ms | 50.8 → 49.8 | 56.6 → 56.1 |
| Toggle overview, ms | 45.5 → 44.3 | 60.8 → 55.6 |

Launch measures Enter to the next prompt across 49 samples per case
per image, with a 1 ms polling interval. The four-stage median fell in
only three of seven boot pairs. The small overall change reversed
direction from `s0u`. The graphical tests observed changed pixels in a
specified rectangle at 1024×768 through QMP, 77 events per case per
image. Resize was slower in five pairs. Settings had one launch per
boot: 18.3 → 22.5 ms overall, with four pairs faster. Each p95 uses
the nearest rank across all observations for that case.

Live heap fell from 101,286,208 to 11,170,339 bytes (89.0%) and capacity
from 167,772,160 to 15,130,624 bytes (91.0%) in all seven comparisons.
This measures the kernel heap after the exercise. Other memory includes
page tables, private process pages, DMA backing and boot reservations.
Median idle / pointer host CPU time over three seconds changed from
0.02 / 0.04 to 0.01 / 0.04 vCPU-seconds. `probes/s0z-desktop-pair.png`
shows the last two desktop, Terminal and Settings captures.
See the [longer application test](visual-overhaul-progress.md#repeated-foreground-launches).

#### Earlier comparisons

[DONE] The reference is the 603-file post-ext4 tree at the top of this
record. `tools/bench_kernel.py --compare-kvm` alternated kernels on
identical programs, seven cold boots per kernel per CPU count. CPU probes
used 2,048 MiB. `verify_bench.py` checked the embedded kernels, programs,
media and transcripts and recomputed the medians and pooled percentiles.
`probes/s0w-audit.log` covers 252 files including 196 serial logs and
28 boot images. The measured `s0w` kernel was 9,494,928 bytes, SHA-256
`32345fbbaacb677e0012d9d10b069092baae04c97b3ae64669f52395a5af8668`.
The original was 8,949,376 bytes. Each cell below is reference → `s0w`
in guest TSC units unless marked otherwise. Host logical CPUs 0–3 ran
timing and 4–7 ran the other probes. Host load, SMT and VM exits affect
these observations. Compare within each pair.

| Probe | 1 vCPU | 4 vCPUs |
|---|---:|---:|
| Benchmark boot to shell, seconds | 1.924 → 1.824 | 2.024 → 1.824 |
| 8,192 scalar calls | 2,024,180 → 1,941,224 | 1,902,156 → 2,128,296 |
| 128 spawn/join pairs | 787,686 → 755,784 | 749,890 → 843,636 |
| Map, touch and retire 2,048 pages | 6,569,016 → 6,875,360 | 6,426,594 → 7,125,124 |
| First touch alone | 5,025,624 → 5,305,870 | 4,903,646 → 5,575,988 |
| Discard, read and unmap | 1,523,726 → 1,480,242 | 1,504,036 → 1,530,114 |
| 4,096 yields | 4,915,396 → 5,020,270 | 4,331,920 → 1,570,690 |
| 2,048 pipe exchanges | 2,889,664 → 3,236,218 | 2,175,436 → 2,454,852 |
| Parked peer wake / round trip | 1,910 / 3,828 → 1,750 / 3,502 | 1,662 / 3,324 → 1,928 / 3,860 |
| Round trip p95 | 4,446 → 4,246 | 3,708 → 4,932 |
| Timer edge median / p95 | 9,027 / 13,798 → 8,865 / 14,226 | 7,167 / 10,964 → 7,688 / 13,280 |
| Weighted epochs, 1:2 | 60/120 → 60/120 | 60/120 → 60/120 |

The 1,024-message probe reports a quantized TSC lower bound. At 1, 2,
4 and 8 vCPUs respectively, medians changed from 4,718,592, 18,677,760,
28,377,088 and 39,780,352 to 4,718,592, 9,240,576, 12,320,768 and
13,697,024. The four-CPU reduction was 56.6%. Additional virtual CPUs
still increase the absolute cost of this small exchange.

[PARTIAL] The earlier `s0t` run used host CPUs 12–19. At four vCPUs
discard improved 551,258 → 323,406 and wake improved 3,654 → 3,496.
These gains varied across hosts' CPU sets. The fourth PIT edge showed
a distinct cost: medians by index modulo four in `s0t` were 11,105 /
9,308 / 9,475 / 20,455 over the 96 edges per boot. Keeping a sole boot
thread local until the next required broker operation removed that pattern
in `s0w`: 7,791 / 7,775 / 7,471 / 7,671. Its paired four-CPU control
was 636 → 637. The timer tail, pipes, first touch and four-CPU handoff
still need work. TLS, extended register state and IRET checks remain enabled.

The installed measurements used enrolled snapshots with matching profile
fingerprints and the original disk controller. `probes/s0r-audit.log`
covers 529 files. `probes/s0u-audit2.log` covers 118 files including 42
transcripts and 28 ext4 profiles. The second launch and NVMe comparison
used disjoint CPU sets (4–7 and 0–3); the first launch run shared host
CPUs with ATA. `e2fsck -fn` and `debugfs` verified stopped image copies.

| Installed probe | Reference → comparison |
|---|---|
| `s0u` NVMe `put`, 1 / 4 vCPUs, ms | 42.510 → 43.618 / 42.779 → 43.823 |
| `s0u` NVMe `cat`, 1 / 4 vCPUs, ms | 0.693 → 0.701 / 0.739 → 0.719 |
| `s0r` ATA `put`, 1 / 4 vCPUs, ms | 84.349 → 80.630 / 81.270 → 75.410 |
| `s0r` ATA `cat`, 1 / 4 vCPUs, ms | 0.707 → 0.720 / 0.709 → 0.672 |
| `s0u` one process / four stages, 4 vCPUs, ms | 1.522 → 1.551 / 2.552 → 2.576 |
| `s0r` desktop live / committed heap, bytes | 101,286,208 → 11,170,339 / 167,772,160 → 15,130,624 |
| `s0r` move / resize, ms | 13.0 → 13.1 / 13.2 → 13.1 |
| `s0r` workspace / overview / Settings, ms | 43.7 → 42.3 / 40.2 → 40.5 / 14.2 → 14.0 |
| `s0r` idle / pointer, vCPU seconds per 3 s | 0.01 → 0.01 / 0.02 → 0.02 |

ATA backend writes fell from 112 to 14 per replacement; NVMe stayed
at 14. Both retained 57,344 written bytes and five flushes. In
`probes/s0r-cfg` the current NVMe path performed 209 PCI configuration
reads per replacement versus zero in the reference. Both issued 19
commands. The 11 reads per command check the PCI endpoint and command
state. The traces do not isolate the cause of the extra millisecond.
Desktop latency measures visible framebuffer change through QMP. The
heap figures are for a 1024×768 display. At 4K the three surfaces alone
require about 95 MiB.

`tests/s0w-idle-k` measured BSP host usage of 0.277–0.579% and guest
non-HLT of 0.6380–1.7577% across all six CPU counts. Parked AP host time
rounded to zero. `s0w-idle-t` measured 7.814% host and 22.6667% non-HLT
on one TCG CPU during other work. Seven further one-CPU boots on host
CPUs 8–9 (`s0w-idle-repeat0` through `6`) gave 0.832–0.868% host and
3.7309–4.4111% guest. The earlier 50.355% result remains unexplained.
The host interval excludes diagnostic typing; the guest interval includes
the second command. None of these samples establish energy use in watts.

## Voryael v0.7.1 — Pulsar: desktop

[DONE] The [wallpaper gallery](visual-overhaul-progress.md#desktop-wallpapers)
replaces the three procedural backgrounds with six embedded JPEGs. The
locked workspace build, all-target check and 172 tests passed. The
separate FAT recovery test also passed. See the [media record](filesystem-overhaul-progress.md#pulsar-kernel-media)
for image names and checksums.

## Voryael v0.7.1 — Pulsar: storage

[DONE] The [current storage record](filesystem-overhaul-progress.md) covers
the native ext4 system and private profiles, RAM and opt-in USB Live
sessions, copy-only conversion, journal fault injection and offline repair.
The [installer performance record](filesystem-overhaul-progress.md#installer-performance)
covers 42 NVMe and 12 ICH9 AHCI installations in QEMU. With `FRESH` on
new NVMe images and a fixed payload, increasing capacity from 64 GB to
2 TB added 0.1889 s (9.49%) to the median. On the 2 TB AHCI image,
raising the combined I/O cap from 48 to 240 MiB/s saved 4.3968 s.
`ERASE` retains the full blank check. The original build refused all
five large capacities. Physical drive behavior remains [UNTESTED].
The locked build, all-target check and 170 tests passed. The opt-in FAT
recovery test passed separately.

At the preceding migration checkpoint, all four installations matched the
installer's `system.bin` by SHA-256. The packaged Live kernel also passed
`tools/test_core.py` with 1, 2, 4, 8, 16 and 32 vCPUs. Installed
applications and four-CPU pipelines passed; both converted and fresh
ATA installations passed signed update and rollback trials on copies.
Evidence is under `target/p071/`. The checkpoints below retain
their original versions, paths and timings for comparison.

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
and [boot-tested images](filesystem-overhaul-progress.md#historical-media-through-v070).
Each numbered section describes the build at that point. In particular,
phase 11 replaces the physical reservation and queue charging described
in phases 5–6 and extends the migration boundary from phase 4.

### Kernel development report

[DONE] The local installer and Live images booted on SeaBIOS and OVMF.
Five installations reached the desktop from disk, including ATA, ICH9
AHCI and NVMe. Each installed kernel matched the installer payload. The
locked workspace build passed, with 185 tests passing and zero failures.
The one ignored FAT recovery test passed separately. The [media record](filesystem-overhaul-progress.md#historical-media-through-v070)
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
  [p11-pool images](filesystem-overhaul-progress.md#historical-media-through-v070) and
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

See the [media record](filesystem-overhaul-progress.md#historical-media-through-v070)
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
| `bios.log`, `uefi.log`, `esp.log`, `live-check.log`, `corrupt.log`, `ata.log`, `nvme.log`, `update.log` | [DONE] Fresh installations, Live saves, corrupted payload refusal, ext4 dirty remount and clean detach, signed update and rollback. See [payload identities, timings and qualification boundaries](filesystem-overhaul-progress.md#historical-media-through-v070). |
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
The new files are the [packaged Live and installed kernels](filesystem-overhaul-progress.md#historical-media-through-v070).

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
the then-current filesystem crate, `userland/include/voryael.h`, the Live build
script, ISO manifest and documentation. The four tracked assembly objects
match the baseline and index.

The local `baseline/` and `p11-pool/` directories each contain an
`inputs.tar` and a `tree.sha256`. The latter checkpoint captures all 693
project files, including uncommitted inputs and the final documentation.
The [source bundles on the ISOs](filesystem-overhaul-progress.md#historical-media-through-v070)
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
kernel address. The boot media [payload hashes](filesystem-overhaul-progress.md#historical-media-through-v070)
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
cargo test --locked -p voryael-storage --test fat_recovery every_fat_write_and_barrier_preserves_a_complete_generation -- --ignored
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
uses a 192 MiB template to provision blank 192 MiB–2 TiB disks on the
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

### Historical storage behavior and rollback

This section describes the Nebula build only. For v0.7.1 use the
[filesystem guide](wiki/Filesystems.md) and [offline conversion instructions](filesystem-overhaul-progress.md#offline-conversion-of-older-installations).
At this checkpoint, writable external storage required a provisioned
FAT32 volume. NTFS and ext4 were read-only.

Clean media then needed no migration. Journal headers retained the additive
checksum at bytes 24–27, put `CRC1` at 28–31 and store a full transaction
CRC-32 at 32–35. Replay checks all destinations and records before any
home write. An old untagged header with zero reserved bytes still uses the
legacy checksum. This protects transactions, not long-term file contents.

The old rollback test used the same on-disk format across builds.
`test_rebrand.check_disk` verified an older kernel's
notes and preferences through two new-kernel boots and an old-kernel boot
on the same disposable image. No conversion or restore was required.

### Local acceptance and artifact

| Gate | Evidence |
|---|---|
| Build and transaction tests | `cargo build --workspace --locked`; `cargo test --workspace --locked`: 53 passed. Includes mount-path boundaries, v5 full-disk and interrupted saves, directory updates and CRC rejection before replay. |
| FAT32 interruption and replay | `fat_recovery`: cut a growing replacement at every sector write/flush, for write-through and buffered media (budgets 0–22 each). Remount exposed only the old or new bytes. `mtype` agreed, an unrelated file survived, and `fsck.fat -n` passed after each cut. This models sector writes and honored barriers, not torn physical sectors. |
| Guest and independent readers | `tools/test_storage_stage.py`: GPT-selected FAT create/replace/rename/delete/sync and cold readback; preserved a second file on full media; refused mismatched FATs and corrupt backup GPT. `mdir`, `mtype`, `fsck.fat` checked guest output. Genuine `mkntfs` and `mkfs.ext4` images: resident/nonresident NTFS data and ext4 contents compared with `ntfscat`/`debugfs`; `ntfsfix -n` and `e2fsck -fn` checked the fixtures. Write attempts, hibernated/dirty NTFS and dirty/journaled ext4 were denied, with image hashes checked. |
| Regressions | Fresh BIOS and UEFI disk images booted with v5 and three read-only fixture mounts. `test_hardware.py` passed xHCI input/optical media, timeout/fallback and NVMe persistence; `test_core.py` passed 1/2/4/8 CPU and fault-report gates. Native app ABI, desktop save/copy/reboot and four-vCPU Servo passed, including downloads, persisted bookmarks and reopening a saved HTML file. Physical disk power loss and physical hardware remain unverified. |

The negative suite also checks unprovisioned FAT write refusal, malformed
NTFS fixups and attribute lengths, a nonempty NTFS log on a clean-flagged
volume (located independently by `ntfscluster`), and invalid ext4 group geometry. An
unsupported root extent depth caused a controlled directory-read failure.
Refused images were byte-identical after guest shutdown.

To repeat the storage gates, use a Python environment with `pycdlib` and
Pillow, QEMU/Limine, `sfdisk`, dosfstools, mtools, ntfsprogs and e2fsprogs.
For the current tree, point `KERNEL` to `KERNEL.BIN` extracted from the
matching Live ISO:

```sh
cargo build --workspace --locked
cargo test --workspace --locked
cargo test --locked -p voryael-storage --test fat_recovery -- --ignored --nocapture
python3 tools/test_storage_stage.py "$KERNEL"
python3 tools/test_hardware.py "$KERNEL"
python3 tools/test_core.py "$KERNEL"
python3 tools/test_desktop_storage.py voryael-v0.7.1-pulsar-x86_64-live.iso
python3 tools/test_servo_desktop.py voryael-v0.7.1-pulsar-x86_64-live.iso --cpus 4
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
- The rebrand preserved the then-current storage layout and boot identifiers.
  The [v0.7.1 migration](filesystem-overhaul-progress.md) retired that layout.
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
