# Voryael Design Decisions

## Overview
This document records key architectural and implementation decisions made during the development of Voryael. Each decision is documented with its rationale, alternatives considered, and current status.

## Voryael v0.7.1 — Pulsar: dispatch, page ownership and crash records

- Plan service loans before publishing the first mailbox. A greedy
  choice can serialize three services with masks 3, 5, 5 even when three
  CPUs are available. Reuse the thread planner's breadth-first search,
  preserving each admitted winner and choosing locality only for the
  newly occupied CPU. A saturated set stays closed as requests are added.
  Recompute eligibility after each success so an impossible candidate
  cannot consume a fair turn. Keep all storage bounded by the CPU limit.
- Sample thread state at a joined broker boundary. This avoids reading
  an AP's changing register queue and allows a fixed-size copy after full
  destination validation. Derive native waits from the existing thread
  state, including the distinction between queued and parked family calls.
  Keep final counters alongside an uncollected return value. Use the
  snapshot to test revocation only when the observer controls the event
  that ends the wait. In cross-process tests the parent observes aggregate
  child state and wakes a specific shared-word waiter; TIDs remain private.
- Resolve overlapping affinity masks before lending registers. Greedy
  placement left an idle CPU in a four-thread test across both one root
  and a fork family. Use a multi-source breadth-first search on up to
  32 CPUs, with a fixed array of bit masks. Each successful path adds one
  occupied CPU. A failed search leaves the existing plan intact. Skip the
  search when all eligible CPUs have work or all queues are singletons.
  Keep the existing weighted elections and placement preferences.
- Keep the BSP interrupt table static and acquire one page per admitted
  AP before publishing its entry point. Remove the unused BSP continuation
  backing while preserving AP stack addresses and guards. At four CPUs
  this avoids 28 unused table pages and 16 unused stack pages before
  accounting for ownership records and link layout. This restores the
  159 MiB NVMe/xHCI login fixture while preserving the Argon2id parameters,
  scratch zeroization and physical reserve. Refusal after publishing an
  AP entry would leave a race with startup and TLB membership.
- Extend anonymous fault handling up to four 64 KiB runs only after
  seeing hardware writes to a complete preceding run. A partially
  populated run alone is poor evidence of a stream. Limit the extension
  to the current page table, require at least 32 MiB free and use the
  existing fallible allocation for each run. Failure to acquire a
  speculative run leaves the original fault resolved. This can spend
  up to 192 KiB extra when a stream ends abruptly. Stop after the first
  run in a space with a swap pager, including when all slots are free.
  In `k4h`, speculative pages changed resident counts and let an
  untouched neighbour compete for a swap slot. The asynchronous swap
  probe now keeps the neighbour within the same leaf and checks its
  eligibility before filling any slots.
- Check absolute PIT expiry in the shared native `wait_u32` admission
  path after word validation and before publishing the waiter. Both
  a CPU-local successor and a joined broker can wake a peer before the
  next timer sweep. Socket readiness keeps its separate timeout result.
- Expose a sanitized x86-64 `SA_SIGINFO` snapshot. The handler can
  inspect its sender and interrupted registers. `rt_sigreturn` always
  restores the saved kernel copy, including FS, the original mask and
  extended registers. Copy only defined fields; FXSAVE leaves padding
  unwritten and XSAVE can skip inactive components. Offsets were checked
  against Rust libc's x86-64 definitions and the x86 UAPI headers.
  No new dependency or third-party implementation was added.
- Use the joined wait queue for `futex_waitv` and a launch-wide quota
  for ELF signal payloads. Validate against the Rustix and linux-raw-sys
  x86-64 ABI definitions and UAPI headers. No external runtime or
  implementation code was imported. Keep signal credentials, saved
  contexts and retirement authority in the kernel. Convert absolute
  waits against the fixed boot origin: two running clock samples would
  shorten the interval by any intervening interrupt or descheduling.
- A singleton address-space election preserves the service floor without
  a candidate allocation. Retain the existing weighted scan on contested
  CPUs. Packed candidate masks improved sparse host workloads but slowed
  the crowded case. Stop and admission share one atomic modification
  order. Follow a missed extended admission with a short dispatch so a
  fast caller cannot exclude a late CPU indefinitely.
- Distinguish a voluntary reschedule with work ready from a wait in the
  desktop scheduler. At a foreground turn boundary, charge the completed
  service and start another election with the heartbeat. Only a task with
  no immediate work withdraws for the rest of the pass. The old rule
  could select idle between two runnable turns, delaying a prompt by a
  PIT interval. Use idle-task service to test this property independently
  of compositor time, device waits and host speed.
- During software S0, use the owned xHCI event cycle and UHCI transfer
  status as hints to avoid repeated PCI configuration reads. Check quiet
  controllers at 250 ms intervals for hotplug and health. Keep the 20 Hz
  wake timer, full checks on entry and exit, and PCI validation before
  touching device registers. An uncertain stop retains DMA and prevents
  a second suspend. The tradeoff is additional detection latency for
  changes that do not post a completion.
- Finish publishing an uncontested installed pipeline to the originally
  free eligible APs before collecting returns. A tick between submissions
  can otherwise settle a partial wave and block readers before the other
  stages have run. Keep CPU 0 available, preserve the fair election for
  competing groups and bound each publication by the initial CPU mask.
  Force the tick crossing only in a privately built test kernel.
- Preserve the original boot deadlines and record outcomes before QMP
  attachment. Test a host event-monitor change only with private QEMU
  builds and unchanged disks. Keep the BIOS contention measurements,
  standalone EFI controls and operating system tests separate.
- Keep the boot limit absolute across sleeps, clone, fork, migration and
  local elections. `max-run-ticks` may only shorten the 90-second default.
  Check expiry on admission and after joining, before starting pending
  broker calls. Retain short service for device grants, contested family
  placements and pending timer or broker work. Eligible compute-only
  families and multithreaded ELF launches may elect locally for up to
  four ticks. Join on the first request requiring the owner.
- Use one CPU-owned signed TID for register-only ABI selection. Both ABIs
  share the trap allowance and syscall counter. A placement request
  clears the shortcut until the caller has returned to the scheduler.
- Reclaim a private anonymous page only after checking its ownership,
  software permissions and contents on the stopped root. Preserve the
  virtual address and access rights. Keep nonzero data resident unless
  the owner explicitly discards it or authenticated page-out succeeds.
- Refresh a profile view against the original file selection. Do the
  read and all size and policy checks before retiring any leaf. This
  lets a caller retry a conflict without losing local edits. Replacement
  invalidates parked destinations even when the new view has the same VA.
- Capture the first crash frame at SysV function entry. A compiler spill
  can cross a page before inline assembly reads RSP. Following the saved
  frame pointer onto another page would make the reporter depend on an
  unverified mapping. Retain the single-page bound, increasing frame
  addresses, kernel text offsets, eight-entry cap and redaction. Verify
  the first caller against the linked ELF and all emitted offsets against
  the journal.

## Voryael v0.7.1 — Pulsar: cold boot measurements

Record serial markers, request counts and the deadline verdict before
opening QMP. The monitor connection can wake the host event loop. Keep
the original stopped disk, a fresh variable store per trial and separate
post-connection statistics. Compare the default QEMU process with an
optional process-local fallback under identical disk and controller
arguments. `tools/ovmf_poll_control.c` uses the test host's libseccomp;
it has no role in the native build or boot sequence. The standalone
EFI reproduction and the [failure record](docs/filesystem-overhaul-progress.md#cold-firmware-boots-on-k3z)
give no basis for changing the installer layout or extending timeouts.

## Voryael v0.7.1 — Pulsar: service scheduling and descriptor events

- Transfer ownership of one boxed execution context through a typed AP
  mailbox. Retain the process lease and all grant decisions on the BSP.
  Pair descendants have no endpoints and can outlive a parent dispatch.
  Choose the oldest eligible child across both parents so a pinned worker
  can progress even when another family repeatedly requests the same AP.
  Cancellation sends a reschedule IPI and waits for the stopped context;
  the AP one-shot also covers an interrupt arriving before user entry.
- Keep the ELF readiness index in the joined file broker. The Rust
  `polling` 3.12.0 epoll backend uses host `rustix` descriptors; it cannot
  provide the kernel's open-description lifetime or address validation.
  No external implementation was imported. Reserve the queue slot at ADD,
  remove watches before reusing a target, and preflight all result records
  before consuming even one. Keep an armed timer in the deadline heap
  only until it becomes readable. Count missed periods on demand, including
  realtime periods before boot, without interrupting for every missed tick.
- Measure QEMU vCPU runtime with per-task `schedstat` when available.
  Select a single counter source for the lifetime of a VM. Keep raw `stat`
  tick samples in sleep evidence for comparison with the earlier results.
  Neither counter measures electrical energy.

## Voryael v0.7.1 — Pulsar: temporary mappings and sparse frames

- Keep seals with the anonymous file inode. Admission and `fcntl` run in
  the joined broker, so they can check every existing pin's maximum write
  permission before changing any seal. A later protection change cannot
  create write rights on a view opened after a write seal. Preserve the
  distinction between a memfd and a regular file after unlink.
- For shared anonymous pages, let each mapping pin own a frame. Use the
  temporary-page budget and existing alias, copyout and futex paths. Stage
  every new frame before changing a fixed destination. An overlapping
  replacement needs sufficient independent quota for its new pages.
- Store the first isolated frame directly in the 64 KiB chunk. Allocate
  the individual frame table only when a second page needs it. Fork
  shares the isolated frame directly. Partial retirement collapses a
  table with one survivor. Complete allocation before moving the old
  owner. Clear unpublished whole pages through integer `rep stosq` on
  x86-64 to preserve interrupted SIMD state. Short worker
  stacks start with one private page; copy the TLS template and self
  pointer before making the thread runnable. Retain the guard, read-only
  zero backing, frame reserve and full invalidation requirements.

## Voryael v0.7.1 — Pulsar: file selection and installed launches

- Carry the expected mount, inode and generation alongside the path.
  A `SelectedFile` is a request to check that identity, never an open
  capability by itself. Walk once under the mount lock, check ancestors,
  aliases and current permissions, then use the selected inode before
  dropping the lock. Keep the comparison and transaction together for
  conditional writeback. Deferred operations recheck when executed.
- Limit the installed package selection to a single synchronous pipeline
  construction. The BSP serializes this with receipt commits. Select on
  the first bundled stage, enforce removal on every bundled stage and
  drop the selection on return. Signed files still use their own checks.
  If commits become concurrent, this ownership rule will need a lease.
- Submit both receipt LBAs together on NVMe. Check all ranges before
  issuing anything. Maintain independent DMA ownership and buffer positions
  through reordered completions. A failed transfer remains an I/O error;
  receipt validation chooses among successfully read records.
- Keep the Browser ELF uncompressed. A disposable gzip experiment reached
  login on larger guests, but Limine exhausted memory loading the module
  on a 159 MiB BIOS guest that booted the production payload.

## Voryael v0.7.1 — Pulsar: session and worker ownership

- Keep one typed mailbox per active application stage and a single BSP
  publisher. Transfer the private execution context by ownership. The
  worker returns on kernel CR3 before the broker can collect that context.
  This permits independent jobs without exposing accounts or desktop
  grants to the AP. Collect results for one pipeline in order. Discard
  uncommitted output on cancellation. Place extra stages on spare APs
  after each eligible job has had a placement opportunity.
- Reserve both guarded stacks before admitting an AP for storage. A separate
  submitted state closes the gap between publishing a request and claiming
  it. Cancellation can win in that gap. Ordered requests on a single queue
  stay serialized. The broker still owns protocol progress.
- Run installed layout policy in a private PIE with read and reply calls
  only. Share layout code with the Live and recovery builds. The kernel
  retains IDs, pixels and authority, checks each packet against the original
  request and drops an unresponsive client. No package receipt bit or
  general-purpose launch capability was added.
- Keep writable ELF files in a private tree with a page quota. Preserve
  inode and open-description lifetimes independently of directory entries.
  Reserve the complete sparse snapshot before replacing any existing
  mapping. Require private frames before granting executable access.
- Give each shared RAM-file page one inode owner and pin it for every
  alias. This keeps descriptor I/O coherent after rename, unlink or close
  without a second cache. Charge holes at mapping time and reject partial
  EOF pages and overlapping truncation until there is a fault protocol
  for revoked backing. Retain the original descriptor's write ceiling.
  Match shared futex wakes by frame and offset, but track the particular
  virtual address separately so that unmapping a sibling alias is harmless.
  The existing native ext4 grant protocol keeps explicit conditional sync.
- Use a separate first block to identify abandoned paging files. Only
  matching name, volume, owner, mode, link count, grant and inode generation
  permit reclamation. Loss of the volatile key still ends the address space.
- Stream up to eight disjoint NVMe operations and group adjacent JBD2 writes.
  Completion identity permits out-of-order buffer reuse. Journal barriers
  remain mandatory, including when a single request spans several refills.

## Voryael v0.7.1 — Pulsar: trap accounting

Charge synchronous same-thread work to its caller. A single-threaded ELF
stream transfer can stay within a continuous interval until the next real
boundary. Start a new interval on the executing CPU after an election or
switch; timestamps from a prior CPU cannot be reused after migration.
Register-only queries count toward the same 4,096-trap dispatch budget.
The final query enters the election path. A broker request at exhaustion
cannot obtain a same-tick continuation.

[Paired traces and timing controls](docs/overhaul-progress.md#trap-accounting-cost)
identified the previous cost on short calls. Measure timer-driven service
and tight scalar-query service separately: an uninterrupted query loop can
exhaust its allowance before the timer fires. Preserve validation, register
state and the original timer and deadline bounds in both controls.

## Voryael v0.7.1 — Pulsar: contention on small machines

The frame pool receives whole buddy trees in order at startup. Use the
populated prefix, including banks that temporarily run out of frames, for
CPU preference rotation. Otherwise every CPU with no assigned tree starts
at the same fallback bank. A preempted ticket holder then delays many
unrelated allocations.

Try each eligible bank without joining a queue before taking a blocking
pass if a lock was busy. This preserves access to a sole DMA-compatible
bank. Keep one IRQ-masked bank lock at a time, the global reserve check
under that lock and the original token for releases, sharing and splitting.
The [paired pressure runs](docs/overhaul-progress.md#small-memory-smp-verification)
retain the original 300-tick worker deadline and workload.

## Voryael v0.7.1 — Pulsar: timer dispatch and document ownership

The single-threaded native boot runner starts before the desktop tasks.
Without streams or a profile it can keep its address space on the BSP
across PIT edges. Recheck the sole thread slot and the absolute 9,000-tick
deadline at each IRQ. Keep the trap budget, service charge, stop requests
and local election. A spawn invalidates the shortcut. Process families,
Browser and other clients requiring a broker retain their service bounds.
This removes a recurring fourth-tick return through the broker. The
[measurements](docs/overhaul-progress.md#paired-post-ext4-measurements)
separate timer latency from weighted shares and voluntary handoffs.

The kernel must still type-check every privileged CPU binding under
`cargo check --all-targets`. Only the isolated host algorithm harness
omits the MSR and HLT bindings through `local_hardware!`. Host tests
exercise decisions with supplied data; QEMU exercises the instructions.

Bind a document or download to its original mount and stable identities.
Comparing bytes alone misses deletion followed by identical replacement.
Reserve lookup grants before creation, keep a rejected draft editable
and require an unused Save As name. Publish a Browser event and its
immutable document together. Retain the event until a complete copy.
Use bounded `arrayvec` storage for the address field and zeroized
clipboard. Keep graphical key ownership tied to a committed surface PID.

## Voryael v0.7.1 — Pulsar: device retirement and sleep

Separate a device's identity, controller state and memory ownership.
Preserve the PCI function, IDs, class/revision, subsystem and BARs across
transitions. Stop the engine, disable bus mastering and drain transactions
before surrendering DMA. Keep backing and grants if either fence is
uncertain. Repeated suspend attempts must leave healthy peers alone.
For xHCI, enable mastering after descriptor setup and before publishing
ERSTBA: QEMU can read the segment table immediately. For UHCI, fence the
firmware frame list before activating translation. Check peer BAR extents
without probing a running controller.

Implement S0 idle first. The current kernel can preserve RAM and USB input
while retiring network and presentation devices. A firmware sleep state
would additionally require a verified resume trampoline and controller
power restoration. Restrict AML evaluation to bounded reads and require
independent EC descriptions plus explicit consent for hardware reads.
Use CPU-local halt intervals for idle accounting. Restrict optional HWP
preference changes to a qualified complete CPU set with rollback.

## Voryael v0.7.1 — Pulsar: wireless command storage

Use the already locked `arrayvec` 0.7.9 directly in `wlan`, with default
features disabled and `zeroize` enabled. Its only enabled dependency is
the existing `zeroize`. The reviewed slice append checks remaining space
before copying, and zeroization covers the backing array. Use the
[MIT option](LICENSES/arrayvec.txt). The static limits come from the
firmware layouts and protocol message counts. Keep variable packet data
in fallibly reserved vectors and borrow immutable sections of the pinned
firmware images. DMA receives its own copy and owner for each section.

## Voryael v0.7.1 — Pulsar: allocating shared owners

Use `triomphe` 0.1.17 with default features disabled for kernel reference
counts. The reviewed crate has no active dependencies in this configuration,
uses `alloc` and atomics, checks layout construction and null allocation in
`try_new`, and uses release decrements and an acquire fence on final drop.
These owners need no weak references. The stable toolchain gates
`alloc::sync::Arc::try_new` behind `allocator_api` or `allocator_ext`.
Keep the unsafe reference-counting implementation in the upstream crate.
Use its [MIT license](LICENSES/triomphe.txt). Reserve ticket storage and
shared state before publishing an ID, and finish a mounted profile if its
lease cannot be published. A submitted worker holds only owned input.

## Voryael v0.7.1 — Pulsar: replacing local ISO builds

ISO9660 images are built and verified in a staging directory before being
copied. For unpublished development builds of the current version, atomically
replace the canonical installer, Live and alias files in both the project and
the archive instead of creating hash-suffixed history copies. Keep published
release artifacts immutable. On explicit request, remove superseded local
v0.7.1 development ISOs while preserving the current pair and aliases.

## Voryael v0.7.1 — Pulsar: desktop wallpapers

Embed the six supplied JPEGs unchanged so the desktop, first run and
authentication have the same artwork before any private volume is mounted.
Only the selected built-in image enters the decoder. Reuse the locked Rust
`zune-jpeg` 0.5.15 and `zune-core` 0.5.4 with default features disabled for
the kernel. The scalar `no_std` path needs no host service. The temporary
RGB output is at most 7,500,000 bytes for these inputs. Use fixed-point
bilinear sampling and a centered crop to fill each viewport. Cache the
finished desktop; clear to a solid color on a reported rendering failure.

Share the gallery and [stable IDs](docs/desktop-style.md) across the
wizard, Settings and account preferences. Keep the previous default ID
for Lone Pine. The [notices](LICENSES/wallpapers.txt) cover the decoder's
MIT license. Confirm public redistribution rights for the six images
before publishing a release.

## Voryael v0.7.1 — Pulsar: opening Terminal on demand

Start the compositor and re-enter a closed Live workspace with no open
windows. Keep the shell task running: it dispatches desktop input and
processes commands when the system console has focus. A prompt on COM1
signals shell readiness independently of the visible desktop. Graphical
tests that need the console must open it with Super+Enter or the dock.
Text recovery keeps its direct prompt.

## Voryael v0.7.1 — Pulsar: installation on large disks

The original target check read every sector and formatting repeated most of
that work. Preserve the exhaustive check as `ERASE`. Offer `FRESH` only by
explicit confirmation on a known new disk. It excludes unused profile space
from the scan. A quick check cannot prove the rest of the disk is empty;
warn before authorization. Bind the policy to retry and use the exact checked
ranges to constrain provisioning. Keep the existing GPT, account and
publication contracts, 512-byte sectors and u32 addresses (2 TiB inclusive).

Use the existing MIT ext4 core and its checksummed lazy groups. The first
allocation materializes the required maps in the same JBD2 transaction.
Preserve the full ownership and namespace audit. Store only populated
prefixes of ownership pages. Keep the real last block bitmap and the sparse
superblock backups. Skip zeroing only where the exclusive installer already
verified zeros or where the ext4 format defines unwritten metadata. Do not
rely on discard returning zeroes.

The offline module is an uncompressed disk image. Batch consecutive
nonzero sectors, compare the relocated image after flush, and parallelize
independent CPU work and disjoint NVMe transfers. Keep metadata publication,
journal fences and the two profile writers ordered. Reuse the locked Rust
SHA-256 dependency for incremental hashing. No additional upstream code or
Linux service is required. See the [measurements](docs/filesystem-overhaul-progress.md#installer-performance).

## Voryael v0.7.1 — Pulsar: Final ext4 Migration

This decision supersedes earlier filesystem retention and dual-format
installation proposals. Use `voryael-storage` for the VFS, bounded block
devices, GPT and external formats. Use the existing native `voryael-ext4`
core for all system and account storage, including temporary desktops.
The [source and license review](docs/filesystem-overhaul-progress.md#source-review)
remains applicable. No Linux filesystem service runs in Voryael.

Keep the FAT32 boot partition and the external FAT32 redo format. Keep
fixed boot selectors, trial tickets and alternating signed-package receipts
outside the mounted trees. Store package contents only on ext4. Protect
separate account, Browser and system paths with UID, generation and link
checks. Large copies commit in chunks under private temporary names before
exclusive rename, limiting memory and journal use.

The Live default is RAM. USB persistence requires a menu selection, an
unambiguous provisioned volume and a working storage barrier; disconnection
invalidates cached access. Never infer write permission from ext4 magic.
The mount records its backing medium so the Settings page can distinguish
temporary storage from an active USB profile after selection or fallback.
Live, Try and the standalone File Manager and Terminal harnesses share one
sparse RAM adapter. The hosted harnesses can also use an explicitly supplied
private profile. Neither harness probes local disks.

The offline repair tool publishes a new checked regular file. The temporary
converter runs from a separate historical checkout, retains a verified
backup and refuses nonempty package stores and update enrollment. Those
inputs need dedicated preservation of trusted roots and replay floors.
The host can enroll a disk before writing its first receipt. Check the
original image's adjacent `.updates` path before copying and check all
paths again before publishing the new disk. Bind the one-time conversion
to the SHA-256 of the tested installer payload.
The historical decisions below describe earlier milestones.

## Bibata desktop and setup pointer

Use the single GPLv3 Bibata Modern Classic arrow, including its SVG and
license in the source bundle. Rasterize offline for the existing clipped
RGBA compositor. Neither an SVG renderer nor Xcursor is needed in Voryael.

## Core Technology Choices

### Pulsar: process descriptors and interface ownership

[DONE] Keep the existing native descriptor numbers and grant checks.
Grow process tables with fallible reservations and reserve a slot before
creating files or opening streams. Keep the compatibility descriptor
namespace separate. Preserve the eight-bit readiness masks in call 61;
call 130 captures a vector of interests, with one result field per record.
An interrupted thread drops its owned vector. A watched close invalidates
the wait before a different connection can take the same number.

`smoltcp` 0.12.0 grows owned `SocketSet` and DNS query vectors using
infallible pushes. Reserve storage up front, enforce admission separately,
and allocate the 32 KiB receive and 16 KiB transmit buffers on connect.
Rebuilding a live set changes per-socket neighbor backoff. Preserve it and
move only a pending closed socket when routing changes before SYN.
The underlying DNS query index is reusable and cancellation consumes it.
Keep the index inside a per-interface resolver, bind a monotonic sequence
to every request and cancel outstanding queries before resetting servers.
Reserve two independent kernel clients so applications cannot starve the
legacy stream or console. No new transport dependency or ABI version.

### Pulsar networking: RustOS transport, Voryael socket ownership

[PARTIAL] Port [RustOS 13da151](LICENSES/RustOS.md) `wlan`, Gen3
transport and MVM command builders. Adapt its VirtIO-Net, Intel Ethernet
initialization and interface management to the existing native PCI and
smoltcp 0.12 paths. Keep one network stack and the existing process ABI.
Bound work per service cycle; firmware waits have independent TSC deadlines.
DMA now uses page-owned physical runs. The dynamic heap supersedes the
earlier 160 MiB installed arena for the compositor, login KDF and signed
review. Embedding the runtimes exceeds the old
16 MiB review image; use [24 MiB when needed](docs/updater.md#on-disk-and-wire-formats).

Pin API 72 and the matching PNVM to the supported layouts. Firmware
redistribution follows Intel's separate unchanged-binary terms. The earlier
boot-module probes are diagnostics. Never infer permission to transmit
from PCI IDs or the presence of firmware. Reject unknown RF combinations,
invalid firmware replies and channels without validated regulatory data.
Treat binary MCC zero as world domain `00` without synthesizing channels.
Without an indoor location source or AFC service, restrict 6 GHz joins to
validated very-low-power (VLP) APs on VLP-client channels, using SAE
hash-to-element and mandatory protected management frames.
Select SoC stabilization and latency-tolerance reporting (LTR) from the
PCI platform independently of RF identity. Require the v2 configuration
command and use only antenna chains supported by both firmware and NVM.
Intel split A-MSDUs start at index one. Allow a shared packet number only
for consecutive indices in the same sequence, key and TID up to LAST.
Keep robust management and non-QoS data replay state independent.
QEMU Ethernet and station protocol tests cannot qualify an AX211.

Keep profile operations in setup and authenticated desktop code. Use
RustCrypto XChaCha20-Poly1305 with fresh random nonces and distinct Argon2id
derivations. The transfer passphrase allows an offline, optional handoff
before a user account exists. Import and reseal only for the first user;
publication removes the pending envelope. This does not encrypt the volume
or guarantee erasure of old journal blocks. The combined GPLv3 kernel ships
with corresponding source, dependency archives and notices. See the
[license and modification ledger](LICENSES/RustOS.md).

Use the portable RustCrypto backends for `x86_64-unknown-none`. This
target disables SIMD, and LLVM failed to generate code for some of the
runtime-dispatched implementations. Set the target-specific flags in
`.cargo/config.toml` and the SHA-1/SHA-2 0.10 `force-soft` features in
`drivers/network/wlan/Cargo.toml`. The Limine release link uses the
existing kernel Makefile. Include the target configuration in the
corresponding source archive so both builds are reproducible.

### Pulsar dock: native port with bounded state

Port the [MIT Noctalia dock logic](LICENSES/desktop-review.md#pulsar-native-dock)
to the existing Rust compositor. Use the launcher catalog rather than
desktop-file matching. Each capture owns an application ID, not an array
offset that can change under the pointer. The eight window slots fit a
bitset; the synchronous app broker supplies only its actual displayed job.
Explorer is multi-instance; independent windows require independently owned
state. Terminal tabs, Disks, and modal foreground programs retain their own
lifetimes. Do not synthesize task windows for them.

Use integer neighboring magnification, rest-position drag boundaries and
hover latching. Adapt quality during expensive animations, then resolve the
requested material at rest. Keep composition in software and submit damaged
pixels to existing display backends. Only a client with a committed surface
can supply a live thumbnail. Avoid screen crops and persistent thumbnail
storage. Keep additional local policy out of theme files via ZP9.

### Advanced Afterglow: resolve colors and materials inside Voryael UI

Keep the freestanding Rust compositor and its existing input, scene and
damage paths. The [upstream review](LICENSES/desktop-review.md) identified
useful navigation, grouping, and control-state patterns. A second window
system would duplicate focus, input and rendering. A framebuffer-wide
filter would also recolor web content and user images. Resolve a palette on
preference changes and pass semantic colors to chrome instead. Use bounded
material caches; use only the wallpaper for terminal transparency. Lock
repaints a fresh background, independent of the last client frame.

Keep the four shell grids and scrollback buffers off the task stack.
The existing shell switches prompts only between commands. This preserves
input history without introducing concurrent execution or a new process ABI.
Theme files exchange visual choices, while local policy, extra placements,
bindings and display modes stay in the profile.

On the supported extended desktop, use the wider logical head for shared
horizontal controls (left on ties). Centering across the entire strip
could cut the clock and menus at the seam. Keep one continuous coordinate
space for dragging and intersect the reserved work area with the destination
head for snapping. Fullscreen remains exclusive, including pointer routing.

### Compile the installer views; replace the Linux controllers

For Eclipse, compile Archinstall-ZFS Slint sources into the installer kernel
using Slint's GPLv3 option and software renderer. Keep Slint state on the BSP.
Only the existing native storage controller can write an installation target;
events during a scan/copy/readback update the view or cancel before account
publication. This keeps the installed shell, login, package subsystem and
desktop independent of Slint. [Source revisions and limits](docs/eclipse-installer.md).

### Install apps with the system; execute them in private address spaces

Bundle system app bytes with the installed kernel so authentication, signed
system updates and system-only rollback work on existing disk layouts. Keep
optional external executables in signed regular-file packages. Removing a
system app changes its launch selection in the existing alternating receipts;
it never runs package hooks or extracts into a profile. No change to boot
module ordering, version, hardware target or installer desktop is necessary.

### Gate radio availability on the data path

The host's AX211 PCI/subsystem pair selects the first bring-up target.
Recognizing that pair or parsing its runtime and PNVM cannot register a
smoltcp interface. Neither file intake nor a WPA2 key-exchange test proves
that a radio installed keys or can pass traffic. In Pulsar, register the
experimental station after firmware and regulatory initialization. Require
a successful association session start, then association and any required
key installation before signaling carrier. Ethernet remains the verified
VM path. USB HCI version and
advertising reports are likewise separate from pairing and profile support.
See the [wireless stage ledger](docs/overhaul-progress.md#stage-wireless-and-bluetooth).

### Setup and login use separate kernel builds

A runtime window or an editable menu flag cannot establish installer or
login isolation. Use separate entry paths and keep the interactive Live
kernel as a developer fallback. Limit the first install layout to a
fully verified blank disk of a known size. Store the credential verifier
outside all user mounts and publish it last. Each UID owns one bounded ext4
volume; desktop callers keep their paths without sharing another
user's profile. An interrupted install is never silently resumed on a
possibly unrelated target.

### Rebirth hardware: keep writes on a fixed boot target

The kernel mounts existing volumes only. ATA remains the default so a new PCI
device cannot silently become the system disk; NVMe requires both a PCI
function and a namespace. A failed selection or uncertain completion must
not trigger a retry on another disk. The host can explicitly format a new
fixture file through the native ext4 formatter. The original mounted-volume
manifest writer was retired with the old installer in Eclipse. USB optical media
provide a separate read-only source. See the [driver audit and QEMU
results](docs/overhaul-progress.md#stage-xhci-and-nvme).

### Pulsar kernel: make entry ownership local before moving work

The original BSP-only constraint below described the initial Rebirth stage.
Use a private GDT/TSS, IDT, GS save area and RSP0 stack per CPU. Keep
the kernel GS base out of user mode via SWAPGS and disable FSGSBASE.
Standard XSAVE for x87/SSE and optionally YMM needs at most 832 bytes;
require matching component layouts before moving contexts. Use FXSAVE
on older CPUs. Do not copy a live kernel stack or transfer a lock guard.
Keep the BSP as the single device and account broker. Boot interrupt
destinations before drivers, including setup. Serialize the CF8/CFC pair
and bound critical sections rather than serializing all PCI callbacks.

### Pulsar kernel: transfer stopped contexts, not live borrows

Use FIFO tickets and pin the CPU before taking a ticket. Mask local IRQs
before any lock shared with its handler. On a service dispatch borrow one
address space per CPU exclusively; join before changing grants, dropping
frames or copying a message. Re-entry reloads CR3 with global pages off.
Do not recover from a missing remote acknowledgement by freeing memory.
Move only owned contexts, not Browser's stream callbacks or desktop objects.
Scheduling requests use a common bounded virtual-service scale. Charge
residency on the queue owner's clock, excluding paused native brokers;
never subtract samples from different CPUs. Cap one charge at four
requests, bound sleeper credit and rotate equally eligible deadlines.
Independent foreground roots can run in waves up to the CPU limit. Separate
register owners and per-CPU queues allow parallel threads on one root.
Capture CR2 on the CPU that took the fault and join all loans before a
broker changes the address space.

Use counted 4 KiB frames for service COW and a separate immutable zero page
for v1 lazy mappings. Preserve the linear supervisor alias for checked
ABI copies without reserving 512 MiB of contiguous RAM. Back it with
reclaimable 64 KiB runs, reserve before publication and flush before
reuse. Size the buddy trees from validated usable ranges, accounting for
metadata and holes. This trades more expensive first touches for cheaper
reservations and better behavior under memory pressure. Use
fallible, bounded queues and defer copying asynchronous results until the
requesting process supplies a valid destination. Preserve ext4's existing
barrier and account authority; never inherit a device or file grant on fork.

### Pulsar kernel: process trees, page tables and desktop progress

Schedule a native process tree with a service clock per root **per CPU**.
One uncontested pinned thread must not consume the process's share on
another CPU. Use the existing thread queues and retain the joined broker
boundary for shared-word waits and messages. Give each child a private
root, entry state and mailbox. Allow inheritance of private bytes by COW
and explicitly granted shared memory only. Restrict fork to a sole main
thread so no vanished worker can leave an orphaned thread lock or TLS block.

The initial 512 MiB window used 516 hardware table pages even for a tiny
program. Allocate a pair of leaves per occupied 2 MiB region. The previous
8-bit frame counter and one shared PDPT also limited simultaneous forks.
Use checked 16-bit counts and grow directories on demand, skipping occupied
high-half slots. Exclude unrelated directories from new user roots so the
last owner can release one safely. Keep all process admission and physical
allocation failures fallible.

Retain the installed desktop's foreground owner across broker calls. Bound
each turn and park keyboard operations so the compositor and Browser can
continue. Never expose the internal pending markers in a user register.
Give lock and cancel priority over queued input, and release descendants,
selected documents and modal surfaces before entering authentication.
Copy each full foreground frame into fallibly allocated broker memory
before publication. Assign it to the process ID and let the existing
compositor present the latest complete copy on its refresh deadline.
Comparing RGBA rows keeps the application ABI unchanged and avoids a
desktop repaint for each keystroke. A child can dismiss only its own image.

### Pulsar kernel: file identity and device input

Separate a cached lookup token from the identity of a file. A long-lived
broker records the mount incarnation, inode and generation, then repeats
the authorized lookup in the transaction that uses it. This keeps an open
descriptor valid through cache turnover without giving a reused pathname
authority over the replacement. Editors additionally compare previous bytes;
redirection checks the parent and object selected at launch. Creation
requires absence and uses the exclusive create operation.

For xHCI keyboards and mice, queue up to 16 disjoint receive buffers in
the endpoint's existing DMA page. With one outstanding transfer a delayed
storage transaction could lose a release and cause autorepeat. Match by TRB,
never rearm a detaching slot, and keep the total below half the event ring
for eight input slots. Leave hub and Bluetooth transfers single-buffered.

### Pulsar kernel: bounded handoffs and checks on short copies

Batch flexible placements by eight completed AP loans. Preserve masks
and re-evaluate availability on every wave. Release the old request
before a short poll. The BSP publishes the next job before testing the
polling flag, and the AP clears that flag before a final queue read.
Sequential consistency on those four operations prevents both sides
from missing the transition to sleep. Stop a local one-shot by writing
zero to its initial count. Only the two preemptible kernel worker lanes
use periodic mode. See the [measurements](docs/overhaul-progress.md#short-cpu-handoffs-and-sustained-allocation).

Keep syscall return checks and full SIMD/FS preservation. FMASK clears
AC on SYSCALL; a hardware gate uses the saved user RFLAGS to decide
whether AC needs clearing. For one or two runnable entities the weighted
mean admits the smaller service, or both at equality. Compare deadlines
and rotate ties in the latter case. For a synchronous user copy, bypass
page preparation only when a single resident user leaf already has the
requested permissions and private or explicitly shared backing. Validate
both fragments of a wrapped pipe destination before consuming any bytes.

### Pulsar kernel: file views and optional anonymous paging

Keep application file snapshots bounded by the existing profile grant.
Copy on write and compare the granted range again before journaled sync.
Avoid filesystem entry from the exception stack. Clean eviction uses
nonblocking mount and cache locks, preserves pinned recovery data and
invalidates in-flight cache fills.

Only an explicit `swap-pages` limit can enable paging on an installed
or developer account volume. Use opaque mount-local leases outside the
application namespace. Refuse temporary and USB profiles. Reuse the locked
RustCrypto `chacha20poly1305` 0.10.1 library without default features;
its `no_std` in-place API works with preallocated buffers and zeroizes
the cipher key on drop. The [MIT notice](LICENSES/RustCrypto-ChaCha20Poly1305.txt)
records attribution. Use a fresh hardware-generated key per address space,
monotonic nonces and off-disk tags bound to page and slot. Leave a failed
eviction resident. Never adopt or unlink an unknown inode after a crash.
This can leave encrypted files occupying space until offline maintenance.

### Pulsar kernel: distribute whole buddy zones across frame banks

The 32-vCPU stress workload hit the worker-join timeout. A controlled
reproduction showed up to 31 pending frame tickets with the allocation
count still advancing. One descheduled ticket owner delayed every CPU.
Keep FIFO ordering within a bank, and keep the original fatal timeout:
the BSP cannot safely reclaim unacknowledged mappings or borrowed jobs.

Partition the metadata once, at whole-zone boundaries, before starting
APs. Prefer the bank matching the logical slot, without reserving any
RAM for a particular CPU. Try every bank on a miss, one lock at a time.
The physical token identifies the bank even when the last reference is
dropped elsewhere. Use an atomic free-page count to arbitrate competing
extent claims without a second lock. A DMA ceiling miss must never
suppress a subsequent unrestricted allocation. See the [reproduction
and regression check](docs/overhaul-progress.md#frame-allocator-contention).

### Pulsar kernel: limit remapping to qualified device paths

Keep PCI records sorted by bus/device/function and reuse discovery only
during boot. Review of `virtio-drivers` PCI bus handling informed the
separation of discovery and per-function ownership. No new driver
dependency is required. Reserve a whole BAR's physical decoder even when
mapping one page. Drivers hold copyable register views: never recycle
their virtual addresses. Prepare additional leaf tables before publication.

Use built-in driver ownership with inventory snapshots, not callbacks
under a registry lock. Enable legacy VT-d only with a covered emulated
Q35 bus, a single usable segment-zero unit and supported DMA paths.
Issue identity IOVAs per requester and page, flush non-coherent table
updates and synchronously invalidate before reuse. An unsupported or
firmware-owned topology cannot be assumed safe to take over. For AMD-Vi,
require a matching segment-zero IVHD pair with direct root-bus requester
entries and matching PCI and MMIO capabilities. Unassigned device entries
deny DMA. Use a completion-store cookie after each invalidate-all command.
Keep the table and ring frames outside every device domain. With either
remapper active, VirtIO-Net must negotiate `ACCESS_PLATFORM` before
enabling DMA. Tests read the actual guest tables from QMP.

Read VT-d CAP.ND and keep domain zero reserved. A configuration with
65,536 IDs previously stopped at 15 requesters. Use fallible per-requester
table storage, publish child paths after preflight, and unlink empty
branches before flushing. On the final release, deny the requester and
wait for both context and translation invalidation before recycling its
ID. Check VT-d's actual invalidation granularity. AMD-Vi uses `V=1,TV=0`
for a retired requester because zero can allow pass-through.

NVMe can issue two reads on different PRP pairs. Match by CID, retain DMA
on uncertain completion, and serialize writes and flushes. Preserve journal
order instead of treating command submission as a durability boundary.
Guard cache fills against a newer generation while I/O was in progress.

### Pulsar: ownership across CPU and I/O boundaries

Share native scheduling between the two executable personalities, with
independent syscall and grant policies. Lend register files and a CPU-local
queue for a bounded dispatch. A mapping change, signal delivery or broker
copy requires all peers to have joined on kernel CR3. The BSP can take the
exclusive path when it is the only participant. Each issuer of a shared
kernel invalidation owns its range through the last acknowledgement.
Pending issuer bitmaps handle coalesced APIC messages.

Use an owned request and an exact mount lease for AP filesystem work.
Keep AP1 eligible for shootdowns while reserved for an I/O transaction.
File tickets retain write inputs or completed read data. Cancellation
before claim is safe; the journal decides durability after claim. Never
retain a user slice across a dispatch. Socket progress shares the same
collection interface and stays serialized with descriptor operations.

### Pulsar: memory demand and layout

Use a 4 MiB bootstrap heap, direct-map small arenas and a guarded virtual
heap. New display modes allocate their three surfaces before programming
the display. DMA buffers own page-aligned physical claims. An isolated
anonymous store needs one page; full sequential runs can still use one
64 KiB claim. Partial discard may demote the claim under its issuing bank
lock. Every descendant of the old block must be marked allocated before
returning any of its leaves. This preserves neighbouring physical addresses.
The Redox frame allocator was reviewed for split and ownership conventions;
Voryael retains its own buddy metadata and native aliases.

Link the high-half kernel as self-contained `ET_DYN` with relative relocations
only. Verify runtime bases and permissions in QEMU: a trial link with `-pie`
still produced `ET_EXEC` at the high address. Preserve legacy executable
updates and applications. Loader randomness can diversify placement, while
account creation and sensitive random-byte calls require CPU entropy.

### Pulsar kernel: verify live mappings and preserve the clock ABI

ELF permissions alone left writable direct aliases and low mappings in
the Limine handoff. Keep the handoff root for AP startup and use a
private four-level root with non-executable direct aliases, read-only
text/rodata aliases and no low identity map. Inspect guest page tables
through QMP. Use validated supervisor copies with WP and feature-gated
SMEP/SMAP. Gate scalar fast returns by personality and CPU, not call
number alone.

Reserve the direct-load stack in the PVH image and put the test fault
above the identity map. A fixed stack at 4 MiB and a probe in the 6–8 MiB
leaf both overlapped the growing executable. Removing a live leaf before
installing the IDT reset the VM. Test the direct entry independently of
Limine and require the fault, readback, prompt and scheduler statistics.

PIT mode 3 delivered about 200 ticks/s under the tested IOAPIC. Use
mode 2 for the public 100 Hz tick and select the monotonic source
independently. Mask idle AP timers. The BSP still wakes for input,
deadlines and service work. Expose firmware design and nominal values
separately from live thermal margin.

### Pulsar kernel: keep failure reporting independent of ordinary locks

Bound UART waits and pin each short BSP console record across preemption.
Bulk output releases its pin between chunks. This keeps the heartbeat
from splitting `kstats` without turning off timer IRQs. The fatal path
uses a separate writer, numeric breadcrumbs and kernel-only stack frames;
it never formats user data or calls the allocator, filesystem or driver
queues. Optional VM retention uses a pre-provisioned two-slot journal.
CRC and a final marker distinguish interrupted writes; they provide no
authentication or guarantee of host power-loss durability.

Use `virtio-scsi-pci` plus `scsi-cd` for the KVM/OVMF optical tests.
Comparisons isolated intermittent ATAPI delays before kernel entry.
Keep BIOS ATAPI, xHCI optical and native disk tests independent of the
firmware transport. See the [measurements](docs/overhaul-progress.md#pulsar-kernel-checkpoints).

### Pulsar kernel: select ATA write width from the host controller

The installed ext4 overwrite test exposed a regression with `rep outsw`.
Keeping the same command, 512-byte data phase, readiness checks and
barriers, replacing only the transfer with individual `outw` instructions
reduced the median by 19 ms on this KVM host. Reads still use `rep insw`.

Default to 16-bit writes. Pack pairs of words into `outl` only for an
unambiguous virtual PIIX3 primary channel with both PCI I/O and channel
decode enabled. Select once during boot. A shell `pci` rescan cannot
change the width or reprobe the crash journal. Do not infer the host port
width from the drive, change controller timings or replay a failed write.
The [QEMU IDE data port](https://github.com/qemu/qemu/blob/v11.1.0/hw/ide/core.c)
and [PIIX capability distinctions](https://github.com/torvalds/linux/blob/v6.14/drivers/ata/ata_piix.c)
were implementation references. No third-party code was incorporated.
See the [installed I/O comparison](docs/overhaul-progress.md#installed-ext4-transactions).

### Pulsar kernel: select one visible console at boot

QEMU tracing of a warm `cat` showed more than 15,000 accesses to the
legacy text aperture even though the desktop owned the display. Keep
COM1 as the boot log and select VGA text only in the absence of a
linear framebuffer. Cache that decision on the BSP before the first
clear. Do not query the framebuffer lock from a diagnostic writer.
Keep recovery output on its own renderer and raw serial-only diagnostics
out of Terminal. The shell retrieves an owned file preview and releases
the mount table before sanitizing or printing it. Verify the graphical
result against `echo`, and read back actual VGA cells on direct PVH.

### Rebirth core (historical): keep the v1 trap stack and user contexts on the BSP

The existing syscall return path has one TSS/RSP0 and one saved kernel
stack. Letting those contexts migrate would invalidate the desktop broker
and Servo's TLS and FX save/restore assumptions. Secondary CPUs therefore
schedule guarded kernel workers; paired CPL3 services get distinct page
tables and take PIT or syscall turns on the BSP. Prefer Limine MP startup
to a new real-mode trampoline. Keep panic output allocation-free and
symbolize against the linked ELF offline. The
[core-stage ledger](docs/overhaul-progress.md#stage-core-architecture)
records the upstream revisions, alternatives and tested limits.

### Decision 1: Rust as Primary Language
- **Status**: Implemented 
- **Rationale**: Rust provides memory safety without garbage collection, excellent performance for system programming, and strong tooling support for building reliable operating systems.
- **Alternatives Considered**: C/C++ (too error-prone), Go (garbage collection overhead)
- **Implementation**: All kernel components written in Rust
- **Status**: Active

### Decision 2: Monolithic Kernel Architecture  
- **Status**: Implemented
- **Rationale**: Simpler design for initial development, better performance due to reduced context switching and communication overhead.
- **Alternatives Considered**: Microkernel (more complex, potential performance issues)
- **Implementation**: Single kernel binary with all core services
- **Status**: Active

### Decision 3: Limine Bootloader Selection
- **Status**: Implemented  
- **Rationale**: Limine is actively maintained, well-documented, supports UEFI booting, and has a clean API for bootloader configuration.
- **Alternatives Considered**: GRUB (more complex setup), rEFInd (less community support)
- **Implementation**: Using Limine as the primary bootloader
- **Status**: Active

### Decision 4: x86_64 Architecture Target
- **Status**: Implemented
- **Rationale**: Modern hardware compatibility, good performance characteristics, wide developer tooling support.
- **Alternatives Considered**: ARM64 (limited desktop availability), i386 (deprecated)
- **Implementation**: All code compiled for x86_64 target
- **Status**: Active

## Filesystem Design Choices

### Pulsar: gate native ext4 behind independent recovery evidence

[DONE] Adapt the MIT `rust-fs-ext4` driver at `caf015b339a697936289c0b35eff540ea0c76a9b`
in one `no_std` workspace crate. Use its standard ext4 metadata and JBD2
encoding with native I/O, locks, CRC32C and runtime callbacks. Require an
internal checksummed log and immediate checkpointing rather than direct
home writes. Keep read-only inspection separate from exclusive recovery.
Constrain account mounts by GPT bounds, expected UUID, trusted identity
and verified inode ownership. Keep boot updates and package rollback
separate from filesystem replay. Use the existing 192 MiB geometry, rebuild
the test ESP at 141 MiB and place the 16 MiB system partition in GPT 6.
Keep root-owned credentials and package sets off the user volumes. Retain
dual receipt sectors so an interrupted inactive-bank write cannot select
itself. Refuse migration of enrolled or populated stores until the transfer
can preserve their trust and replay state. Retain the source image, verified
backup and matching historical boot media for rollback. See the
[source comparison and gates](docs/filesystem-overhaul-progress.md).

The Pulsar installer ISO pairs `installer-media` with `installed-system`.
The separate `ext4-probe` mount is for testing only. Keep ISO9660 and the FAT32
ESP for boot compatibility. Ship zeroed ext4 slots so setup generates
independent filesystem identities on each confirmed install. Physical
power-loss testing is still required before production deployment.

### Pulsar: Chromium OOBE on the native framebuffer (2026-12-20)

Reviewed Chromium `109d80b848a8da0275b1a4d8fad79452007c76cc`
(`chrome/browser/resources/chromeos/login`, `docs/login/oobe.md`) and
platform2 `6a1b89b982c5a18a11775ebfd599992ac3fa0204` (`installer`).
The Chromium BSD terms allow adaptation and redistribution alongside GPLv3
Slint with the notices retained. Source snapshots are under `target/oobe/upstream`.
Before replacing the previous wizard, the following boundaries were chosen:

| Upstream | Decision and reason |
|---|---|
| Welcome, Network, OsInstall, LocalPasswordSetup, ThemeSelection | Compile the pinned HTML/TS subset offline. Preserve `for-step`, `initializeLoginScreen`, button handlers, `setUIStep`, `userActed`, localization keys and loading states. No guest JS parser. |
| DisplayManager, MultiStepMixin, LoginScreenMixin | Port hide/show, event dispatch, step lookup, focus and reset to a single native window. Chromium WebUI bindings, Polymer, Mojo and the privileged `chrome.send` bridge do not exist on bare metal. The current Browser is a post-login client and cannot provide Ash or WebUI. |
| Adaptive/loading dialogs, buttons, i18n, accessibility, transitions | Translate slots, orientation sizing, focus rings, language bindings and motion to Slint software rendering. Replace Lottie, Google art/fonts, ChromeVox, webviews and online catalogs with local assets, native controls and bounded plain text. |
| NetworkSelectLogin, password and theme services | Replace CrosNetworkConfig, Gaia tokens and Ash PrefService with native driver status, Argon2id and Voryael preferences. Never dispatch unsupported enterprise, telemetry or Quick Start actions. |
| platform2 chromeos-install / postinst | Retain partition, copy, verify and publish phases. Its Rust CLI uses nix, subprocesses, Linux devices, cgpt, vboot and ChromeOS partition slots. Those are incompatible with Limine and the native ext4 layout. Keep native GPT, FAT32 image, JBD2, device barriers and readback. |

### Pulsar: SATA path for the native installer

Reviewed Redox `drivers/storage/ahcid` (Cargo.toml and src/main.rs, 2026-12-20).
Its daemon uses Redox syscalls, pcid, event queues and DiskScheme. No code
import. Use the existing Voryael PCI BAR and DMA page APIs for a bounded
AHCI 1.3.1 polling path, restricted to an Intel ICH9 AHCI function and
port zero. Identify, 512-byte logical sectors, LBA48 DMA and FLUSH CACHE EXT
are required. Never redirect a failed installed route to another disk.

### Pulsar: deployment and enrollment have separate commit points

The installer owns one offline, SHA-256-bound template. Blank-check and
flush before writing a retry marker. A retry rechecks the full device,
including expanded gaps, and permits only zeroes or the same routed payload.
Remove retry authority before formatting: a partially formatted filesystem
cannot be distinguished safely from newly added user data by a copy check.
The installed kernel alone exchanges the pending account file for real
credentials. An independent intent bridges JBD2 and the raw root locator;
recovery can publish the prepared result but cannot grant a session.
Use fixed-width disk selectors in both Limine entries. Offline QEMU trials
reconstruct the controller from a bounded ESP copy, never arbitrary arguments
from the boot menu. See [wire formats](INTERFACES.md).

### Pulsar: bound system updates by review media capacity

The installed kernel with the shared first-run renderer is about 15 MB.
The old 8 MiB system limit rejected a real signed test candidate. Use the
existing 32,768-sector medium minus sector zero for the complete signed
bundle in the signer, downloader, host verifier and guest. Package sets
remain bounded by their separate 480 KiB banks. No change to signed
fields, replay policy, ticket location or on-disk layout is required.

### Pulsar: expand installed ext4 storage without expanding the ISO

Use the 192 MiB image as a template and support blank ATA targets through
50 GiB. Keep the BIOS area and transaction sectors fixed. Shift the 141 MiB
ESP and 16 MiB system partition together, preserving their internal offsets.
Use whole MiB for the profile expansion, keeping the minimum second slot
blank on single-account systems. The installer and login broker share the
checked layout. The updater independently derives it and streams partition
fingerprints. Keep the namespace audit at 8,192 inodes per volume by
adjusting inode density rather than scaling the kernel heap with disk size.
The installer sector limit and its error message derive from the ext4
audit limit. At 50 GiB the block ownership map is at most 1,600 KiB.
Up to 400 groups fit seven descriptor blocks per table and need at least
one inode-table block (16 inodes) per group. The largest installed profile
has 399 groups and 6,384 inodes. This stays within LBA28 and preserves
the existing per-file limits and layout of previously installed disks.

### Rebirth storage: retain v5 and defer persistent snapshots

[DONE] Superseded for primary storage by the v0.7.1 decision above. The
following rationale records the pre-ext4 snapshot decision.

V5 already stages metadata and can publish replacement extents transactionally.
A write-through cache and an additional journal CRC fit the existing format.
Persistent snapshots would need versioned roots, durable ownership for shared
extents, space reservation and safe reclamation across generations. An older
v5 allocator could reuse blocks still referenced by a snapshot. RedoxFS's
rotating headers belong to a different format and do not resolve that issue.
Do not expose snapshot/restore, silently convert media or change the magic.
A future incompatible format needs explicit opt-in, an independently verified
offline backup, a separate destination and a tested route back to the original.

### Decision 5: Custom Voryael FS Development
- **Status**: [DONE] Historical implementation retired in v0.7.1. The
  original aim was direct control over layout, performance and integrity.
  The native ext4 driver now owns these responsibilities.

### Decision 6: FAT32 support for firmware and interchange
- **Status**: [DONE] FAT32 ESP and bounded external adapter.
- **Rationale**: Compatibility for boot media and user data interchange.
- **Implementation**: Keep trusted ESP updates separate from the
  provisioned external redo area. System and profile mounts require ext4.

## Graphics Architecture Decisions

### Decision 7: Framebuffer First Approach 
- **Status**: Planned  
- **Rationale**: Start with basic graphics capabilities before implementing advanced features like Vulkan.
- **Alternatives Considered**: Direct GPU access (complexity, hardware dependency)
- **Implementation**: Basic framebuffer implementation initially
- **Status**: Future development

### Decision 8: Vulkan Support as Long-term Goal
- **Status**: Planned
- **Rationale**: Modern graphics API with good performance and cross-platform support.
- **Alternatives Considered**: OpenGL (deprecated features, older approach)  
- **Implementation**: Vulkan driver planned for later phases
- **Status**: Future development

## Security and Isolation Design

### Decision 9: Single User Account Initially 
- **Status**: Implemented
- **Rationale**: Simplified initial implementation focused on core functionality before complex security model.
- **Alternatives Considered**: Multi-user support (complexity, time investment)
- **Implementation**: Basic single user account with password login
- **Status**: Active

### Decision 10: Simple Permission Model  
- **Status**: Planned
- **Rationale**: Start simple and expand security features incrementally.
- **Alternatives Considered**: Complex ACL systems (overkill for early development)
- **Implementation**: Basic permissions model planned
- **Status**: Future development

## Development Process Decisions  

### Decision 11: Git Monorepo Structure  
- **Status**: Implemented
- **Rationale**: Simplified dependency management, easier version control across components.
- **Alternatives Considered**: Separate repositories (complex coordination)
- **Implementation**: Single repository with clearly separated directories
- **Status**: Active

### Decision 12: QEMU Testing Environment 
- **Status**: Implemented
- **Rationale**: Safe testing environment that doesn't risk host systems or require physical hardware.
- **Alternatives Considered**: Physical testing (limited, risky)
- **Implementation**: Development and automated tests in QEMU
- **Status**: Active

## Component Interactions

### Decision 13: Clear Interface Contracts 
- **Status**: Implemented  
- **Rationale**: Ensures modularity and maintainability.
- **Alternatives Considered**: Tight coupling (hard to maintain, debug)
- **Implementation**: Defined interfaces in INTERFACES.md
- **Status**: Active

## Testing Strategy

### Decision 14: Automated Test Suite 
- **Status**: Planned  
- **Rationale**: Ensures code quality and prevents regressions.
- **Alternatives Considered**: Manual testing (inconsistent, time-consuming)
- **Implementation**: Unit tests for core components
- **Status**: Future development

## Documentation Approach

### Decision 15: Comprehensive Documentation 
- **Status**: Implemented  
- **Rationale**: Critical for system maintainability and developer onboarding.
- **Alternatives Considered**: Minimal documentation (difficult to maintain)
- **Implementation**: Document all interfaces, decisions, and processes
- **Status**: Active

## Future Expansion Planning

### Decision 16: Linux Compatibility Layer Design 
- **Status**: Planned
- **Rationale**: Preparing architecture for future compatibility with existing software.
- **Alternatives Considered**: Direct Windows compatibility (complex)
- **Implementation**: System call translation layer planned
- **Status**: Future development

## Review and Update Process

### Decision 17: Regular Decision Review 
- **Status**: Active
- **Rationale**: Ensures decisions remain valid as the project evolves.
- **Alternatives Considered**: Static decision making (rigid)
- **Implementation**: Periodic review of all major design decisions

### Decision 18: Validate the v5 directory tree at mount
- **Status**: Historical Aurora implementation, retired in v0.7.1. Current
  checks use ext4 link counts and the [namespace audit](docs/filesystem-overhaul-progress.md#journal-cache-and-recovery).
- **Decision**: Replay committed transactions first, then check block
  ownership and walk the directory tree before exposing the writable volume.
  Every live non-root inode must be reachable by exactly one entry; v5 does
  not implement hard links. A failed check leaves the volume unmounted.
- **Rationale**: The 64-inode limit makes the walk bounded. Guessing which
  name to keep or which blocks to free could discard recoverable user data.
  This needed neither an on-disk format change nor an automatic repair step.

### Decision 19: Retain the software scene and share pixel-space UI components
- **Status**: Implemented in Nebula.
- **Decision**: Keep the native compositor and its existing three RAM surfaces.
  Compose wallpaper and windows without the pointer, presenting changed spans
  for scene updates and just the old/new cursor rectangles for passive motion.
  Keep the presented image cursor-inclusive for F10 captures. Mode changes and
  display flips invalidate the full presentation.
- **Rationale**: Aurora's 1280×800 pointer benchmark spent most of a vCPU moving
  only a cursor. The retained-scene path avoids a full desktop traversal there.
  Shared integer drawing and motion in `voryael_ui` need no GPU, scheduler change,
   filesystem format change or additional full-size buffer.

### Decision 20: Port Servo at the native userspace boundary
- **Status**: The Live ISO launches the native WebView. QEMU verified
  desktop input, guest HTTP, TLS success and certificate failures, tab
  switching, resize, reopening, saved files and SQLite bookmark/history rows.
- **Decision**: Target the static `zenapp` ABI first. Keep document parsing
  outside the kernel and separate from the Linux ABI experiments. Require
  a native WebView before replacing the working companion or registering
   default handlers. See the [audit and acceptance gates](docs/browser-port.md).
- **C runtime**: Cross-build Picolibc for the guest. Route the mixed-language
  `std::alloc::System` and C allocations through one allocator so Servo's
  memory profiler and native libraries can query either kind of pointer.
- **Fonts and TLS**: Use statically linked LLVM libc++ for Servo's font
  sanitizer and FreeType for WebRender's glyph masks. Keep parsing and
  rasterization in userspace. Use AWS-LC with the guest entropy source and
  a bundled WebPKI trust store. Hyper uses Tokio `TcpStream` and Mio over
  native outbound descriptors. Park on socket interests and a wake counter;
  DNS queries use independently cancellable handles.
- **Graphics**: Use statically linked SWGL rather than a host rendering
  service. Share one context among WebViews in a painter process because
  SWGL keeps the current context and shader state process-wide.
- **Profile and GC memory**: Give SQLite positional access to bounded files
  under a separate `BrowserData` grant, with exclusive handles and rollback
  journals. Give the JS interpreter private, non-executable anonymous pages;
  its protection calls cannot modify code, heap or stack mappings.

### Decision 21: Voryael identity over the existing storage and app ABI

- **Decision**: Brand new builds as Voryael without changing the release
  series, filesystem layout or v1 binary ABI. Prefer the new desktop
  preference path and retain the legacy file for booting old media.
- **Distribution**: Name new artifacts `voryael-*`; preserve previously
  published assets and tags. Use both Limine El Torito entries for new
  Live ISOs.
- **Repository**: Keep the existing origin until separately approved.
  Configuration and the rename checklist are in [the progress ledger](docs/overhaul-progress.md).

### Decision 22: trial a copy of an installed VM; publish packages by bank

Existing single-ESP installations have no spare boot slot. Keep an
unchanged active image throughout a system trial; bind approval to the
candidate and baseline, then replace the stopped image atomically. Save
previous system files separately so recovery preserves newer user data.
Package sets fit in the reserved, initially blank account-partition
extension. Flush the inactive bank before publishing a checksummed commit
receipt. Neither procedure repartitions a user's disk. Host-only signing
and role-specific public delegation keep private keys out of the kernel.

### Decision 23: keep firmware console and native rendering independent of GPU tests

Only claim a secondary modern VirtIO GPU for scanout; keep the boot adapter
available for login, installer and recovery. Preserve the CPU scene on every
backend. A fenced VirGL resource test is a separate capability from desktop
acceleration. Intel plane inspection and the boot-gated offscreen BLT
exercise use one exact device ID; neither enables physical modesetting.

### Decision 24: retain native window ownership during desktop modernization

Keep pure layout, motion, materials and style decoding in Voryael UI. Keep
dispatch in the current compositor until userspace has an isolated graphical
shell protocol. Preview only geometry and public app identity. Use bounded
CPU filtering where no accelerated scene implementation exists. Preserve
both existing installer isolation and the installed login gate.

### Decision 25: Pulsar input, presentation and personalization

Reuse modern PCI capability validation and split queues for one optional
VirtIO multitouch device. Interpret slot/tracking reports in the no_std UI
crate, with no mouse-to-touch inference. Keep credential entry separate.
Use a persistent VirGL texture for optional final blits; keep the CPU scene
authoritative for screenshots, fallback and reproducible pixel comparisons.
Use exact backdrop comparison instead of a hash to prevent stale content.
Cache only three bounded size classes and clear them on lock.

Keep ZP v5/v6 readable. ZP v7 validates all indexed fields and bindings.
Theme and icon exchange uses separate bounded data-only records; complex
asset conversion stays in host tools. Keep existing application ABI and
filesystem versions. Stage and verify ISO copies before replacing aliases,
preserve differing builds by digest and guard published tags.
