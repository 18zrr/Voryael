//! Private, non-executable anonymous pages for the native garbage collector.
//! A software PTE bit identifies pages this interface is allowed to change.
use super::{stack_address, zen_threads, Space, BASE, NX, PAGE};
use crate::interrupt::InterruptFrame;
use core::{arch::asm, ops::Range};

const OWNED: u64 = 1 << 9;
const ZERO: u64 = 1 << 10;
const MAY_WRITE: u64 = 1 << 11;
#[repr(align(4096))]
struct ZeroPage([u8; PAGE]);
static ZERO_PAGE: ZeroPage = ZeroPage([0; PAGE]);
const LIMIT: u64 = 128 * 1024 * 1024;
const SIZE: u64 = PAGE as u64;

pub(super) fn permits(pte: u64, write: bool) -> bool {
    if pte & (OWNED | ZERO) == OWNED | ZERO {
        pte & 4 != 0 && (!write || pte & MAY_WRITE != 0)
    } else {
        let mask = if write { 7 } else { 5 };
        pte & mask == mask
    }
}

impl Space {
    pub(super) fn prime_input(&self, addr: u64, n: usize) {
        for i in Self::index(addr).unwrap()..=Self::index(addr + n as u64 - 1).unwrap() {
            if self.ptes[i] & ZERO != 0 {
                self.window.zero_alias(i, crate::limine::physical(ZERO_PAGE.0.as_ptr() as usize));
            }
        }
    }

    pub(super) fn prime_output(&mut self, addr: u64, n: usize) -> Result<(), &'static str> {
        if n == 0 { return Ok(()); }
        let pages = Self::index(addr).unwrap()..Self::index(addr + n as u64 - 1).unwrap() + 1;
        if self.ptes[pages.clone()].iter().any(|pte| pte & ZERO != 0) {
            self.window.reserve(pages.clone())?;
            for i in pages {
                if self.ptes[i] & ZERO != 0 { self.make_private(i..i+1); }
            }
        }
        Ok(())
    }

    fn make_private(&mut self, pages: Range<usize>) {
        self.window.bind_zeroed(pages.clone());
        for i in pages {
            let old = self.ptes[i];
            self.ptes[i] = self.window.physical(i) | OWNED | NX | 7;
            if old & 1 != 0 {
                unsafe { asm!("invlpg [{}]", in(reg) BASE + i as u64 * SIZE, options(nostack)) };
            }
        }
    }

    /// Accept only a user data fault on a live reservation. The canonical
    /// zero page is immutable; even a read/write reservation maps it RO.
    pub(super) fn resolve_zero(&mut self, addr: u64, error: u64) -> Result<bool, &'static str> {
        let Some(i) = Self::index(addr) else { return Ok(false) };
        let pte = self.ptes[i];
        let write = error & 2 != 0;
        if error & !3 != 4 || pte & (OWNED | ZERO) != OWNED | ZERO
            || !permits(pte, write) || (error & 1 != 0 && !write) { return Ok(false); }
        // Fault-around for sequential access, bounded to 64 KiB. Readers
        // share zero pages. A read immediately after a private writable
        // page anticipates read/modify/write, but only on a writable run.
        // Stop at holes, protection changes and previously dirtied pages.
        let sequential = i > 0 && self.ptes[i - 1] & (OWNED | ZERO | 7) == OWNED | 7;
        let mut materialize = write || (sequential && pte & MAY_WRITE != 0);
        let limit = if write && !sequential { i + 1 } else { i + 16 };
        let mut stop = i;
        while stop < limit.min(self.ptes.len()) {
            let old = self.ptes[stop];
            if old & (OWNED | ZERO | MAY_WRITE | 4) != pte & (OWNED | ZERO | MAY_WRITE | 4) {
                break;
            }
            if !materialize && old & 1 != 0 { break; }
            stop += 1;
        }
        if materialize && self.window.reserve(i..stop).is_err() {
            // Speculative neighbours must never cause a fatal fault. Reads
            // still succeed on the shared zero page under memory pressure.
            stop = i + 1;
            materialize = write;
            if write { self.window.reserve(i..stop)?; }
        }
        if materialize {
            self.make_private(i..stop);
        } else {
            // x86 does not cache translations for non-present entries.
            let zero = crate::limine::physical(ZERO_PAGE.0.as_ptr() as usize);
            self.ptes[i..stop].fill(pte | zero | 1);
        }
        Ok(true)
    }

    fn anonymous_pages(&self) -> Range<usize> {
        let start = self.heap_limit;
        let end = (start + LIMIT).min(stack_address() - SIZE);
        ((start - BASE) / SIZE) as usize..((end - BASE) / SIZE) as usize
    }

    fn free_run(&self, range: Range<usize>, count: usize) -> Option<usize> {
        let mut start = range.start;
        while start.checked_add(count)? <= range.end {
            match self.ptes[start..start + count].iter().rposition(|pte| *pte != 0) {
                Some(i) => start += i + 1,
                None => return Some(start),
            }
        }
        None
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
            region.end = region.end.min(((zen_threads::stack_floor() - BASE) / SIZE) as usize);
        }
        let hint = Self::index(addr).filter(|i| addr.is_multiple_of(SIZE)
            && region.contains(i) && count <= region.end - i);
        if allocate && f.r10 > 1 { return -22; }
        if matches!(f.rax, 40 | 41) && !matches!(prot, 0 | 1 | 3) { return -13; }
        let first = if allocate && !replace {
            hint.filter(|&i| self.ptes[i..i+count].iter().all(|p| *p == 0))
                .or_else(|| self.free_run(region, count))
        } else {
            if !addr.is_multiple_of(SIZE) { return -22; }
            hint.filter(|&i| self.ptes[i..i+count].iter().all(|pte| pte & OWNED != 0))
        };
        let Some(first) = first else { return -12 };
        // Validate the entire interval before changing even its first page.
        // The native trap gate masks interrupts for the duration of this call.
        let retire = replace || matches!(f.rax, 42 | 43);
        for i in first..first + count {
            let old = self.ptes[i];
            let prot = if f.rax != 43 { prot } else if old & 4 == 0 { 0 }
                else if old & (2 | MAY_WRITE) != 0 { 3 } else { 1 };
            let permissions = if prot == 0 { 0 } else { 4 };
            self.ptes[i] = if f.rax == 42 { 0 }
                else if allocate || f.rax == 43 || old & ZERO != 0 {
                    OWNED | ZERO | NX | permissions | if prot == 3 { MAY_WRITE } else { 0 }
                } else if prot == 0 { OWNED }
                else { self.window.physical(i) | NX | OWNED | 5 | (prot & 2) };
            if old & 1 != 0 && count < 32 {
                unsafe { asm!("invlpg [{}]", in(reg) BASE + i as u64 * SIZE, options(nostack)) };
            }
        }
        if retire {
            self.window.retire(first..first + count);
        } else if !allocate && count >= 32 {
            // AP slices have joined. Only the BSP may still cache this root.
            unsafe { asm!("mov {tmp}, cr3", "mov cr3, {tmp}", tmp = out(reg) _, options(nostack)) };
        }
        if allocate { (BASE + first as u64 * SIZE) as i64 } else { 0 }
    }
}
