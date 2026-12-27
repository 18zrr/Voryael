//! Large kernel allocations. Slot 506 is supervisor-only and non-executable
//! in every root. Full aligned blocks prefer 2 MiB leaves; tails and
//! fragmented ranges use owned 4 KiB page tables. The allocator never
//! issues a shootdown while holding a lock or on an interrupt stack.
use super::{spans::Spans, COMMITTED};
use crate::{cpu, interrupt, limine, paging::{PageRun, PAGE_SIZE}, smp, sync::SpinLock};
use alloc::vec::Vec;
use core::{alloc::Layout, ptr, sync::atomic::{AtomicBool, AtomicUsize, Ordering::*}};

const SLOT: usize = 506;
const BASE: usize = 0xffff_0000_0000_0000 | SLOT << 39;
const SIZE: usize = 2 << 20;
const COUNT: usize = 4096;
const NX_RW: u64 = (1 << 63) | 3;
const LARGE: u64 = 1 << 7;
const ADDRESS: u64 = 0x000f_ffff_ffff_f000;
pub(crate) const RESERVE: usize = 512;

#[repr(align(4096))]
struct Table([u64; 512]);
static mut PDPT: Table = Table([0; 512]);
static mut DIRECTORIES: [Table; COUNT / 512] = [const { Table([0; 512]) }; COUNT / 512];
static READY: AtomicBool = AtomicBool::new(false);
static SPANS: SpinLock<Spans<COUNT>> = SpinLock::new(Spans::new());
static BLOCKS: [SpinLock<Option<Block>>; COUNT] = [const { SpinLock::new(None) }; COUNT];
static HUGE: AtomicUsize = AtomicUsize::new(0);
static PENDING: AtomicBool = AtomicBool::new(false);

fn entry(i: usize) -> *mut u64 {
    assert!(i < COUNT);
    unsafe { ptr::addr_of_mut!(DIRECTORIES).cast::<u64>().add(i) }
}

/// SAFETY: BSP only, installing the private root before AP publication.
pub(crate) unsafe fn install(root: *mut u64) {
    assert_eq!(root.add(SLOT).read(), 0, "kernel heap slot occupied");
    let pdpt = ptr::addr_of_mut!(PDPT.0).cast::<u64>();
    for i in 0..COUNT / 512 {
        pdpt.add(i).write(limine::physical(entry(i * 512) as usize) | NX_RW);
    }
    root.add(SLOT).write(limine::physical(pdpt as usize) | NX_RW);
    READY.store(true, Release);
}

pub(super) fn ready() -> bool { READY.load(Acquire) }
pub(crate) fn huge_pages() -> usize { HUGE.load(Relaxed) }
pub(super) fn contains(p: usize) -> bool { (BASE..BASE + COUNT * SIZE).contains(&p) }

/// Translate one byte of a live kernel allocation, never infer contiguity.
pub(crate) fn physical(p: usize) -> Option<u64> {
    if !contains(p) { return None; }
    let dir = unsafe { entry((p - BASE) / SIZE).read_volatile() };
    assert!(dir & 1 != 0);
    if dir & LARGE != 0 { return Some((dir & ADDRESS) + (p % SIZE) as u64); }
    let table = ((dir & ADDRESS) + limine::hhdm_offset()) as *const u64;
    let leaf = unsafe { table.add((p % SIZE) / PAGE_SIZE).read_volatile() };
    assert!(leaf & 1 != 0);
    Some((leaf & ADDRESS) + (p % PAGE_SIZE) as u64)
}

struct Block {
    root: PageRun,
    // Empty for a huge leaf. At most 512 tokens, so metadata always
    // comes from the small allocator, even with no contiguous runs left.
    leaves: Vec<PageRun>,
    pages: usize,
}

impl Block {
    fn new(pages: usize) -> Option<Self> {
        if pages == 512 {
            if let Some(root) = PageRun::take(SIZE, usize::MAX, RESERVE) {
                HUGE.fetch_add(1, Relaxed);
                COMMITTED.fetch_add(SIZE, Relaxed);
                return Some(Self { root, leaves: Vec::new(), pages });
            }
        }
        let root = PageRun::take(PAGE_SIZE, usize::MAX, RESERVE)?;
        let mut leaves = Vec::new();
        let table = root.pointer().cast::<u64>();
        unsafe { table.write_bytes(0, 512); }
        let mut i = 0;
        while i < pages {
            let mut n = 1usize << (pages - i).ilog2();
            let run = loop {
                if let Some(r) = PageRun::take(n * PAGE_SIZE, usize::MAX, RESERVE) { break r; }
                if n == 1 { return None; }
                n /= 2;
            };
            leaves.try_reserve(1).ok()?;
            for offset in 0..n {
                let address = run.physical() + offset * PAGE_SIZE;
                unsafe { table.add(i + offset).write(address as u64 | NX_RW); }
            }
            leaves.push(run);
            i += n;
        }
        COMMITTED.fetch_add((pages + 1) * PAGE_SIZE, Relaxed);
        Some(Self { root, leaves, pages })
    }

    fn pde(&self) -> u64 {
        self.root.physical() as u64 | NX_RW | if self.leaves.is_empty() { LARGE } else { 0 }
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        if self.leaves.is_empty() {
            HUGE.fetch_sub(1, Relaxed);
            COMMITTED.fetch_sub(SIZE, Relaxed);
        } else {
            COMMITTED.fetch_sub((self.pages + 1) * PAGE_SIZE, Relaxed);
        }
    }
}

fn discard(i: usize) {
    drop(BLOCKS[i].with_irqs_masked(Option::take).unwrap());
}

fn allocate(layout: Layout) -> Option<*mut u8> {
    let pages = layout.size().div_ceil(PAGE_SIZE);
    let (index, reused) = SPANS.with_irqs_masked(|s| s.reserve(pages, layout.align().div_ceil(SIZE)))?;
    let base = (BASE + index * SIZE) as *mut u8;
    if reused { return Some(base); }
    let end = index + pages.div_ceil(512);
    for i in index..end {
        let Some(block) = Block::new((pages - (i - index) * 512).min(512)) else {
            for j in index..i { discard(j); }
            SPANS.with_irqs_masked(|s| s.release(index));
            return None;
        };
        BLOCKS[i].with_irqs_masked(|b| *b = Some(block));
    }
    // All backing is owned before the first present entry is published.
    // x86 does not cache a translation for a non-present PDE.
    for i in index..end {
        let pde = BLOCKS[i].with_irqs_masked(|b| b.as_ref().unwrap().pde());
        unsafe { entry(i).write_volatile(pde); }
    }
    Some(base)
}

pub(super) fn alloc(layout: Layout) -> *mut u8 {
    if let Some(p) = allocate(layout) { return p; }
    if reclaim() {
        if let Some(p) = allocate(layout) { return p; }
    }
    ptr::null_mut()
}

pub(super) fn free(address: usize) {
    let pages = SPANS.with_irqs_masked(|s| s.retire((address - BASE) / SIZE));
    PENDING.store(true, Release);
    if pages >= 8192 { reclaim(); }
}

/// Detach a batch under the index lock, then drop the lock. Other callers
/// may allocate or retire disjoint intervals throughout the IPI round.
pub(crate) fn reclaim() -> bool {
    if !PENDING.load(Acquire) || cpu::pinned() || !interrupt::interrupts_enabled() { return false; }
    if !PENDING.swap(false, AcqRel) { return false; }
    let _pin = cpu::Pin::new();
    let mut starts = [0u64; COUNT / 64];
    let mut blocks = [0u64; COUNT / 64];
    SPANS.with_irqs_masked(|s| s.collect(|first, len| {
        starts[first / 64] |= 1 << (first % 64);
        for i in first..first + len { blocks[i / 64] |= 1 << (i % 64); }
    }));
    fn each(words: &[u64], mut visit: impl FnMut(usize)) {
        for (i, &word) in words.iter().enumerate() {
            let mut bits = word;
            while bits != 0 {
                visit(64 * i + bits.trailing_zeros() as usize);
                bits &= bits - 1;
            }
        }
    }
    if starts.iter().all(|&word| word == 0) { return false; }
    each(&blocks, |i| unsafe { entry(i).write_volatile(0) });
    smp::invalidate_shared(BASE, COUNT * 512);
    each(&blocks, discard);
    SPANS.with_irqs_masked(|s| each(&starts, |i| s.release(i)));
    true
}
