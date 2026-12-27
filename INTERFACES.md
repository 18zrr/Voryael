# Voryael Interfaces

## Overview
This document specifies the interfaces between various components of Voryael. These interfaces define contracts, data structures, and protocols that ensure modularity and maintainability.

## Kernel Interface Contracts

The [desktop record contract](docs/desktop-style.md) defines ZP v9
(237 bytes, 196-byte v8 prefix plus 41 local dock bytes), VT2 (79 bytes)
and unchanged seven-tile VI1 icon exchange.
Earlier profile formats and VT1 themes remain readable. Notification
destinations are selected by native source, never parsed from message text.
The dock and Launchpad share stable app IDs. The foreground broker supplies
the ID with a committed modal frame and clears it on dismissal. There is no
new user ABI, external dock daemon or application-controlled window handle.

For the implemented native app entry point, use the
[Voryael x86_64 ABI v1](docs/native-app-abi.md). The conceptual interfaces
below are not the syscall numbers of the `zenapp` dispatcher.

The opt-in [`ipc-pair` service ABI](docs/native-app-abi.md#paired-service-entry-ipc-pair)
uses process-local endpoints and an explicit RO shared-page grant. The
existing desktop and Browser entry points do not grant these capabilities.

Authenticated installed jobs use the [foreground ABI v1](docs/native-app-abi.md#installed-foreground-abi-v1):
process-local stream pipes, an optional terminal, selected documents, RGBA
presentation and endpoint-scoped outbound TCP. Start, Explorer and the
console use the same package and grant checks.

`bg [--paused]` accepts noninteractive pipelines on the installed system
console. [Job control](docs/terminal_manual.md#background-jobs) is scoped
to the current session. A running stage transferred to a worker owns the
only copy of its execution context. Pipe operations, grants, cancellation
and redirection remain with the broker. `wait` can be interrupted without
cancelling the job. A successful suspend retires jobs before authentication.
`peak_loans` counts simultaneous outstanding stage transfers, including
returned results awaiting collection. A lone runnable group publishes
its eligible remote stages before the next collection, even when a timer
tick arrives between submissions. Stages restricted to CPU 0 still
execute synchronously. Completed output is applied in pipeline order.

The installed layout process exchanges complete, zero-padded 640-byte
little-endian `VSC1` packets via calls 7 and 2. `gui/voryael-ui/src/scene.rs`
defines both directions. Each exchange uses the next nonzero sequence,
bounded dimensions and counts, launcher IDs and compact column indices.
The broker verifies padding, order, rectangle relationships and bounds.
On rejection, fault or five unsuccessful slices it retires the client and
uses local layout. The client never receives window handles or pixel buffers.

One pipeline can request one graphical window. Call 79 returns `-13`
until the calling process owns a committed surface. If a nested graphical
call and a raw Terminal request are pending, the visible graphical client
receives the next key. The pending Terminal request remains valid.

Browser call 66 retains the first event after a short buffer, failed copy
or allocation refusal. An accepted download event authorizes a single
call 68 attempt on the original mount and selected Downloads directory.
The window retains up to eight 1 MiB selected snapshots. Paths in the
`/opened/` namespace do not grant directory access. The shared clipboard
accepts up to 4,096 bytes of printable ASCII and LF. An invalid replacement
leaves the previous contents intact.

### Boot storage selection

`block::route::Route` accepts at most one selector. Bus and device use
two hexadecimal digits, function one, device < 32 and function < 8.
The NVMe namespace is decimal 1 through 4294967294 without leading zeroes.
ICH9 AHCI accepts port `/0` only. Invalid or repeated selectors leave
the route closed. Installer confirmation rechecks controller and disk
identity before publishing a selection. Failure never redirects writes.

The [signed update ABI](docs/updater.md#on-disk-and-wire-formats) is separate
from the application ABI. System and package delegations have distinct
roles and independent sequence floors. The installed shell and Settings
share the package transaction entry point; no installer command exposes it.

`installer-media` and `installed-system` are dedicated builds. The installer
accepts `installer`, `installer ax211-fw`, `installer safe ax211-fw` or `installer diagnostics` and does
not mount a default disk. The installed build requires
`installed browser-app zenapp-document` with an optional exact `ax211-fw`
suffix for the two Intel modules, or the exact safe entry
`installed safe browser-app zenapp-document ax211-fw`. Both may append one
`disk=ata`, `disk=nvme@BB:DD.F/1` or `disk=ahci@BB:DD.F/0` (ICH9 port 0).
An explicit unavailable route cannot fall back to ATA. Both require valid
enrollment or the verified first-run state below.
Successful login selects exactly the validated UUID-bound private ext4
partition. The general
developer boot rules below apply to the separately built Live kernel.

`net` and `net list` report the selected route, per-interface MAC, link,
lease count, addresses, gateway, DNS and counters. Interface numbers are
stable for one boot. `net rescan` retries safely stopped Ethernet devices
and requires owner authorization on account systems. `net up|down|dhcp ID`, `net priority ID N` and
`net static ID IP/PREFIX GW DNS` change runtime policy (owner only on an
installed system). `wifi` controls the station through trusted UI prompts;
credentials are never command arguments. Installer Ethernet starts
automatically. Both installer and OOBE support optional Wi-Fi and offline use.
See the [command guide](docs/terminal_manual.md).

Application streams default to eight TCP and eight DNS slots per process. Handles
include a kernel-only interface index. A deferred connect may change route
before SYN, with a 15 s deadline; DNS queries expire after 10 s. Connected
streams do not move between addresses. The ABI remains IPv4, independent
of the NIC's IPv6 link-local address. No raw DMA or radio access is granted.
Native call 61 retains the first eight descriptors and its wake-word mask.
Call 130 samples up to 256 `{u32 fd, u16 interests, u16 occurred}` records.
Read/write interests are 1/2; errors and FIN add 4/8 to results. It
captures inputs once and writes only the results after a full range check.
Close, interruption and remapping cancel parked requests before reuse.
See the [application ABI](docs/native-app-abi.md) for deadlines and errors.

`ble` reports
USB controller state and advertising-report count; `ble scan` requests one
bounded passive scan only when a single controller is ready.

The default Live account uses a 16 MiB ext4 volume in RAM. `persist=usb`
with no `disk=` selects a single marked 512-byte xHCI LUN with a working
barrier. `persist=local` requests a developer image (default ATA master).
QEMU tests can instead explicitly set ATA serial `VORYAEL-EXT4` on the
`QEMU HARDDISK` model. A failed persistence request reports the refusal
and starts a temporary RAM profile.

The marker at LBA 4095 contains `VUSBEXT4` or `VDEVEXT4`, the 16-byte
UUID, LE u64 sector count, LE CRC32 over those 32 bytes and zero padding.
The profile spans LBAs 4096–36863. The marker is a provisioning check,
not an authentication mechanism. Detach revokes USB access until reboot.

`disk=ata` selects it explicitly. `disk=nvme@00:04.0/1`, for example,
selects PCI segment zero, hexadecimal bus `00`, device `04`, function `0`,
decimal namespace `1`. Unknown, duplicate or unavailable selections leave
storage unavailable. The selected namespace must have 512-byte logical
blocks without metadata.
Blank media remain blank. `noxhci` disables xHCI for boot diagnostics.

The ATA driver checks the entire transfer against the identified capacity.
It submits at most 128 sectors per command and uses `READ/WRITE MULTIPLE`
only with a valid, already enabled transfer count. Above the LBA28 range
it requires a valid extended capacity and `FLUSH CACHE EXT` support; high
task-file bytes precede low bytes. The last addressable LBA is `0xffffffff`.
Only a
single enabled primary IDE function may qualify for wider transfers:
PIIX3 (`8086:7010`, bus 0, function 1, compatibility mode, I/O and
primary IDETIM decode enabled) with the CPUID hypervisor bit set.
It receives 128 dword writes per sector. Otherwise the driver issues
256 word writes. Select once at boot. An error never triggers a second
attempt at a different width. Journal barriers keep their original ordering.

An explicit `disk=` plus `volume=fat32-ro|fat32-rw|ntfs-ro|ext4-ro`
selects a whole foreign volume instead of the normal layout. `part=N`
selects a one-based GPT entry. Filesystem paths and flushes are relative
to that bounded device; `rw` for FAT32 requires the private redo trailer.
See [Filesystems](docs/wiki/Filesystems.md) for admission and shell access.

`AccountVolume` is internal to the trusted kernel. Its IDs are opaque and
mount-local. A lookup token can expire as the cache turns over.
`identity(token)` returns a comparable `FileIdentity` (mount, inode,
generation). It conveys no authority. Resolve the path again, compare
identities and recheck permissions under the same backend lock before use.
`contents`, `read_range`, `space` and atomic `create_with_data`
avoid exposing backend structures to apps. Foreground jobs and Browser
retain ABI v1 with additive calls. `DurableDevice::barrier` requires stable completion of all
earlier writes. `FileSystem::unmount` consumes the owner and reports failure.

Only `ext4-probe` builds without accounts accept `volume=ext4-qa`
with one explicit `disk=` and `ext4-uuid=` (32 hexadecimal digits) on a
32 MiB test export. Development ext4 installs accept 393,216 through 4,294,967,296
512-byte sectors. Let `E = floor(sectors / 2048) - 192` in MiB. GPT 3
starts at sector 4096. GPT 4 has 16 MiB plus `floor(E / 2)` MiB if two
accounts exist in automatic mode; GPT 3 has 16 MiB plus the remaining
extra space. Manual mode sets GPT 4 to 16 through 16+E MiB for two users.
The slots are contiguous. GPT 5 is the ESP (69632 + 2048×E, 288768 sectors) and
GPT 6 is the system root (358400 + 2048×E, 32768 sectors). The backup
table and header use the actual last 33 sectors, including on fractional
MiB targets. The original 192 MiB geometry corresponds to `E = 0`.
At LBA 2048 `VROOTEXT` is followed by a 16-byte filesystem UUID, a 32-byte
SHA-256 of `/etc/accounts` and zero padding. The root-owned 512-byte file
has `VACCEXT4` magic and profile UUIDs at 208 and 224, then the system UUID
at 240. A missing second user has an empty second slot.

New media publishes `VINITEXT` with the same locator shape and a root-owned
`VOOBE001` record, zero credential slots and a `SET1` extension at 256.
Bytes 200–207 store Colemak, Spanish, profile count, UTC hour offset +12,
date region, 12-hour flag, accessibility bits and installer link status.
260 is hostname length (≤28), bytes 261–288 the hostname, 289 automatic
Ethernet, 290 accent, 291 wallpaper and 304–307 the LE second slot MiB.
Wallpaper uses the [same ID as ZP byte 4](docs/desktop-style.md).
First run seeds the first account's missing preferences with that ID;
an unknown account ID falls back to Lone Pine (2).
Pending bytes 308–511 are zero or contain `VWT1` (308–311), a random 16-byte
salt, one 138-byte encrypted Wi-Fi record at 328–465, then zeros. Ready
records clear that range. The transfer key is Argon2id v19 (19 MiB, t=2,
p=1, 32 bytes) over a separately confirmed passphrase and that salt.
`/profile/wifi.profiles` uses the login password and the account domain
followed by the account salt, independently of the stored login verifier.
Both envelopes are a 24-byte random nonce, XChaCha20-Poly1305 ciphertext
and 16-byte tag. AAD is `Voryael/wifi/install/1` for transfer or
`Voryael/wifi/account/1` for storage. Each plaintext record is mode
(0=open, 2=PSK, 3=SAE), SSID length and secret length (one byte each),
then zero-padded 32- and 63-byte fields. Account storage permits 0–8
records. The most recently saved entry is last.
Legacy ready records without `SET1` retain automatic geometry.
LBA 4031 holds `VENROLL1`, root UUID, pending and ready hashes, zero padding
and SHA-256 over bytes 0–479 during enrollment. After a cut, only the matching
ready record can finish publication; recovery requires login. LBA 4032
temporarily holds `VCOPY001` (bytes 0–7), template SHA-256 (8–39), target
identity and layout hash (40–71), check policy (72: 0 = full `ERASE`,
1 = new-media `FRESH`), then zeros. Retry compares the entire sector,
verifies each payload sector against its intended bytes or zeros and
rechecks the original profile ranges. `FRESH` skips unused profile
space outside these ranges, so the operator must know the disk is blank.
The receipt is cleared, flushed and read back before ext4 provisioning.
Neither overlaps the package banks, system receipt or boot ticket.

Both installed Limine entries carry the same `disk=` selector: `ata`
(primary master), `nvme@BB:SS.F/1` (namespace 1) or `ahci@BB:SS.F/0`
(ICH9 port 0). An explicit PCI device must remain at its assigned address.
There is no fallback to another disk or filesystem. See
[qualification details](docs/filesystem-overhaul-progress.md) and
[offline trial restrictions](docs/updater.md).

### System call and interrupt entry

`syscalls::install` programs one gate per CPU. The trusted launcher selects
the [ABI personality and grants](docs/native-app-abi.md), not the user call
number. `SYSCALL` uses vector 256 internally. The full syscall path and user
IRQ return both consume a 176-byte `UserFrame`. The preceding 64-byte-aligned, 832-byte
state area uses standard XSAVE x87/SSE, optionally YMM, or FXSAVE fallback.
The broker-only fault address follows the saved frame in `ipc::Context`;
it is never part of the assembly stack. Kernel GS offsets: slot 0, RSP0 8,
saved RSP 16, CR3 24, user RSP 32, XCR0 mask 40, kernel FX 48, scalar v1
PID 560, all-syscall counter 568, signed scalar TID 576 and traps left 584.
`SWAPGS` occurs exactly once each way. A positive TID selects native
thread-group queries 0, 4, 17 and 24. A negative TID permits only ELF
`gettid` (186), returning its magnitude. Zero disables both shortcuts,
including during pending placement. The fast path builds the five-word
IRET frame and checks both user return addresses. Both personalities
consume the same 4,096-trap allowance as the lane's Rust handler. The
last request goes through Rust.

IRQ owners acknowledge their own controller before switching. AP vector 242
does not advance the global PIT tick. Vector 243 requests a reschedule.
Any online CPU may publish a shared kernel shootdown with IRQs enabled:
page-aligned start, nonempty range, no address overflow. Each issuer
publishes one range. Each target drains a pending bitmap and acknowledges
after `invlpg` or a CR3 reload (32 or more pages). Retain backing until
all targets acknowledge. A remote user slice returns with its own fault
address before the BSP resolves it.

For native boot threads and the ELF runner, the online mask validates
affinity. Dispatch intersects it with the CPUs available after deferred
work starts. A temporarily empty intersection keeps the thread runnable
for a later pass. A flexible thread can change CPU to accommodate another
thread's narrower mask. `vor_cpu()` reports where the call trapped; an
affinity mask containing several CPUs never guarantees the next CPU.

In native thread groups call 133 takes a process-local TID (0 for self),
a writable address and the exact size 56. The [native ABI](docs/native-app-abi.md)
defines the seven fields and nine states. A queued family call is runnable
until the broker confirms a wait. Joinable results retain final counters
until collection or detach. Call 128 remains the process-level interface
for direct children. Neither operation grants access to registers or TLS.

The launch limits `max-procs`, `max-threads`, `max-stages`, `max-fds` and
`max-io` default to 1024, 512, 64, 1024 and 8. Upper bounds are 65536,
4096, 256, 16384 and 256. All are positive; descriptors include at least
the three standard streams. Duplicate or invalid options restore all
defaults; the stage budget is clipped to the process limit. These are
admission limits. Actual resources and each ABI's address layout still
constrain concurrent launches.

`max-run-ticks=1..9000` sets the wall-time limit for a `zenapp` or
`runelf` boot launch, default 9,000 ticks (90 s). All descendants inherit
the same absolute deadline. An idle wait, a remote-only placement or a
broker call cannot restart the budget. Expiry returns 512 after joining
participating CPUs. A kernel operation already in progress may complete
after the deadline. The desktop and its interactive applications do not
use this boot limit.

The same parser accepts `max-sockets=1..256`, `max-queries=1..128`
and `max-profile-files=1..256` (defaults 8, 8 and 16). Profile creation
also checks directory count. A retiring socket counts until drained or
timed out. Process quota exhaustion returns `-24`; interface admission
failure returns `-23`. Each NIC owns generation-checked DNS tickets with
independent legacy and console slots. Installed launch validation still
requires the prescribed account boot arguments. Limits never confer grants.

`max-messages` accepts 1–1024 messages per inbox. The default is 32 for
[native boot families](docs/native-app-abi.md#native-boot-process-families)
and eight for paired services. An explicit value sets both. Family calls
87–89, 119–128 implement COW fork, wait, termination, inherited segments,
messages, process weight, shared-word waits, readiness and a fixed 104-byte
usage record. Call 129 counts private page tables. The compatibility ABI
uses its own numbering. Exiting parents lose authority immediately, and
neither PID nor TID reuse can revive a stale wait.

`tmp-pages` accepts 0–32768 and defaults to 4096 data pages per ELF
launch. `RLIMIT_NOFILE` may lower the descriptor ceiling. Lowering it
does not invalidate existing opens, mappings or pending poll requests.
`swap-pages` accepts 0–32768 and defaults to zero. It participates in the
same duplicate and range checks. `AccountVolume::{create_swap,read_swap,
write_swap,reap_swap}` are kernel-only operations on opaque, mount-local
leases. The paging file lives outside `/profile`. Device I/O receives
whole ciphertext pages after a reserved 4 KiB `VORSWAP1` recovery record;
the page key and tags stay in memory. Application
calls [114–118](docs/native-app-abi.md) expose file snapshots, explicit
conditional writeback, occupancy and bounded anonymous page-out.
With a pager, a sequential fault can populate one aligned 64 KiB
interval. Following untouched intervals remain reservations. A page-out
request for such a reservation returns `-22`, including when the slot
quota is full. A valid resident page with no free slot returns `-28`.
Native call 131 scans 1–512 anonymous pages for reclaimable all-zero
backing. Call 132 reloads an entire profile snapshot in place, keeping
its rights. A clean refresh rejects outstanding private copies (`-16`);
`VOR_REFRESH_DISCARD` explicitly permits losing them. The file must
still cover the mapped bytes and match the original selection. A failed
refresh leaves the view and parked operations intact. Success revokes
overlapping waits and saved output destinations.

### ELF compatibility and POSIX scope

[PARTIAL] The isolated `runelf` experiment uses x86-64 Linux syscall
numbers. The kernel implements the subset directly. Native programs
continue to use the [Voryael ABI](docs/native-app-abi.md). The following
is a compatibility inventory, with no POSIX certification or guarantee
that every combination of flags works.

| Area | Implemented subset | Boundary |
|---|---|---|
| Processes | Thread-style `clone` and `clone3`, TLS via FS, parent/child TID stores, clear-on-exit, `gettid`, `exit`, `exit_group`, affinity, `getcpu`, `sched_yield`, `getpriority` and `setpriority` | Shared VM, files and signal handlers required. Nice 0–19; unprivileged increases in priority denied. Isolated PID, process group and session 1, parent 0. No general `fork`, `execve`, `waitpid` or job control. |
| Files | `open`/`openat`, `stat` variants, `access`, positional and vectored transfers including `preadv2`/`pwritev2`, sparse seeks, truncate, hole punching, `memfd_create`, file seals, `close_range`, duplication, selected `fcntl` and `RLIMIT_NOFILE` operations | Read-only launch archive plus private temporary files. `/proc/self/exe` is a synthetic link. No general account mount or POSIX ACLs. |
| Directories | `mkdir`, `rmdir`, `getdents64`, `getcwd`, `chdir`, `fchdir`, `rename`/`renameat2`, unlink, selected `*at` operations, mode and `umask` | Writable tree confined to launch-local `/tmp`. A detached directory cannot be used to change a replacement. |
| Streams | `read`, `write`, `readv`, `writev`, `pipe`/`pipe2`, `eventfd`/`eventfd2`, `poll`/`ppoll` | 4 KiB pipe, 16 vectors, 64 KiB transfer cap. Descriptor and blocking-call state belong to this launch. No general TTY discipline. |
| Readiness | `select`, `pselect6`, `epoll_create`/`create1`, `epoll_ctl`, `epoll_wait`/`pwait`/`pwait2`, `timerfd_create`/`settime`/`gettime`, pipe `FIONREAD` and `F_GETPIPE_SZ`, shared `FIONBIO`, per-descriptor `FIOCLEX`/`FIONCLEX` | Launch-local pipes, event counters and timers. Level, edge and one-shot modes. No nested pollers, exclusive wakeups, wake alarms or cancel-on-clock-set. |
| Memory | Lazy `brk`, private `mmap`, `MAP_FIXED_NOREPLACE`, `MAP_POPULATE`, shared anonymous, `/tmp` and `memfd` pages, `msync`, `mprotect`, `munmap`, `MADV_DONTNEED`, `MADV_PAGEOUT`, `MADV_POPULATE_READ`/`WRITE` | Page-out can reclaim private zero pages. User-window and W^X checks apply. Shared file mappings require full pages within the file. No shared archive or persistent ext4 views. |
| Waits and signals | Futex wait/wake, bitsets, requeue, compare-requeue, `FUTEX_WAKE_OP`, `futex_waitv`, robust lists; `rt_sigaction`, `SA_SIGINFO`, masks, pending signals, signal return, `kill`, `tkill`, `tgkill`, `pause`, `rt_sigsuspend`, `rt_sigtimedwait`, `sigaltstack`, `rt_sigqueueinfo`, `rt_tgsigqueueinfo` | Process-local targets, eight kernel-owned saved contexts per thread, at most 2,048 robust nodes plus the pending operation. Handler snapshots are informational. No general cross-process delivery or priority-inheritance futexes. |
| Time and identity | Clock time and resolution, relative and absolute sleeps, UID/GID queries and `getrandom` | Selected clocks; up to 256 random bytes per request. Unsupported syscall numbers return `-38`. |

ELF call 449 waits on up to 128 aligned 32-bit words. Its return value
is the original vector index. Absolute deadlines use the monotonic
origin or the fixed RTC offset. Realtime signals 32–64 retain separate
records; standard signals retain the first pending value per target.
Calls 129 and 297 accept `SI_QUEUE` only. `max-signals=1..4096`
(default 128) bounds realtime and payload records across a launch.
The [ELF ABI](docs/native-app-abi.md) specifies input fields and errors.

Each epoll watch pairs an open description with the registered descriptor
number. A duplicate keeps the old watch alive even if the number now
selects another object. The last close removes the watch before slot reuse.
Up to `max-fds` watches share one process budget. Results use packed
12-byte x86-64 records. Polling a poller reports whether its queue has
records. A blocked wait snapshots the deadline, optional eight-byte signal
mask and poller generation. A failed copy consumes no records. Timer
descriptors accept clocks 0, 1 and 7. A single eight-byte counter read
includes elapsed periodic overruns. Wake latency depends on broker visits
and the 10 ms tick when idle. See [ABI details](docs/native-app-abi.md).

`MAP_PRIVATE` takes a snapshot. A shared file mapping requires read access and
charges holes to `tmp-pages` before publishing a view. Only a read/write
description permits shared writes, including later `mprotect` upgrades.
Shared pages stay non-executable. Truncation and hole punching across
pinned bytes return `-16`. Closing or unlinking a file leaves its mappings
valid. `msync` validates the interval and flags; RAM data is already
coherent and has no persistent writeback.

`MAP_SHARED | MAP_ANONYMOUS` accepts offset zero and ignores the descriptor.
The broker reserves whole zeroed frames against the same `tmp-pages` limit
before replacing any old mapping. Each unmapped anonymous page immediately
returns its quota. The mapping needs no descriptor or named inode. The ELF
runner supports threads sharing a root; unrelated launches cannot attach.

`memfd_create` accepts `MFD_CLOEXEC` and `MFD_ALLOW_SEALING`. Without the
latter a new inode starts with `F_SEAL_SEAL`. `fcntl` 1033/1034 add or
read the seals shared by all duplicate descriptors. `F_SEAL_SHRINK` and
`F_SEAL_GROW` limit size changes independently. Writes crossing a sealed
end fail as a whole. `F_SEAL_WRITE` and `F_SEAL_FUTURE_WRITE` forbid
descriptor writes, hole punching and new shared write rights (`-1`).
Existing aliases keep their maximum permissions with `F_SEAL_FUTURE_WRITE`.
`F_SEAL_WRITE` fails atomically with `-16` while any such write capability
remains, even under `PROT_NONE`. Private snapshots remain independent.
`F_SEAL_SEAL` prevents subsequent additions. Unknown bits, execution
seals and seal operations on ordinary temporary files return `-22`.

Non-private waits on the same shared file word can wake through another
alias within this launch. `FUTEX_PRIVATE_FLAG` selects the virtual address.
Unmapping, replacing or revoking read access to a waiter's own address
cancels the wait with `-14`. After requeue this rule follows the destination.

`tools/test_native_run.py` covers direct and loader-assisted launches,
missing libraries, signals and polling. `tools/test_parallel.py --probes
compat blocking temporary budget` checks concurrency, TLS, SIMD, pipe/event
readiness, nested alternate-stack delivery, owner death, quotas, sparse
replacement rollback, mapping revocation and scheduling budgets. These
fixtures do not constitute a POSIX conformance suite.

### Lock order and memory ownership

1. Pin before obtaining a ticket. For an IRQ-shared lock mask local IRQs
   **before** queuing; release before restoring IF. Guards cannot migrate.
   Never yield, park a waiter or switch stacks with a live guard.
2. The BSP submits a batch with IRQs enabled, then joins all scoped loans
   before filesystem, stream, account or pipeline callbacks. The Browser
   registry lock does not span user execution. Scheduler metadata excludes
   live stack bytes. Process, driver and statistics snapshots are copied
   before presentation.
3. Release the mount registry after obtaining the exact backend lease.
   Keep mount → selected block device → controller order. Device ownership
   precedes remapping; remapping may allocate table frames. Frame banks,
   heap and CF8/CFC transactions are leaf locks: no callback or recursive
   allocation. The BSP MMIO window may allocate frame and metadata backing
   before publication. IRQ handlers only signal storage completion.
4. A counted `Frame` must outlive its aliases. Share only stopped, protected
   private mappings. Native `Extent`s are exclusive; a supervisor window
   pointer is neither a physical address nor DMA input. Bounds-check all
   fragments before copy, and commit lazy output pages before consuming a
   stream or window event. Deferred requests own copied bytes. Network
   progress and completed read copy-out run only in the joined broker.
5. Hold at most one frame bank lock. Release, share and exclusive tests
   follow the token, even on a different CPU. A bank may cache a failed
   order only after an unrestricted search. Final release clears that
   hint. When a sparse page or 64 KiB extent would cross the global 1,024-page reserve,
   roll back the tree change before unlocking. Zero newly owned frames
   after leaving the bank and before exposure.
6. Eviction and page-in require the joined broker, interrupts enabled
   and no live spin guard. Validate the entire user range, restore any
   evicted pages, then borrow its supervisor alias. Release the completion
   lock before preparing a destination. Failed copy-out leaves the ticket
   available. Clean ext4 eviction may skip a busy backend and must leave
   pinned journal replay bytes and pending transactions untouched.

### DMA and block completion

`devices` reports built-in inventory, vectors, master transitions, MMIO
claims, page and table counts, NVMe counts and translation state. `pci`
rescans segment zero without starting a second instance of a bound driver.
BAR ownership includes the complete physical range; the BSP can reuse the
same prefix without sizing a live device. Reassignment and aliasing are
rejected. Slot 508 holds up to 1 GiB of permanent register mappings.

One qualified Intel or AMD remapper admits covered root-bus requesters.
`tables` counts per-domain translation frames, excluding controller-wide
tables and rings. VT-d derives `max_id` from CAP.ND; zero is reserved.
AMD-Vi uses a deny-by-default 65,536-entry device table,
a 256-entry command ring, an event ring and a separate completion page.
The IOVA equals the page's physical address, with no blanket identity
mapping. Grant full pages only after checking alignment, range and overlap.
Stop controller access before revoking. The last grant's retirement denies
the requester, invalidates the context and translations, then releases the
ID and all private tables. Partial revocations also prune empty branches. If
ownership is uncertain, retain DMA buffers or halt on remapper timeout.
Only the emulated Q35 root with supported DMAR or matching IVHD types
`0x10`/`0x11` is qualified. Unsupported combinations explicitly report no
OS DMA isolation. VirtIO-Net must accept `ACCESS_PLATFORM` under translation.
There is no interrupt remapping, PASID, ATS or loadable driver protocol.

`BlockDevice::read_blocks(first, out)` and `write_blocks(first, data)`
check the complete sector range before transfer. Failed reads may have
filled a prefix; discard the result. A failed write may have partially
completed. Never retry it implicitly. ICH9 AHCI transfers at most eight
sectors per DMA command. The 16-entry NVMe queue admits up to eight
disjoint 8 KiB transfers (two below 4,096 available frames at setup).
Each slot owns its PRP pair until a matching completion. Validate CID,
SQID, SQHD, phase and status even when completions arrive out of order.
The oldest outstanding command retains its 200-tick deadline. Drain
the whole transfer before a flush. Timeout
offlines that controller; a `disk=` selection never
redirects I/O to an alternative device.

### Power and session boundaries

`cpustat` requests a generation-checked snapshot on vector 244. The
reported non-HLT fraction includes kernel work. `cpufreq` without an
argument samples available counters. `performance`, `balanced` and
`efficiency` request Intel HWP energy preferences 64, 128 and 192.
`restore` restores the saved policy. Changes require the account owner
or, on non-account boots, `cpu-epp`, plus hardware preflight on every CPU.
`acpi` reports inventory and readings. The `ec-read` option permits
bounded RD_EC transactions through qualified 0x62/0x66 ports only.

`suspend` is a graphical shell operation. Account systems require the
owner. Software S0 keeps RAM, storage and USB wake available. The PIT
uses 20 Hz during standby while ABI deadlines retain 10 ms units.
`[power] S0 USB polls=N` counts full input service passes in the sleep
loop, excluding the entry and exit flushes. Completed transfers request
service on the next wake. Quiet controllers are checked every 25 ABI
ticks; a root-port change without a completion may wait for that check.
Fresh Escape or a qualified power-button event ends standby. Held
modifiers, keys and pointer buttons remain suppressed until release.
Installed sessions require the original credentials before network,
touch and accelerated presentation return. A failed preference save
retains the snapshot for explicit retry. Sync failure or uncertain
device ownership blocks entry. Wi-Fi must be disabled first.

### Crash journal

The optional VM sink is a private, file-backed `ivshmem-plain` revision 1
BAR2 with `VCRASH01` at byte 0. Supply a separate file per VM (`share=on`);
the host owns persistence. See `tools/test_core.py::crash_tests` for exact
QEMU arguments. No credentials, general registers, panic arguments or
user memory are collected. The default sink is bounded COM1.

Two little-endian 256-byte slots start at offsets 256 and 512. Words 0–5:
sequence, vector (256 = Rust panic), kernel RIP or source line, CS plus
low 16 error bits shifted by 16, masked RFLAGS and ticks. Bytes 48–67 hold
the ELF build ID. Words 9–20: up to twelve breadcrumbs; words 21–28: up to
eight verified kernel PCs. `TEXTREL1` at bytes 232–239 identifies PC
offsets from `__text_start` in word 2 and the backtrace. Unused bytes
are zero. Bytes 248–251 hold
CRC-32/ISO-HDLC of bytes 0–247. Publish `DONE` at 252 last. Use the highest
valid sequence, ignoring torn records. CRC detects damage, not forgery.
The panic path never mounts a disk, allocates memory or waits for host fsync.
Trace words encode tick (bits 29–63), value (13–28), CPU (8–12), event
(0–7). `kstats` reports these plus per-CPU counters and process leases.
Event IDs 1–10 are boot, online, route, switch, fault, shootdown, barrier,
stall, allocation failure and slow lock. The 128-entry ring overwrites old
records. The last twelve available words go to serial and the optional
journal. Stack walking stops at the current stack page, a non-increasing
frame pointer or an address outside kernel text.

## Filesystem Interface

The [VFS traits](filesystem/storage/src/vfs.rs) dispatch `open`, `read`,
`list`, `edit`, `sync`, `check` and consuming `unmount`. Private file
tokens bind a path to an inode and generation; each use checks current
ownership, mode and ancestors. Grants can expire after 128 distinct opens.
`resolve_unique` rejects symlinks and shared regular files for brokers.

The ext4 account API bounds whole reads to 8 MiB, atomic replacements
to 2 MiB and positional writes to 256 KiB per transaction. `copy_file`
streams larger files in 128 KiB chunks, skips holes, preserves length,
flushes and renames exclusively in the destination directory. A crash
can leave a private `.copy-*.part`. The system root has a separate fixed
path API and is absent from application mount tables.

## Driver Interface

### Device Driver Contract  
```rust
pub trait Driver {
    fn initialize(&mut self) -> Result<(), DriverError>;
    fn handle_interrupt(&mut self, irq: u8);
    fn get_device_info(&self) -> DeviceInfo;
}

pub struct DeviceInfo {
    pub device_type: DeviceType,
    pub vendor_id: u16,
    pub product_id: u16,
}
```

## Graphics Interface

### Framebuffer Interface
```rust
pub struct Framebuffer {
    pub width: usize,
    pub height: usize,
    pub pitch: usize,
    pub buffer: *mut u8,
}

impl Framebuffer {
    pub fn clear(&mut self, color: Color);
    pub fn draw_pixel(&mut self, x: usize, y: usize, color: Color);
    pub fn get_pixel(&self, x: usize, y: usize) -> Color;
}
```

## User Interface Contract

### Window Manager Interface
```rust
pub struct WindowManager {
    pub windows: Vec<Window>,
}

impl WindowManager {
    pub fn create_window(&mut self, title: &str, width: usize, height: usize) -> WindowHandle;
    pub fn render(&self);
}
```

## Communication Protocols

### Kernel-Userland Protocol
All communication between kernel and user applications occurs through:
1. System calls (via syscall interface)
2. Shared memory regions for large data transfers  
3. Message queues for asynchronous operations

### Driver Communication
Drivers communicate with the kernel via:
1. Device-specific interfaces 
2. Interrupt mechanisms for real-time events
3. Memory mapping for direct hardware access

## Error Handling Interface

All components use a standardized error type system:
```rust
pub enum VoryaelError {
    IoError(IoError),
    FileSystemError(FileSystemError),
    MemoryError(MemoryError),
    DriverError(DriverError),
    NotImplemented,
}
```

## Graphics controls

The terminal commands below are session-local. No new application syscall,
device mapping or disk record is introduced. Pointer and window positions
are logical desktop pixels; only the presenter converts to physical pixels.

| Control | Effect |
|---|---|
| `gpu status` / `gpu on` / `gpu off` | Inspect the presenter, select a secondary `1af4:1050` controller, or restore firmware graphics. Bare `gpu` keeps the existing PCI diagnostic. |
| `gpu extend`, `gpu left`, `gpu right` | Extend across firmware and selected VirtIO head; place the VirtIO head left/right. `gpu on` returns to the single VirtIO head. |
| `gpu 1x`, `gpu 2x`, `gpu primary 1x`, `gpu primary 2x` | Integer scale of VirtIO or firmware output in the extended layout. The single firmware fallback uses its boot pixel size. |
| `gpu head N` | Select an enabled VirtIO head from the bitmask in `gpu status`. |
| `gpu clear` | Test fenced VirGL clear and readback when negotiated. Guest TSC ticks include synchronous submission and completion. |
| `tile on`, `tile off`, `tile gap N`, `tile float`, `tile status` | Arrange eligible windows on each output, set gaps (0–48), or exempt the focused window. Ctrl+Alt+T toggles tiling; Ctrl+Alt+F toggles floating. Alt+Tab retains focus cycling. |
| `tile next`, `tile prev`, `tile margin N` | Select a workspace or change outer spacing (0–48 logical pixels). |
| `gpu intel-info 00:02.0`, `gpu intel-blt 00:02.0` | Experimental, exact Intel `8086:9bc4` only. Inherited plane inspection and a separately boot-gated (`intel-blt-test`) offscreen diagnostic. |

## Version Compatibility
- Interfaces are versioned for backward compatibility
- Breaking changes require explicit major version increments  
- All interfaces must be documented and tested

This interface specification ensures that components of Voryael can be developed, tested, and maintained independently while maintaining system coherence.

## Desktop preferences and measurements

Default-style saves retain the existing 17-byte ZP v5 encoding. ZP v6
appends a 15-byte validated style record. ZP v7 appends another 42 bytes.
See [field order and VT1/VI1 exchange](docs/desktop-style.md).
VirtIO input accepts normalized type-B multitouch slots (maximum 16)
with 0–32767 axes. `gpu blit`, `gpu verify`, `gpu 2d` select, sample and
leave the optional VirGL presenter; the window ABI is unchanged.
The shell command `frames` reports nearest-rank p50/p95/p99 duration for up
to 128 scene renders in 10 ms PIT ticks, followed by existing frame counters.
Cursor-only updates are excluded from the duration samples.
