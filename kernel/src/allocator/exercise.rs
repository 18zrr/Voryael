//! Development-only boot gate: actual mappings, cross-CPU transfer, huge
//! leaves, aligned tails, failed reservations, shootdown and frame recovery.
use super::{committed, huge_pages, reclaim, used};
use crate::{cpu, diagnostics as log, limine, paging, smp};
use alloc::vec::Vec;
use core::alloc::Layout;

const PAGE: usize = paging::PAGE_SIZE;

#[derive(Default)]
struct Batch {
    small: Vec<Vec<u8>>,
    mapped: Vec<u8>,
    tag: u8,
}

fn fill(batch: &mut Batch) {
    let tag = cpu::slot() as u8 + 1;
    batch.tag = tag;
    for i in 1..=96 {
        batch.small.push(alloc::vec![tag; i * 127]);
    }
    batch.mapped.resize((2 << 20) + (tag as usize * PAGE) + 1, tag);
    for off in (0..batch.mapped.len()).step_by(PAGE) {
        let p = batch.mapped.as_ptr().wrapping_add(off);
        let alias = (limine::physical(p as usize) + limine::hhdm_offset()) as *const u8;
        // SAFETY: the loan owns this live allocation and does not mutate it.
        assert_eq!(unsafe { alias.read_volatile() }, tag);
    }
}

pub(crate) fn test() {
    smp::exercise_joins();
    reclaim();
    let before = (paging::available(), used(), committed(), huge_pages());
    let mask = smp::online_mask();
    let cpus = mask.count_ones() as usize;
    let mut batches: [Batch; cpu::LIMIT] = core::array::from_fn(|_| Batch::default());
    smp::on_cpus(&mut batches, mask, fill);
    batches[..cpus].rotate_left(1);
    smp::on_cpus(&mut batches, mask, |batch| {
        assert_eq!(batch.tag as usize, (cpu::slot() + 1) % cpus + 1);
        assert!(batch.mapped.iter().all(|&b| b == batch.tag));
        assert!(batch.small.iter().flatten().all(|&b| b == batch.tag));
        *batch = Batch::default();
    });
    reclaim();
    assert_eq!(before, (paging::available(), used(), committed(), huge_pages()));
    // Exceed the previous installed heap ceiling in one allocation. Never
    // publish a partial mapping if pressure prevents even the final page.
    let layout = Layout::from_size_align((192 << 20) + PAGE, 4 << 20).unwrap();
    let huge;
    unsafe {
        let ptr = alloc::alloc::alloc(layout);
        assert!(!ptr.is_null() && (ptr as usize).is_multiple_of(layout.align()));
        for i in (0..layout.size()).step_by(PAGE) {
            ptr.add(i).write_volatile((i / PAGE) as u8);
        }
        huge = huge_pages() - before.3;
        assert!(huge > 0);
        for i in (0..layout.size()).step_by(PAGE) {
            assert_eq!(ptr.add(i).read_volatile(), (i / PAGE) as u8);
        }
        alloc::alloc::dealloc(ptr, layout);
    }
    reclaim();
    assert_eq!(before, (paging::available(), used(), committed(), huge_pages()));
    let mut impossible = Vec::<u8>::new();
    assert!(impossible.try_reserve_exact((before.0 + 1) * PAGE).is_err());
    assert_eq!(before, (paging::available(), used(), committed(), huge_pages()));
    log::serial_puts("[memory] heap restored: CPUs=");
    log::serial_put_dec(cpus as u64);
    log::serial_puts(" huge=");
    log::serial_put_dec(huge as u64);
    log::serial_puts(" free=");
    log::serial_put_dec(before.0 as u64);
    log::serial_puts("\n");
}

#[derive(Default)]
struct Sample {
    bytes: Vec<u8>,
    tag: u8,
}

impl Sample {
    fn check(&self) {
        if self.bytes.is_empty() { return; }
        assert_eq!(self.bytes.last(), Some(&self.tag));
        for i in (0..self.bytes.len()).step_by(PAGE) {
            assert_eq!(self.bytes[i], self.tag);
        }
    }

    fn replace(&mut self, n: usize, tag: u8) {
        self.check();
        // Free on the current CPU, usually different from the allocating
        // one. Other slots remain live, including through TLB retirement.
        *self = Self { bytes: alloc::vec![tag; n], tag };
    }
}

#[derive(Default)]
struct Retained {
    small: [Sample; 8],
    mapped: [Sample; 2],
    visits: usize,
    previous: usize,
}

/// Repeated short loans interspersed with real slab, fragmented mapping,
/// guard and shootdown work. Validate data on the *next* owner. The BSP
/// periodically halts between rounds to force the sleeping-AP path too.
pub(crate) fn soak(rounds: usize) {
    let mask = smp::online_mask();
    let n = mask.count_ones() as usize;
    reclaim();
    let before = (paging::available(), used(), committed(), huge_pages());
    let (loans, direct) = smp::handoffs();
    let mut slots: [Retained; cpu::LIMIT] = core::array::from_fn(|_| Retained::default());
    for r in 0..rounds {
        smp::on_cpus(&mut slots, mask, |slot| {
            let here = cpu::slot();
            assert_eq!(slot.visits, r);
            if r != 0 { assert_eq!(slot.previous, (here + 1) % n); }
            slot.visits += 1;
            slot.previous = here;
            let seed = (r + 37 * here).wrapping_mul(0x9e37_79b9);
            let tag = (seed % 251 + 1) as u8;
            let len = match r % 4 {
                0 => 1 + seed % 512,
                1 => 513 + seed % 3584,
                2 => 4097 + seed % 16384,
                _ => 1 + seed % (128 << 10),
            };
            slot.small[r % 8].replace(len, tag);
            if r % 8 == 0 {
                let i = (r / 8) % 2;
                let size = if (r / 8 + here) % 11 == 0 { 2 << 20 } else { 128 << 10 };
                slot.mapped[i].replace(size + 1 + seed % (32 * PAGE), tag);
            }
        });
        slots[..n].rotate_left(1);
        if r % 16 == 15 { reclaim(); }
        if r % 128 == 127 {
            let previous = crate::timer::ticks();
            crate::task::idle_until_event(|| crate::timer::ticks() != previous);
        }
    }
    smp::on_cpus(&mut slots, mask, |slot| {
        assert_eq!(slot.visits, rounds);
        for s in slot.small.iter().chain(&slot.mapped) { s.check(); }
        *slot = Retained::default();
    });
    reclaim();
    assert_eq!(before, (paging::available(), used(), committed(), huge_pages()));
    let (total, skipped) = smp::handoffs();
    assert_eq!(total - loans, ((rounds + 1) * (n - 1)) as u64);
    assert!(skipped - direct <= total - loans);
    log::serial_puts(&alloc::format!(
        "[memory] soak rounds={rounds} CPUs={n} remote={} direct={} restored={} live={} committed={} huge={}\n",
        total - loans, skipped - direct, before.0, before.1, before.2, before.3));
}
