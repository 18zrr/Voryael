//! Per-CPU slab arenas backed by direct-map runs. The immutable owner in
//! the run header routes a cross-CPU free to the correct list. All other
//! header data is accessed only with that owner's lock and interrupts off.
use super::{slab, COMMITTED};
use crate::{cpu, limine, paging::PageRun, sync::SpinLock};
use core::{alloc::Layout, ptr, sync::atomic::Ordering::Relaxed};

const SIZE: usize = 512 << 10;
const OFFSET: usize = size_of::<Arena>().next_multiple_of(16);
pub(super) const MAX: usize = SIZE / 4;

struct Arena {
    owner: usize,
    next: *mut Arena,
    prev: *mut Arena,
    pool: slab::Pool,
    run: PageRun,
}

struct List(*mut Arena);
// SAFETY: the owner lock protects the list and the allocator metadata.
unsafe impl Send for List {}
#[repr(align(64))]
struct Shard(SpinLock<List>);
static SHARDS: [Shard; cpu::LIMIT] =
    [const { Shard(SpinLock::new(List(ptr::null_mut()))) }; cpu::LIMIT];

pub(super) unsafe fn alloc(layout: Layout) -> *mut u8 {
    let owner = cpu::slot();
    SHARDS[owner].0.with_irqs_masked(|list| {
        let mut cursor = list.0;
        while !cursor.is_null() {
            let result = (*cursor).pool.alloc(layout);
            if !result.is_null() { return result; }
            cursor = (*cursor).next;
        }
        let Some(run) = PageRun::take(SIZE, usize::MAX, 64) else { return ptr::null_mut() };
        let arena = run.pointer().cast::<Arena>();
        let mut pool = slab::Pool::new();
        pool.heap.init(run.pointer().add(OFFSET), SIZE - OFFSET);
        let p = pool.alloc(layout);
        if p.is_null() { return p; }
        arena.write(Arena { owner, next: list.0, prev: ptr::null_mut(), pool, run });
        if !list.0.is_null() { (*list.0).prev = arena; }
        list.0 = arena;
        COMMITTED.fetch_add(SIZE, Relaxed);
        p
    })
}

pub(super) unsafe fn free(p: *mut u8, layout: Layout) {
    let offset = limine::hhdm_offset() as usize;
    let arena = (((p as usize - offset) & !(SIZE - 1)) + offset) as *mut Arena;
    let owner = (*arena).owner;
    SHARDS[owner].0.with_irqs_masked(|list| {
        (*arena).pool.free(p, layout);
        if (*arena).pool.heap.used() != 0 { return; }
        let Arena { next, prev, run, .. } = arena.read();
        if prev.is_null() { list.0 = next; } else { (*prev).next = next; }
        if !next.is_null() { (*next).prev = prev; }
        COMMITTED.fetch_sub(SIZE, Relaxed);
        drop(run);
    });
}
