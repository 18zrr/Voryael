//! Fork shares resident private pages read-only. A distinct, explicitly
//! requested segment is inherited with the creator's chosen permissions.
//! Neither path copies device, file, ticket or desktop capabilities.
use super::{anonymous::{OWNED, ZERO}, Space, BASE, NX, PAGE};
use crate::paging::PageRun;
use alloc::vec::Vec;
use triomphe::Arc;
mod backing;

// x86-64 software-available bits 52..58 (outside the physical address).
pub(super) const COW: u64 = 1 << 52;
const WRITE: u64 = 1 << 53;

pub(super) fn downgrade(pte: u64) -> u64 {
    debug_assert_eq!(pte & ZERO, 0);
    if pte & 2 != 0 {
        debug_assert_ne!(pte & NX, 0);
        (pte & !2) | COW | WRITE
    } else if pte & OWNED != 0 {
        // Even a currently inaccessible anonymous page may be made
        // writable later. Remember that it still shares physical backing.
        pte | COW
    } else {
        pte
    }
}

pub(super) fn writable(pte: u64) -> bool {
    pte & (COW | WRITE | NX | 7) == COW | WRITE | NX | 5
}

pub(super) fn protect(physical: u64, prot: u64) -> u64 {
    if prot == 0 { return OWNED | COW; }
    physical | OWNED | NX | COW | 5 | if prot == 3 { WRITE } else { 0 }
}

#[derive(Clone)]
pub(super) struct Segment {
    first: usize,
    pages: Arc<Vec<PageRun>>,
    writable: bool,
    child_write: bool,
}

impl Segment {
    fn install(&self, space: &mut Space) {
        for (i, page) in self.pages.iter().enumerate() {
            let physical = page.physical() as u64;
            let index = self.first + i;
            space.window.shared_alias(index, physical, self.writable);
            space.ptes[index] = physical | NX | if self.writable { 7 } else { 5 };
        }
    }
}

impl Space {
    pub(super) fn fork(&mut self) -> Result<Self, i64> {
        if !self.file_maps.is_empty() || self.swapped_pages() != 0 { return Err(-16); }
        let mut child = Self::setup().map_err(|_| -12i64)?;
        child.segments.try_reserve_exact(self.segments.len()).map_err(|_| -12i64)?;
        child.heap_end = self.heap_end;
        child.heap_limit = self.heap_limit;
        child.map_base = self.map_base;
        child.stack_base = self.stack_base;
        child.stack_floor = self.stack_floor;
        child.tls = self.tls;
        self.copy_tables(&mut child).map_err(|_| -12i64)?;
        self.window.fork_into(&mut child.window, &mut self.ptes, &mut child.ptes).map_err(|_| -12i64)?;
        for mut segment in self.segments.iter().cloned() {
            segment.writable &= segment.child_write;
            segment.install(&mut child);
            child.segments.push(segment);
        }
        Ok(child)
    }

    pub(super) fn unshare(&mut self, i: usize) -> Result<(), &'static str> {
        self.window.unshare(i, &mut self.ptes[i], BASE + (i * PAGE) as u64)
    }

    pub(super) fn shared_map(&mut self, len: u64, access: u64) -> i64 {
        if len == 0 || len > 16 << 20 || !matches!(access, 1 | 3) { return -22; }
        let count = (len as usize).div_ceil(PAGE);
        let Some(first) = self.mapping_gap(count) else { return -12 };
        if self.segments.try_reserve(1).is_err() { return -12; }
        let Some(pages) = backing::pages(count, || {
            let frame = crate::paging::Extent::single()?;
            // SAFETY: no alias is installed until the whole segment is ready.
            unsafe { frame.pointer().write_bytes(0, PAGE); }
            Some(frame)
        }) else { return -12 };
        if self.prepare_tables(first..first+count).is_err() { return -12; }
        let segment = Segment { first, pages, writable: true, child_write: access == 3 };
        segment.install(self);
        self.segments.push(segment);
        (BASE + (first * PAGE) as u64) as i64
    }

    pub(super) fn shared_unmap(&mut self, addr: u64) -> Option<u64> {
        let i = self.segments.iter().position(|v| BASE + (v.first * PAGE) as u64 == addr)?;
        let segment = self.segments.swap_remove(i);
        let pages = segment.first..segment.first + segment.pages.len();
        self.ptes.fill(pages.clone(), 0);
        self.window.retire(pages.clone());
        self.trim_tables(pages);
        Some(addr + (segment.pages.len() * PAGE) as u64)
    }

    pub(super) fn shared_pages(&self) -> usize {
        self.segments.iter().map(|v| v.pages.len()).sum()
    }

    /// Only an explicit segment can be used as an interprocess wait key.
    /// A frame cannot be recycled while a valid view of its segment exists.
    /// Owner cancellation on unmap runs before another broker request.
    pub(super) fn shared_word(&self, addr: u64) -> Result<u64, i64> {
        if !addr.is_multiple_of(4) { return Err(-22); }
        let index = Self::index(addr).ok_or(-14i64)?;
        let frame = self.segments.iter().find_map(|s| s.pages.get(index.checked_sub(s.first)?))
            .ok_or(-14i64)?;
        Ok(frame.physical() as u64 + addr % PAGE as u64 + 1)
    }
}
