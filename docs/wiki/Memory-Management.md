# Memory Management

## Page tables

Limine hands off four-level tables and a higher-half direct map (HHDM).
`page_table/protect.rs` installs a private supervisor CR3 without the low
identity map. The direct map is non-executable. Splitting large leaves over
the image protects the text and read-only data even through their physical
aliases. CR0.WP is enabled; SMEP and SMAP are feature-gated. The kernel uses
validated supervisor aliases for copies. Slot 506 holds the growing heap,
507 is the preferred native alias bank, 508 is MMIO and 509 holds APIC
and guarded worker mappings. Each bank holds 512 windows. Additional
banks use unoccupied higher-half slots below 506 and retire when empty.
Each native root allocates a pair of user and alias leaf tables per
occupied 2 MiB region. `vor_table_pages()` counts the four private root
and directory pages and these pairs. The direct PVH
path has separate bootstrap mappings and a one-page demand test.

## Frames and faults

`limine::usable_pages` checks that the usable intervals are sorted and
disjoint. `memory::Layout` sizes the metadata and reserves a prefix of
the largest interval. `paging::init_paging` excludes it from allocation.
The buddy allocator manages up to 16,384 physical 4 MiB zones, preserving
holes and device address limits. `paging/pool.rs` divides the trees into
32 banks. Each CPU starts at its index modulo the number populated at
boot. It tries unlocked banks first and can still wait for the only bank
meeting a DMA ceiling. Release uses the issuing bank even after migration.
See the [96 MiB SMP tests](../overhaul-progress.md#small-memory-smp-verification)
and [original contention test](../overhaul-progress.md#frame-allocator-contention).
A `Frame` counts ownership of a 4 KiB page with checked 16-bit references.
Native boot families and paired services support copy-on-write fork.
An exclusive owner can promote a page on a write fault without copying.

The 512 MiB native window is virtual. It uses 4 KiB pages for sparse
stores and prefers 64 KiB runs for dense allocations. Partial discard
can split a run into individual page owners without moving the data.
Anonymous reads can map immutable zeros, while writes commit private
storage. Fault clustering stops at holes and permission boundaries. Unmap,
discard and stack teardown retire aliases before empty runs return to the
allocator. Unsatisfied demand returns process status 517. A stopped process
cannot keep an AP executing on an old mapping: a scoped call joins before
the broker changes PTEs, and re-entry reloads CR3 with PCID and PGE off.

`vor_reclaim_zeros()` scans up to 512 pages in a native anonymous mapping.
An allocation failure can also trigger a rotating scan and retry after
heap and clean cache reclamation. Each pressure pass converts at most 64
resident zero pages. It skips inaccessible, executable, shared, fork-COW
and swapped pages. A later write faults in fresh private backing.
`vor_profile_refresh()` reloads a complete profile snapshot in place.
Discarding private modifications requires `VOR_REFRESH_DISCARD`.
See [native calls 131 and 132](../native-app-abi.md).
Shared worker mappings additionally use acknowledged TLB shootdowns.
An isolated 4 KiB page stores its offset and counted frame directly.
Fork can retain this representation. A second occupied page needs a table;
removing all but one page releases it again. A first write at the start
of an aligned, untouched 64 KiB demand-zero interval can populate the whole
run after a complete permissions and reserve check. Fragmentation and low
memory can fall back to individual pages.

User stacks of at most 16 pages start with one private page. Larger stacks
start with 16. The cold portion shares immutable zero backing. TLS pages
are materialized before admission. ELF anonymous pages and sparse
temporary-file holes can use the zero frame. Executable transitions
require private backing for every page.
`MAP_FIXED_NOREPLACE` checks logical occupancy including inaccessible
reservations. Replacement preflights the entire range before mutation.
Shared ELF `/tmp` and `memfd` views instead pin inode pages, charge holes
to the temporary quota and retain the descriptor's maximum permissions.
`F_SEAL_WRITE` checks the maximum permission, even on an inaccessible
mapping. `F_SEAL_FUTURE_WRITE` allows existing writable mappings to
continue. Shared anonymous mappings reserve their own zeroed frames
against `tmp-pages` before replacement. Shared views remain non-executable.
Other aliases can wake a shared futex,
but unmapping one view cancels only waiters registered there. See the
[compatibility limits](../../INTERFACES.md#elf-compatibility-and-posix-scope).
See the [sparse access and dense lifecycle measurements](../overhaul-progress.md#first-touch-and-handoff-costs)
for the cost of deferring work until the first access.

## Heap allocator

`allocator.rs` provides a 4 MiB bootstrap/PVH pool. After the private
Limine root is installed, per-CPU 512 KiB arenas can grow and shrink.
Large requests use guarded spans in an 8 GiB virtual window. Aligned
blocks prefer 2 MiB leaves; tails and fragmented blocks use 4 KiB pages.
Retirement waits for acknowledged invalidation before reuse of the
physical frames. `tasks` and `kstats` distinguish live payload, committed
capacity and free physical frames.
The [footprint comparison](../overhaul-progress.md#kernel-footprint)
shows which costs are present at boot, including the per-CPU stacks.

## Paging and file views

The [native ABI](../native-app-abi.md) supports private and committable
snapshots. A commit revalidates the file identity, permissions, size and
original bytes. Clean ext4 cache entries can be reclaimed independently
of blocks pinned for journal recovery.

`swap-pages=0` is the default. A positive limit up to 32768 authorizes
per-address-space eviction of eligible private anonymous pages to an
encrypted file outside `/profile` on a persistent account disk. Keys
require hardware entropy and stay in RAM. The kernel keeps pages resident
on failed writeback. A failed mandatory page-in ends the affected process
with status 518. Paging metadata grows in reclaimable leaves. First swap
creation on the next mount checks the reserved recovery record before
unlinking abandoned paging files. Unrecognized or damaged files remain.
See the [verification record](../overhaul-progress.md#advanced-kernel-overhaul).

## Current limits

- No general file pager or compaction. Stacks, heaps, shared memory,
  inherited COW pages, file views and untouched reservations cannot swap.
- Fragmentation can prevent an extent allocation despite free pages.
  Native backing leaves a 4 MiB reserve for other frame consumers.
- The [qualification record](../overhaul-progress.md#pulsar-kernel-checkpoints)
  distinguishes tested RAM sizes from the zone limit.

See [Kernel](Kernel.md) for the broader picture.
