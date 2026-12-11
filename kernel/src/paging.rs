//! Memory paging implementation for Voryael kernel

use crate::diagnostics::debug;
use crate::sync::SpinLock;

/// Page size (4KB as standard)
pub const PAGE_SIZE: usize = 4096;

/// Page table entry flags 
#[derive(Debug, Clone, Copy)]
pub struct PageTableEntry {
    pub present: bool,
    pub writable: bool,
    pub user_access: bool,
    pub accessed: bool,
    pub dirty: bool,
}

impl PageTableEntry {
    /// Create a new page table entry
    pub fn new() -> Self {
        PageTableEntry {
            present: false,
            writable: false,
            user_access: false,
            accessed: false,
            dirty: false,
        }
    }

    /// Convert to raw value for hardware use  
    pub fn as_u64(&self) -> u64 {
        let mut flags = 0u64;
        
        if self.present { flags |= 1; }
        if self.writable { flags |= 2; }
        if self.user_access { flags |= 4; } 
        if self.accessed { flags |= 32; }
        if self.dirty { flags |= 64; }
        
        flags
    }
}

// Keep a small reclaimable frame pool separate from the large contiguous
// span the v1 Browser runtime reserves. Both come from Limine usable RAM.
const WORDS: usize = 16;
struct Pool {
    base: usize,
    count: usize,
    used: [u64; WORDS],
    native_start: usize,
    end: usize,
    reservation: Option<(usize, usize)>,
}

static POOL: SpinLock<Pool> = SpinLock::new(Pool {
    base: 0, count: 0, used: [0; WORDS], native_start: 0, end: 0, reservation: None,
});

pub(crate) fn init_paging() {
    if let Some((first, last)) = crate::limine::page_pool() {
        POOL.with_irqs_masked(|pool| {
            if pool.count != 0 { return; }
            pool.base = first;
            pool.count = (last - first).min(WORDS * 64);
            pool.native_start = first + pool.count;
            pool.end = last;
        });
    }
    debug("Paging initialized");
}

/// Exclusive ownership of a physical frame. Page tables referencing it
/// must be invalidated on every participating CPU before it is dropped.
pub(crate) struct Frame(usize);

impl Frame {
    pub fn allocate() -> Option<Self> {
        let frame = POOL.with_irqs_masked(|pool| {
            for (i, bits) in pool.used.iter_mut().enumerate() {
                let bit = bits.trailing_ones() as usize;
                let index = i * 64 + bit;
                if bit == 64 { continue; }
                if index >= pool.count { return None; }
                *bits |= 1 << bit;
                return Some(Self((pool.base + index) * PAGE_SIZE));
            }
            None
        })?;
        unsafe { frame.pointer().write_bytes(0, PAGE_SIZE); }
        Some(frame)
    }

    pub fn physical(&self) -> usize { self.0 }
    pub fn pointer(&self) -> *mut u8 { (crate::limine::hhdm_offset() as usize + self.0) as *mut u8 }
}

impl Drop for Frame {
    fn drop(&mut self) {
        POOL.with_irqs_masked(|pool| {
            let index = self.0 / PAGE_SIZE - pool.base;
            pool.used[index / 64] &= !(1 << (index % 64));
        });
    }
}

/// Exercise the real frame limit on explicit request, without allocating
/// test metadata from that same pool. No other frame consumers run yet
/// during boot; the shell invokes this between synchronous worker jobs.
pub(crate) fn check_exhaustion() -> bool {
    let available = || POOL.with_irqs_masked(|p| {
        p.count - p.used.iter().map(|w| w.count_ones() as usize).sum::<usize>()
    });
    let count = available();
    let mut frames = alloc::vec::Vec::new();
    if count == 0 || frames.try_reserve_exact(count).is_err() { return false; }
    for _ in 0..count {
        let Some(frame) = Frame::allocate() else { return false };
        frames.push(frame);
    }
    if Frame::allocate().is_some() { return false; }
    drop(frames);
    available() == count
}

pub(crate) fn reserve_native_pages(max: usize) -> Option<(usize, usize)> {
    POOL.with_irqs_masked(|pool| {
        let count = max.min(pool.end - pool.native_start);
        if pool.reservation.is_some() || count < 0x600 { return None; }
        pool.reservation = Some(((pool.end - count) * PAGE_SIZE, count * PAGE_SIZE));
        pool.reservation
    })
}

pub(crate) fn release_native_pages(base: usize, len: usize) {
    POOL.with_irqs_masked(|pool| {
        assert_eq!(pool.reservation, Some((base, len)));
        pool.reservation = None;
    });
}
