//! Physical ownership for page tables, private/COW pages, native extents
//! and DMA. Virtual permissions live in page_table and the address spaces.

use crate::diagnostics::debug;
use core::sync::atomic::{AtomicBool, Ordering};

/// Page size (4KB as standard)
pub const PAGE_SIZE: usize = 4096;

mod buddy;
mod pool;
// Bound bootstrap work to 64 GiB of full zones. Holes do not cost a zone.
const MAX_ZONES: usize = 16_384;
static POOL: pool::Pool<'static, { crate::cpu::LIMIT }> = pool::Pool::new();

pub(crate) fn init_paging() {
    static INITIALIZED: AtomicBool = AtomicBool::new(false);
    crate::interrupt::without_interrupts(|| {
        if INITIALIZED.swap(true, Ordering::Relaxed) { return; }
        let mut ranges = crate::memory::Layout::default();
        crate::limine::usable_pages(|a, b| ranges.include(a, b, buddy::WIDTH));
        let Some((storage, count)) = ranges.reserve(size_of::<buddy::Zone>(), MAX_ZONES) else {
            return;
        };
        let offset = crate::limine::hhdm_offset();
        let Some(start) = offset.checked_add((storage.start * PAGE_SIZE) as u64) else { return };
        if offset == 0 || offset.checked_add((storage.end * PAGE_SIZE) as u64).is_none() {
            return;
        }
        // SAFETY: the BSP is the sole initializer before AP startup. This page-aligned
        // Limine usable span is permanently excluded from the allocator
        // below. Zone contains only integer fields, valid when zeroed.
        let zones = unsafe {
            let p = start as *mut buddy::Zone;
            p.write_bytes(0, count);
            core::slice::from_raw_parts_mut(p, count)
        };
        POOL.populate(zones, |add| crate::limine::usable_pages(|a, b| {
            add(if a == storage.start { storage.end } else { a }, b)
        }));
        crate::diagnostics::serial_puts("[memory] metadata pages=");
        crate::diagnostics::serial_put_dec(storage.len() as u64);
        crate::diagnostics::serial_puts(" unmanaged pages=");
        crate::diagnostics::serial_put_dec((ranges.pages - storage.len() - available()) as u64);
        crate::diagnostics::serial_puts("\n");
        crate::diagnostics::serial_puts("[memory] buddy pages=");
        crate::diagnostics::serial_put_dec(available() as u64);
        crate::diagnostics::serial_puts("\n");
    });
    debug("Paging initialized");
}

/// A counted physical frame. Owners must retire all of their PTEs and DMA
/// mappings before dropping their token. Sharing requires read-only aliases.
pub(crate) struct Frame(pool::Token);

pub(crate) fn available() -> usize {
    POOL.available()
}

impl Frame {
    pub fn allocate() -> Option<Self> {
        Self::below(usize::MAX)
    }

    /// Allocate and zero a frame addressable by a DMA engine with this mask.
    pub(crate) fn below(mask: usize) -> Option<Self> {
        // A byte ceiling must cover the last byte, not just the page base.
        let ceiling = mask.checked_add(1).map_or(usize::MAX, |end| end / PAGE_SIZE);
        let Some(token) = POOL.take(crate::cpu::slot(), 0, ceiling, 0) else {
            crate::diagnostics::trace::record(crate::diagnostics::trace::Event::Oom, 1);
            return None;
        };
        let frame = Self(token);
        // SAFETY: the disjoint bank issued a fresh, exclusive page. Zero
        // it outside the lock and before sharing or mapping it anywhere.
        unsafe { frame.pointer().write_bytes(0, PAGE_SIZE); }
        Some(frame)
    }

    pub fn physical(&self) -> usize { self.0.page * PAGE_SIZE }
    pub fn pointer(&self) -> *mut u8 { (crate::limine::hhdm_offset() as usize + self.physical()) as *mut u8 }

    /// An exclusive borrow prevents the sole owner from creating a new
    /// reference between this check and changing its inactive PTE.
    pub(crate) fn exclusive(&mut self) -> bool {
        POOL.exclusive(&mut self.0)
    }

    /// Share a private frame while both address spaces are stopped. Callers
    /// must remove write permission before re-entering either address space.
    pub(crate) fn share(&self) -> Option<Self> {
        POOL.share(&self.0).map(Self)
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        POOL.release(&self.0);
    }
}

/// Exercise the real frame limit on explicit request, without allocating
/// test metadata from that same pool. No other frame consumers run yet
/// during boot; the shell invokes this between synchronous worker jobs.
pub(crate) fn check_exhaustion() -> bool {
    // Withdraw maximal aligned blocks rather than writing all guest RAM
    // during the boot test. Reinsert every token even on metadata pressure.
    let mut blocks = alloc::vec::Vec::new();
    let zones = POOL.capacity();
    if blocks.try_reserve_exact(zones + 8192).is_err() { return false; }
    let count = available();
    for order in (0..=buddy::ORDER).rev() {
        while blocks.len() < blocks.capacity() {
            let Some(token) = POOL.take(0, order, usize::MAX, 0) else { break };
            blocks.push(token);
        }
    }
    let empty = available() == 0;
    for token in &blocks { POOL.release(token); }
    count != 0 && empty && available() == count
}

/// Exclusive, uninitialized physical extent. Not shareable or DMA-capable.
/// The native window clears each page before publishing any user mapping.
pub(crate) struct Extent {
    token: pool::Token,
}

impl Extent {
    const ORDER: usize = 4;
    pub(crate) const PAGES: usize = 1 << Self::ORDER;

    pub(crate) fn acquire() -> Option<Self> {
        // Leave at least 4 MiB for new service roots and driver buffers.
        let token = POOL.take(crate::cpu::slot(), Self::ORDER, usize::MAX, 1024);
        if token.is_none() {
            crate::diagnostics::trace::record(crate::diagnostics::trace::Event::Oom, Self::PAGES as u16);
        }
        token.map(|token| Self { token })
    }

    pub(crate) fn physical(&self) -> u64 { (self.token.page * PAGE_SIZE) as u64 }
}

impl Drop for Extent {
    fn drop(&mut self) {
        POOL.release(&self.token);
    }
}
