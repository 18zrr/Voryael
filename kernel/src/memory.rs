//! Bootstrap sizing pass over validated, disjoint usable frame intervals.
//! Keep physical metadata out of the compositor heap, with no allocator
//! recursion and no table indexed by the highest physical address.
use core::ops::Range;
use voryael_elf::PAGE;

#[derive(Default)]
pub(crate) struct Layout {
    largest: Range<usize>,
    zones: usize,
    pub(crate) pages: usize,
}

impl Layout {
    pub(crate) fn include(&mut self, first: usize, end: usize, width: usize) {
        if first >= end { return; }
        self.zones += end.div_ceil(width) - first / width;
        self.pages += end - first;
        if end - first > self.largest.len() { self.largest = first..end; }
    }

    /// Carve a prefix of exactly one usable span. Even on pathological
    /// fragmented maps leave at least half the largest span allocatable.
    pub(crate) fn reserve(&self, bytes: usize, limit: usize) -> Option<(Range<usize>, usize)> {
        let capacity = (self.largest.len() / 2).checked_mul(PAGE)?.checked_div(bytes)?;
        let count = self.zones.min(limit).min(capacity);
        if count == 0 { return None; }
        let pages = (count * bytes).div_ceil(PAGE);
        Some((self.largest.start..self.largest.start + pages, count))
    }
}

#[cfg(not(test))]
pub fn init_memory_management() {
    crate::paging::init_paging();
    crate::diagnostics::debug("Memory management initialized");
}
