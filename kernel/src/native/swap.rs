//! Optional anonymous paging on a persistent private ext4 volume. All
//! filesystem work runs on the joined broker, never on a trap stack.
//! Disk slots contain ciphertext only. The key, authentication tags and
//! monotonically assigned nonces exist only in this address space's owner.
use super::{anonymous::{swapped, OWNED, ZERO}, window::{Leaves, Window}, Space, NX, PAGE};
use crate::{cpu, diagnostics as log, fs, interrupt, paging::{self, Extent}};
use alloc::vec::Vec;
use core::{ops::Range, sync::atomic::{AtomicBool, Ordering::*}};
use voryael_storage::{vfs::SwapFile, FsError};
use zeroize::{Zeroize, Zeroizing};
#[path = "paging_key.rs"]
mod paging_key;
use paging_key::{Key, Record};
mod index;
use index::Index;

const BATCH: usize = 16;
const WATERMARK: usize = Extent::RESERVE + 1024;
const ACCESSED: u64 = 1 << 5;
pub(super) const READ_ERROR: &str = "swap read failed";
static RETIRED: AtomicBool = AtomicBool::new(false);

pub(super) struct Pager {
    mount: fs::AccountLease,
    file: Option<SwapFile>,
    key: Key,
    records: Index<Record>,
    slots: Index<u16>, // one-based slot numbers indexed relative to map_base
    io: Zeroizing<Vec<u8>>,
    base: usize,
    clock: usize,
    used: usize,
    first_free: usize,
    trimmed: bool,
    automatic: bool,
    written: usize,
    restored: usize,
}

/// Reap in task context, including when a window was closed under WM.
/// A dismounted volume performs its own final cleanup under exclusive ownership.
pub(crate) fn reap() {
    if !RETIRED.load(Acquire) || cpu::pinned() || !interrupt::interrupts_enabled() { return; }
    if !RETIRED.swap(false, AcqRel) { return; }
    match fs::volume(|vol| vol.reap_swap()) {
        Ok(n) => {
            log::serial_puts("[swap] released files=");
            log::serial_put_dec(n as u64);
            log::serial_puts("\n");
        }
        Err(_) => log::serial_puts("[swap] cleanup deferred until unmount\n"),
    }
}

impl Drop for Pager {
    fn drop(&mut self) {
        if self.file.take().is_some() {
            RETIRED.store(true, Release);
            log::serial_puts("[swap] pages written=");
            log::serial_put_dec(self.written as u64);
            log::serial_puts(" restored=");
            log::serial_put_dec(self.restored as u64);
            log::serial_puts("\n");
        }
    }
}

fn eligible(pte: u64) -> bool {
    pte & (OWNED | ZERO | super::inherit::COW | NX | 5) == OWNED | NX | 5
}

impl Pager {
    fn new(limit: usize, region: Range<usize>) -> Result<Self, &'static str> {
        let mount = fs::account_lease().map_err(|_| "no account volume")?;
        if !mount.allows_paging() { return Err("requires a persistent account disk"); }
        let mut key = Zeroizing::new([0u8; 32]);
        crate::random::fill(&mut *key)?;
        Ok(Self {
            mount, file: None, key: Key::new(&key),
            records: Index::new(limit.min(region.len()))?, slots: Index::new(region.len())?,
            io: Zeroizing::new(Vec::new()), base: region.start, clock: region.start,
            used: 0, first_free: 0, trimmed: false, automatic: true, written: 0, restored: 0,
        })
    }

    fn slot(&self, page: usize) -> usize {
        let slot = usize::from(self.slots.get(page - self.base)) - 1;
        let record = self.records.get(slot);
        assert_eq!(record.page, page);
        assert_ne!(record.serial, 0);
        slot
    }

    pub(super) fn forget(&mut self, page: usize) {
        let slot = self.slot(page);
        self.records.remove(slot);
        self.first_free = self.first_free.min(slot);
        self.slots.remove(page - self.base);
        self.used -= 1;
        if self.used == 0 { self.io = Zeroizing::new(Vec::new()); }
    }

    fn evict(&mut self, window: &mut Window, ptes: &mut Leaves, pages: Range<usize>) -> Result<(), i64> {
        let n = pages.len();
        if n == 0 || n > BATCH || pages.start < self.base || pages.end > self.base + self.slots.len()
            || !pages.clone().all(|i| eligible(ptes[i])) { return Err(-22); }
        if cpu::pinned() || !interrupt::interrupts_enabled() { return Err(-11); }
        // A series of individual page-ins can leave plenty of space but
        // no contiguous run. Reserve only vacant slots, in physical order.
        // Neither the cursor nor any PTE changes until all runs succeed.
        if self.records.len() - self.used < n { return Err(-28); }
        let mut slots = [0; BATCH];
        let mut cursor = self.first_free;
        for slot in &mut slots[..n] {
            while self.records.get(cursor).serial != 0 { cursor += 1; }
            *slot = cursor;
            cursor += 1;
        }
        let mut pending = [Record::default(); BATCH];
        if let Err(e) = self.write(window, pages.clone(), &slots[..n], &mut pending[..n]) {
            for (page, &slot) in pages.zip(&slots) {
                self.records.release_empty(slot);
                self.slots.release_empty(page - self.base);
            }
            self.io.as_mut_slice().zeroize();
            if self.used == 0 { self.io = Zeroizing::new(Vec::new()); }
            return Err(e);
        }
        // All metadata and I/O space are now reserved. No fallible
        // operation between publishing ownership and unbinding.
        for (i, page) in pages.clone().enumerate() {
            self.records.publish(slots[i], pending[i]);
            self.slots.publish(page - self.base, (slots[i] + 1) as u16);
            ptes[page] = NX | OWNED | (ptes[page] & 6);
        }
        window.retire(pages);
        self.used += n;
        self.first_free = cursor;
        self.written += n;
        Ok(())
    }

    fn write(&mut self, window: &Window, pages: Range<usize>, slots: &[usize],
             pending: &mut [Record]) -> Result<(), i64> {
        let n = pages.len();
        for (page, &slot) in pages.clone().zip(slots) {
            self.records.reserve(slot)?;
            self.slots.reserve(page - self.base)?;
        }
        // Retain at least one full page while any slot is occupied. A
        // mandatory restore never needs to grow this staging buffer.
        let additional = (n * PAGE).saturating_sub(self.io.len());
        if additional != 0 {
            self.io.try_reserve_exact(additional).map_err(|_| -12i64)?;
            self.io.resize(n * PAGE, 0);
        }
        if self.file.is_none() {
            self.file = Some(self.mount.apply(|v, _| v.create_swap()).map_err(storage_error)?);
        }
        let bytes = &mut self.io[..n * PAGE];
        for (i, page) in pages.enumerate() {
            let dst = &mut bytes[i * PAGE..(i + 1) * PAGE];
            // SAFETY: a present, private anonymous PTE has a bound alias.
            // All user lanes are stopped and io never aliases that window.
            unsafe {
                core::ptr::copy_nonoverlapping(window.address(page * PAGE) as *const u8, dst.as_mut_ptr(), PAGE);
            }
            pending[i] = self.key.seal(page, slots[i], dst)?;
        }
        let file = self.file.as_ref().unwrap();
        self.mount.apply(|v, _| {
            let mut start = 0;
            while start < n {
                let mut end = start + 1;
                while end < n && slots[end] == slots[end - 1] + 1 { end += 1; }
                v.write_swap(file, slots[start], &bytes[start * PAGE..end * PAGE])?;
                start = end;
            }
            Ok(())
        }).map_err(storage_error)
    }

    fn restore(&mut self, window: &mut Window, ptes: &mut Leaves, first: usize) -> Result<(), &'static str> {
        if cpu::pinned() || !interrupt::interrupts_enabled() { return Err("page-in requires broker"); }
        let slot = self.slot(first);
        let mut count = 1;
        let max = (self.io.len() / PAGE).min(paging::available().saturating_sub(Extent::RESERVE));
        while count < max && slot + count < self.records.len() {
            let next = self.records.get(slot + count);
            if next.serial == 0 || next.page != first + count || ptes[next.page] & 4 == 0 { break; }
            count += 1;
        }
        let file = self.file.as_ref().ok_or(READ_ERROR)?;
        // Only the requested page is mandatory. Do not lose a valid
        // page to an I/O failure in a speculative neighbour.
        loop {
            let bytes = &mut self.io[..count * PAGE];
            if self.mount.apply(|v, _| v.read_swap(file, slot, bytes)).is_ok() { break; }
            bytes.zeroize();
            if count == 1 { return Err(READ_ERROR); }
            count = 1;
        }
        let bytes = &mut self.io[..count * PAGE];
        for i in 0..count {
            let record = self.records.get(slot + i);
            if !self.key.open(&record, first + i, slot + i, &mut bytes[i * PAGE..(i + 1) * PAGE]) {
                if i == 0 {
                    bytes.zeroize();
                    return Err(READ_ERROR);
                }
                // Leave the failed page on disk with its original tag.
                // An access to that page still has to authenticate it.
                count = i;
                break;
            }
        }
        // Speculative neighbours may be left on disk if memory is scarce.
        if window.reserve_private(first..first + count).is_err() {
            count = 1;
            if let Err(e) = window.reserve_private(first..first + 1) {
                bytes.zeroize();
                return Err(e);
            }
        }
        window.bind(first..first + count);
        // SAFETY: reserved disjoint backing, mapped for the broker only.
        // No PTE becomes user-accessible before authentication and copying.
        unsafe {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), window.address(first * PAGE) as *mut u8, count * PAGE);
        }
        bytes.zeroize();
        for page in first..first + count {
            ptes[page] = NX | OWNED | window.physical(page) | 1 | (ptes[page] & 6);
            self.forget(page);
        }
        self.restored += count;
        Ok(())
    }
}

fn storage_error(err: FsError) -> i64 {
    if err == FsError::DiskFull { -28 } else { -5 }
}

impl Space {
    pub(super) fn enable_swap(&mut self, limit: usize) {
        if limit == 0 { return; }
        match Pager::new(limit, self.anonymous_pages()) {
            Ok(pager) => {
                log::serial_puts("[swap] encrypted ext4 slots=");
                log::serial_put_dec(pager.records.len() as u64);
                log::serial_puts("\n");
                self.swap = Some(pager);
            }
            Err(reason) => {
                log::serial_puts("[swap] disabled: ");
                log::serial_puts(reason);
                log::serial_puts("\n");
            }
        }
    }

    pub(super) fn swapped_pages(&self) -> usize { self.swap.as_ref().map_or(0, |p| p.used) }

    pub(super) fn low_memory(&self) -> bool {
        self.swap.as_ref().is_some_and(|p| p.automatic && p.used < p.records.len())
            && paging::available() < WATERMARK
    }

    /// Two-pass clock, using the x86 accessed bit. A cleared bit is
    /// observed on the next CR3 load. Exclude the current fault and never
    /// evict a file, stack, guard, heap, shared or untouched reservation.
    pub(super) fn trim_private(&mut self, fault: u64) {
        let Some(p) = self.swap.as_mut() else { return };
        if !p.trimmed {
            crate::allocator::reclaim();
            fs::reclaim_clean();
            p.trimmed = true;
            if paging::available() >= WATERMARK { return; }
        }
        let avoid = Self::index(fault);
        let end = p.base + p.slots.len();
        for _ in 0..2 * p.slots.len() {
            let first = p.clock;
            p.clock = if first + 1 == end { p.base } else { first + 1 };
            if Some(first) == avoid || !eligible(self.ptes[first]) { continue; }
            if self.ptes[first] & ACCESSED != 0 {
                self.ptes[first] &= !ACCESSED;
                continue;
            }
            let free = (p.records.len() - p.used).min(BATCH);
            if free == 0 { return; }
            let mut stop = first + 1;
            while stop < end && stop - first < free && Some(stop) != avoid
                && eligible(self.ptes[stop]) && self.ptes[stop] & ACCESSED == 0 { stop += 1; }
            if p.evict(&mut self.window, &mut self.ptes, first..stop).is_err() {
                p.automatic = false;
                log::serial_puts("[swap] eviction refused; resident pages retained\n");
            }
            p.clock = if stop == end { p.base } else { stop };
            break;
        }
    }

    pub(super) fn page_out(&mut self, addr: u64, count: u64) -> i64 {
        let Some(pager) = self.swap.as_mut() else { return -95 };
        let Some(first) = Self::index(addr) else { return -22 };
        if !addr.is_multiple_of(PAGE as u64) || !(1..=BATCH as u64).contains(&count) { return -22; }
        pager.evict(&mut self.window, &mut self.ptes, first..first + count as usize)
            .map_or_else(|e| e, |()| count as i64)
    }

    pub(super) fn restore_pages(&mut self, pages: Range<usize>) -> Result<(), &'static str> {
        for i in pages {
            if swapped(self.ptes[i]) {
                self.swap.as_mut().ok_or(READ_ERROR)?.restore(&mut self.window, &mut self.ptes, i)?;
            }
        }
        Ok(())
    }
}
