# Memory Management

## Page tables

Limine hands off four-level tables and a higher-half direct map (HHDM).
`page_table/protect.rs` installs a private supervisor CR3 without the low
identity map. The direct map is non-executable. Splitting large leaves over
the image protects the text and read-only data even through their physical
aliases. CR0.WP is enabled; SMEP and SMAP are feature-gated. The kernel uses
validated supervisor aliases for copies. Slot 507 is the native window, 508
is MMIO and 509 holds APIC and guarded worker mappings. The direct PVH
path has separate bootstrap mappings and a one-page demand test.

## Frames and faults

`limine::usable_pages` checks that the usable intervals are sorted and
disjoint. `memory::Layout` sizes the metadata and reserves a prefix of
the largest interval. `paging::init_paging` excludes it from allocation.
The buddy allocator manages up to 16,384 physical 4 MiB zones, preserving
holes and device address limits. `paging/pool.rs` divides the trees into
32 banks. A CPU prefers its own bank but can draw from all of them. A
release always uses the issuing bank, even after CPU migration. See the
[contention test](../overhaul-progress.md#frame-allocator-contention).
A `Frame` counts ownership of a 4 KiB page.
Only private service pages participate in copy-on-write fork. An exclusive
owner can promote a page on a write fault without copying.

The 512 MiB native window is virtual. It acquires 64 KiB runs as needed.
Anonymous reads can map immutable zeros, while writes commit private
storage. Fault clustering stops at holes and permission boundaries. Unmap,
discard and stack teardown retire aliases before empty runs return to the
allocator. Unsatisfied demand returns process status 517. A stopped process
cannot keep an AP executing on an old mapping: a scoped call joins before
the broker changes PTEs, and re-entry reloads CR3 with PCID and PGE off.
Shared worker mappings additionally use acknowledged TLB shootdowns.
See the [sparse access and dense lifecycle measurements](../overhaul-progress.md#first-touch-and-handoff-costs)
for the cost of deferring work until the first access.

## Heap allocator

`allocator.rs` manages a separate 160 MiB installed heap (128 MiB for
other variants). Slabs serve 16–512 byte classes, returning empty pages
to the coalescing allocator. `tasks` reports heap occupancy; `kstats`
reports free physical frames. These are different budgets.
The [footprint comparison](../overhaul-progress.md#kernel-footprint)
shows which costs are present at boot, including the per-CPU stacks.

## Current limits

- No swap, compaction, general file pager or expansion of the kernel heap.
- Fragmentation can prevent an extent allocation despite free pages.
  Native backing leaves a 4 MiB reserve for other frame consumers.
- The [qualification record](../overhaul-progress.md#pulsar-kernel-checkpoints)
  distinguishes tested RAM sizes from the zone limit.

See [Kernel](Kernel.md) for the broader picture.
