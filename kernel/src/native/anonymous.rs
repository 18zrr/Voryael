//! Private, non-executable anonymous pages for the native garbage collector.
//! A software PTE bit identifies pages this interface is allowed to change.
use super::{Space, BASE, NX, PAGE};
use crate::interrupt::InterruptFrame;
use core::{arch::asm, ops::Range};

pub(super) const OWNED: u64 = 1 << 9;
pub(super) const ZERO: u64 = 1 << 10;
// Preserve the origin across materialization and mprotect. Only these
// private ELF pages support discarding data via MADV_DONTNEED.
pub(super) const ELF_ANON: u64 = 1 << 54;
const MAY_WRITE: u64 = 1 << 11;
// Without OWNED this tag belongs to a writable file view. Such a page
// cannot be replaced, discarded or upgraded by the anonymous API.
pub(super) const FILE_WRITE: u64 = MAY_WRITE;
const ADDRESS: u64 = 0x000f_ffff_ffff_f000;

fn file_copy(pte: u64) -> bool {
    pte & (OWNED | ZERO | FILE_WRITE | NX | 7) == FILE_WRITE | NX | 5
}
#[repr(align(4096))]
struct ZeroPage([u8; PAGE]);
static ZERO_PAGE: ZeroPage = ZeroPage([0; PAGE]);
const LIMIT: u64 = 128 * 1024 * 1024;
const SIZE: u64 = PAGE as u64;

/// Read-only physical zero shared by stack and ELF reservations. They do
/// not carry OWNED: the native mapping and paging APIs must reject them.
/// PROT_NONE retains a supervisor-only leaf, like other ELF mappings.
pub(super) fn zero_leaf(prot: u64) -> u64 {
    debug_assert_eq!(prot & !3, 0);
    let zero = crate::limine::physical(ZERO_PAGE.0.as_ptr() as usize);
    zero | NX | ZERO | 1 | if prot != 0 { 4 } else { 0 }
        | if prot & 2 != 0 { MAY_WRITE } else { 0 }
}

/// Non-present private data differs from resident PROT_NONE (OWNED)
/// and from a demand-zero reservation. Never encode a disk address here.
pub(super) fn swapped(pte: u64) -> bool {
    pte & (OWNED | ZERO | NX | 1) == OWNED | NX
}

pub(super) fn permits(pte: u64, write: bool) -> bool {
    #[cfg(feature = "native-run")]
    if write && super::inherit::writable(pte) { return true; }
    if swapped(pte) {
        pte & 4 != 0 && (!write || pte & 2 != 0)
    } else if pte & ZERO != 0 {
        pte & 4 != 0 && (!write || pte & MAY_WRITE != 0)
    } else {
        let mask = if write { 7 } else { 5 };
        pte & mask == mask || write && file_copy(pte)
    }
}

impl Space {
    /// Reserve the whole stack including static TLS. Keep the hot end
    /// private and leave the guard below the interval entirely unmapped.
    /// Short stacks start with one page for the initial frame. TLS copyout
    /// acquires any additional pages it actually needs before admission.
    #[cfg(feature = "native-run")]
    pub(super) fn stack(&mut self, pages: Range<usize>) -> Result<(), &'static str> {
        if self.ptes.last_used(pages.clone()).is_some() { return Err("overlapping stack"); }
        self.prepare_tables(pages.clone())?;
        let count = if pages.len() <= 16 { 1 } else { 16 };
        let hot = pages.end - count..pages.end;
        if let Err(e) = self.window.reserve_private(hot.clone()) {
            self.trim_tables(pages);
            return Err(e);
        }
        self.ptes.fill(pages.start..hot.start, zero_leaf(3));
        self.window.bind_zeroed(hot.clone());
        for i in hot { self.ptes[i] = self.window.physical(i) | NX | 7; }
        Ok(())
    }

    pub(super) fn prime_input(&self, addr: u64, n: usize) {
        for i in Self::index(addr).unwrap()..=Self::index(addr + n as u64 - 1).unwrap() {
            if self.ptes[i] & ZERO != 0 {
                self.window.readonly_alias(i, crate::limine::physical(ZERO_PAGE.0.as_ptr() as usize));
            }
        }
    }

    pub(super) fn prime_output(&mut self, addr: u64, n: usize) -> Result<(), &'static str> {
        if n == 0 { return Ok(()); }
        let pages = Self::index(addr).unwrap()..Self::index(addr + n as u64 - 1).unwrap() + 1;
        #[cfg(feature = "native-run")]
        if self.swap.is_some() { self.restore_pages(pages.clone())?; }
        // A copy may straddle distinct grants. Claim backing only for
        // pages that actually need it, never for a shared segment.
        let fresh = |pte| pte & ZERO != 0 || file_copy(pte);
        let mut i = pages.start;
        while i < pages.end {
            if !fresh(self.ptes[i]) {
                #[cfg(feature = "native-run")]
                if super::inherit::writable(self.ptes[i]) { self.unshare(i)?; }
                i += 1;
                continue;
            }
            let first = i;
            while i < pages.end && fresh(self.ptes[i]) { i += 1; }
            self.window.reserve_private(first..i)?;
            for page in first..i {
                if self.ptes[page] & ZERO != 0 { self.make_private(page..page+1); }
                else { self.copy_file_page(page); }
            }
        }
        Ok(())
    }

    fn copy_file_page(&mut self, i: usize) {
        let old = self.ptes[i] & ADDRESS;
        let new = self.window.physical(i);
        let hhdm = crate::limine::hhdm_offset();
        // SAFETY: the original is a read-only page owned by file_maps,
        // the destination is reserved and unpublished. Peers have joined.
        unsafe {
            core::ptr::copy_nonoverlapping((old + hhdm) as *const u8, (new + hhdm) as *mut u8, PAGE);
        }
        self.window.bind(i..i+1);
        self.ptes[i] = new | FILE_WRITE | NX | 7;
        unsafe { asm!("invlpg [{}]", in(reg) BASE + i as u64 * SIZE, options(nostack)) };
    }

    pub(super) fn make_private(&mut self, pages: Range<usize>) {
        self.window.bind_zeroed(pages.clone());
        for i in pages {
            let old = self.ptes[i];
            self.ptes[i] = self.window.physical(i) | (old & (OWNED | ELF_ANON)) | NX | 7;
            if old & 1 != 0 {
                unsafe { asm!("invlpg [{}]", in(reg) BASE + i as u64 * SIZE, options(nostack)) };
            }
        }
    }

    /// Joined broker only. A present, private anonymous page that still
    /// contains all zeros can use the immutable zero page again. Preserve
    /// logical permissions and virtual identity (including parked waits).
    /// Never inspect executable, inaccessible, shared, COW or swapped data.
    #[cfg(feature = "native-run")]
    pub(super) fn reclaim_zeros(&mut self, pages: Range<usize>, limit: usize) -> usize {
        let mut reclaimed = 0;
        let mut run = None;
        let zero = crate::limine::physical(ZERO_PAGE.0.as_ptr() as usize);
        for i in pages.clone() {
            let pte = self.ptes[i];
            let origin = pte & (OWNED | ELF_ANON);
            let eligible = matches!(origin, OWNED | ELF_ANON)
                && pte & (ZERO | super::inherit::COW | NX | 5) == NX | 5;
            if eligible && {
                // SAFETY: the owner has joined all lanes. Only initialized
                // private frames have the above PTEs and a live broker alias.
                let p = self.window.address(i * PAGE) as *const [u64; PAGE / 8];
                unsafe { &*p }.iter().all(|&word| word == 0)
            } {
                let access = if pte & 2 != 0 { MAY_WRITE } else { 0 };
                self.ptes[i] = zero | origin | ZERO | NX | 5 | access;
                run.get_or_insert(i);
                reclaimed += 1;
                if reclaimed == limit {
                    self.window.retire(run.unwrap()..i+1);
                    return reclaimed;
                }
            } else if let Some(first) = run.take() {
                self.window.retire(first..i);
            }
        }
        if let Some(first) = run { self.window.retire(first..pages.end); }
        reclaimed
    }

    /// Restart at the last pressure boundary. Stop after at most 64
    /// conversions, or after 512 resident candidates if we made progress.
    /// On a miss, finish one full rotation before denying the fault: the
    /// only usable frame may be at the far end of a sparse mapping.
    #[cfg(feature = "native-run")]
    pub(super) fn reclaim_pressure(&mut self, compat: bool) {
        let pages = if compat { 0..self.ptes.len() } else { self.anonymous_pages() };
        let start = self.reclaim_cursor.clamp(pages.start, pages.end);
        let mut reclaimed = 0;
        let mut scanned = 0;
        for mut span in [start..pages.end, pages.start..start] {
            while let Some(mut live) = self.window.next_live(span.clone()) {
                live.end = live.end.min(live.start + 64 - reclaimed);
                span.start = live.end;
                scanned += live.len();
                reclaimed += self.reclaim_zeros(live, 64 - reclaimed);
                if reclaimed == 64 || (reclaimed != 0 && scanned >= 512) {
                    self.reclaim_cursor = span.start;
                    return;
                }
            }
        }
    }

    /// Request a bounded scan of a native anonymous mapping. The count is
    /// the number of resident PTEs converted, not a physical free-page delta.
    #[cfg(feature = "native-run")]
    pub(super) fn reclaim_range(&mut self, addr: u64, count: u64) -> i64 {
        if !addr.is_multiple_of(SIZE) || !(1..=512).contains(&count) { return -22; }
        let Some(first) = Self::index(addr) else { return -12 };
        let end = first + count as usize;
        if end > self.ptes.len() || (first..end).any(|i| self.ptes[i] & OWNED == 0) { return -12; }
        self.reclaim_zeros(first..end, count as usize) as i64
    }

    /// Accept only a user data fault on a live reservation. The canonical
    /// zero page is immutable; even a read/write reservation maps it RO.
    pub(super) fn resolve_fault(&mut self, addr: u64, error: u64) -> Result<bool, &'static str> {
        let Some(i) = Self::index(addr) else { return Ok(false) };
        let pte = self.ptes[i];
        let write = error & 2 != 0;
        #[cfg(feature = "native-run")]
        if error == 7 && super::inherit::writable(pte) {
            self.unshare(i)?;
            return Ok(true);
        }
        // Two lanes may have captured a write to the same protected
        // page before the first copy resolved it, including on the stack.
        if error == 7 && pte & (NX | 7) == NX | 7 { return Ok(true); }
        if error == 7 && pte & (OWNED | ZERO) == ZERO && permits(pte, true) {
            self.window.reserve_private(i..i+1)?;
            self.make_private(i..i+1);
            return Ok(true);
        }
        #[cfg(feature = "native-run")]
        if error & !2 == 4 && swapped(pte) && permits(pte, write) {
            self.restore_pages(i..i+1)?;
            return Ok(true);
        }
        if error == 7 && pte & (OWNED | ZERO | FILE_WRITE | NX | 5) == FILE_WRITE | NX | 5 {
            // A simultaneous write may already have copied this page.
            if file_copy(pte) {
                self.window.reserve_private(i..i+1)?;
                self.copy_file_page(i);
            }
            return Ok(true);
        }
        // Two participants can fault on the same absent page, or inside
        // the same fault-around interval. A preceding capture may already
        // have satisfied this access. Never re-zero the new private page.
        if error & !3 == 4 && pte & (OWNED | 5) == OWNED | 5
            && (!write || pte & 2 != 0) { return Ok(true); }
        if error & !3 != 4 || pte & (OWNED | ZERO) != OWNED | ZERO
            || !permits(pte, write) || (error & 1 != 0 && !write) { return Ok(false); }
        // Fault-around for sequential access starts at 64 KiB. Readers
        // share zero pages. Two consecutive private writable pages indicate
        // a read/modify/write stream. A single sparse store isn't enough.
        // Stop at holes, protection changes and previously dirtied pages.
        let sequential = i >= 2 && (i - 2..i)
            .all(|j| self.ptes[j] & (OWNED | ZERO | 7) == OWNED | 7);
        if sequential && i.is_multiple_of(crate::paging::Extent::PAGES)
            && pte == OWNED | ZERO | NX | MAY_WRITE | 4
            && self.zero_run(i, pte, OWNED | NX | 7)
        {
            // Page-out eligibility and resident accounting are observable
            // even before the first eviction. A space with a pager must
            // leave subsequent, untouched extents ineligible for eviction.
            #[cfg(feature = "native-run")]
            if self.swap.is_some() { return Ok(true); }

            // Only extend a stream after hardware recorded writes to
            // every page in the preceding extent. Never populate across
            // a hole, existing backing, permission change or leaf boundary.
            const WIDTH: usize = crate::paging::Extent::PAGES;
            const DIRTY: u64 = 1 << 6;
            const RECENT: u64 = OWNED | DIRTY | 7;
            // Below 32 MiB free, avoid the three speculative extents.
            // Each acquisition still enforces the allocator's hard reserve.
            if i >= WIDTH && crate::paging::available() >= 8192
                && (i-WIDTH..i).all(|j| self.ptes[j] & (RECENT | ZERO) == RECENT)
            {
                for next in (i+WIDTH..(i+4*WIDTH).min((i | 511)+1)).step_by(WIDTH) {
                    if !self.zero_run(next, pte, OWNED | NX | 7) { break; }
                }
            }
            return Ok(true);
        }
        // Never reconstruct the discarded interior of a partially live
        // block merely because the previous two pages are still writable.
        let mut materialize = write || (sequential && i.is_multiple_of(16)
            && pte & MAY_WRITE != 0 && (i..i+16).all(|j| self.ptes[j] & ZERO != 0));
        let limit = if write && !sequential { i + 1 } else { (i | 15) + 1 };
        let mut stop = i;
        while stop < limit.min(self.ptes.len()) {
            let old = self.ptes[stop];
            if old & (OWNED | ZERO | MAY_WRITE | 4) != pte & (OWNED | ZERO | MAY_WRITE | 4) {
                break;
            }
            if !materialize && old & 1 != 0 { break; }
            stop += 1;
        }
        if materialize && self.window.reserve_private(i..stop).is_err() {
            // Speculative neighbours must never cause a fatal fault. Reads
            // still succeed on the shared zero page under memory pressure.
            stop = i + 1;
            materialize = write;
            if write { self.window.reserve_private(i..stop)?; }
        }
        if materialize {
            self.make_private(i..stop);
        } else {
            // x86 does not cache translations for non-present entries.
            let zero = crate::limine::physical(ZERO_PAGE.0.as_ptr() as usize);
            self.ptes.fill(i..stop, pte | zero | 1);
        }
        Ok(true)
    }

    pub(super) fn anonymous_pages(&self) -> Range<usize> {
        let start = self.map_base;
        let end = (start + LIMIT).min(self.stack_base - SIZE);
        ((start - BASE) / SIZE) as usize..((end - BASE) / SIZE) as usize
    }

    fn free_run(&self, range: Range<usize>, count: usize) -> Option<usize> {
        let mut start = range.start;
        while start.checked_add(count)? <= range.end {
            match self.ptes.last_used(start..start + count) {
                Some(i) => start = i + 1,
                None => return Some(start),
            }
        }
        None
    }

    #[cfg(feature = "native-run")]
    pub(super) fn mapping_gap(&self, count: usize) -> Option<usize> {
        let mut region = self.anonymous_pages();
        region.end = region.end.min(((self.stack_floor - BASE) / SIZE) as usize);
        self.free_run(region, count)
    }

    pub(super) fn anonymous_call(&mut self, f: &InterruptFrame) -> i64 {
        let (addr, len, prot) = (f.rdi, f.rsi, f.rdx);
        if len == 0 { return -22; }
        let count = len.div_ceil(SIZE) as usize;
        let mut region = self.anonymous_pages();
        let allocate = f.rax == 40;
        let replace = allocate && f.r10 == 1;
        // A later worker may be placed below a live anonymous mapping.
        // Restrict fresh allocations to the space below all worker guards,
        // but allow the owner to keep using its existing mappings above them.
        if allocate && !replace {
            region.end = region.end.min(((self.stack_floor - BASE) / SIZE) as usize);
        }
        let hint = Self::index(addr).filter(|i| addr.is_multiple_of(SIZE)
            && region.contains(i) && count <= region.end - i);
        if allocate && f.r10 > 1 { return -22; }
        if matches!(f.rax, 40 | 41) && !matches!(prot, 0 | 1 | 3) { return -13; }
        let first = if allocate && !replace {
            hint.filter(|&i| self.ptes.last_used(i..i+count).is_none())
                .or_else(|| self.free_run(region, count))
        } else {
            if !addr.is_multiple_of(SIZE) { return -22; }
            hint.filter(|&i| (i..i+count).all(|j| self.ptes[j] & OWNED != 0))
        };
        let Some(first) = first else { return -12 };
        if allocate && !replace {
            // Both the hint and gap paths proved that every old leaf is
            // zero. Publish the uniform reservation one table at a time.
            if self.prepare_tables(first..first+count).is_err() { return -12; }
            let access = match prot { 0 => 0, 1 => 4, _ => 4 | MAY_WRITE };
            self.ptes.fill(first..first+count, OWNED | ZERO | NX | access);
            return (BASE + first as u64 * SIZE) as i64;
        }
        // Validate the entire interval before changing even its first page.
        // The broker has joined all user contexts on kernel CR3.
        let retire = replace || matches!(f.rax, 42 | 43);
        // A discard is already visiting every leaf. Give readable pages a
        // direct read-only view of the immutable zero page. The first store
        // still checks MAY_WRITE and acquires private backing. Inaccessible
        // pages must stay non-present, including discarded swap entries.
        let discarded = if f.rax == 43 {
            crate::limine::physical(ZERO_PAGE.0.as_ptr() as usize) | 1
        } else { 0 };
        for i in first..first + count {
            let old = self.ptes[i];
            let prot = if f.rax != 43 { prot } else if old & 4 == 0 { 0 }
                else if permits(old, true) { 3 } else { 1 };
            let permissions = if prot == 0 { 0 } else { 4 };
            #[cfg(feature = "native-run")]
            if !retire && old & super::inherit::COW != 0 {
                self.ptes[i] = super::inherit::protect(self.window.physical(i), prot);
                continue;
            }
            if swapped(old) {
                if !retire {
                    self.ptes[i] = OWNED | NX | permissions | (prot & 2);
                    continue;
                }
                #[cfg(feature = "native-run")]
                self.swap.as_mut().expect("swapped page owner").forget(i);
            }
            self.ptes[i] = if f.rax == 42 { 0 }
                else if allocate || f.rax == 43 || old & ZERO != 0 {
                    let read = if permissions != 0 { discarded } else { 0 };
                    OWNED | ZERO | NX | permissions | read | if prot == 3 { MAY_WRITE } else { 0 }
                } else if prot == 0 { OWNED }
                else { self.window.physical(i) | NX | OWNED | 5 | (prot & 2) };
            if old & 1 != 0 && count < 32 {
                unsafe { asm!("invlpg [{}]", in(reg) BASE + i as u64 * SIZE, options(nostack)) };
            }
        }
        if retire {
            self.window.retire(first..first + count);
            if f.rax == 42 { self.trim_tables(first..first + count); }
        } else if !allocate && count >= 32 {
            // AP slices have joined. Only the BSP may still cache this root.
            unsafe { asm!("mov {tmp}, cr3", "mov cr3, {tmp}", tmp = out(reg) _, options(nostack)) };
        }
        if allocate { (BASE + first as u64 * SIZE) as i64 } else { 0 }
    }
}
