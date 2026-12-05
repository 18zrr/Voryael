//! Private, non-executable anonymous pages for the native garbage collector.
//! A software PTE bit identifies pages this interface is allowed to change.
use super::{stack_address, zen_threads, Space, BASE, NX, PAGE};
use crate::interrupt::InterruptFrame;
use core::{arch::asm, ops::Range};

const OWNED: u64 = 1 << 9;
const LIMIT: u64 = 128 * 1024 * 1024;
const SIZE: u64 = PAGE as u64;

impl Space {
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
        for i in first..first + count {
            let pointer = (self.backing + i * PAGE) as *mut u8;
            if allocate || f.rax == 43 { unsafe { pointer.write_bytes(0, PAGE) }; }
            if f.rax == 42 {
                self.ptes[i] = 0;
            } else if allocate || f.rax == 41 {
                self.ptes[i] = match prot {
                    0 => OWNED, // reserved, not present
                    _ => crate::limine::physical(pointer as usize)
                        | NX | OWNED | 5 | (prot & 2),
                };
            }
            unsafe { asm!("invlpg [{}]", in(reg) BASE + i as u64 * SIZE, options(nostack)) };
        }
        if allocate { (BASE + first as u64 * SIZE) as i64 } else { 0 }
    }
}
