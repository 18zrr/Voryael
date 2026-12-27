//! Disjoint banks of whole buddy zones. Each CPU prefers a different bank,
//! but there is no per-CPU reservation: any caller can use every free zone.
use super::buddy::{Buddy, Zone, ORDER};
use crate::sync::SpinLock;
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[repr(align(64))]
struct Bank<'a> {
    frames: SpinLock<Buddy<'a>>,
    // An unrestricted miss at order k rules out k and larger until a free.
    unavailable: AtomicUsize,
}

pub(super) struct Pool<'a, const N: usize> {
    banks: [Bank<'a>; N],
    populated: AtomicUsize,
    free: AtomicUsize,
}

// Keep the owner with the page, including across CPU handoff and COW.
// Only Frame, PageRun and Extent expose allocations outside paging.
pub(super) struct Token {
    pub(super) page: usize,
    bank: u16,
    zone: u16,
    order: u8,
}

impl<'a, const N: usize> Pool<'a, N> {
    pub(super) const fn new() -> Self {
        assert!(N > 0 && N <= u16::MAX as usize);
        Self {
            banks: [const { Bank {
                frames: SpinLock::new(Buddy::new(&mut [])),
                unavailable: AtomicUsize::new(ORDER + 1),
            } }; N],
            populated: AtomicUsize::new(0),
            free: AtomicUsize::new(0),
        }
    }

    /// BSP only, before publishing the pool. Divide the metadata, not the
    /// address space: sparse holes consume no trees and no buddy is split.
    pub(super) fn populate(&self, mut zones: &'a mut [Zone], feed: impl FnOnce(&mut dyn FnMut(usize, usize))) {
        assert!(zones.len() <= u16::MAX as usize);
        let mut banks: [Buddy<'a>; N] = core::array::from_fn(|i| {
            let count = zones.len().div_ceil(N - i);
            Buddy::new(zones.split_off_mut(..count).unwrap())
        });
        let mut index = 0;
        let mut last = 0;
        feed(&mut |mut start, end| {
            if start < last || start >= end { return; }
            last = end;
            while index < N {
                start = banks[index].add(start, end);
                if start == end { break; }
                index += 1;
            }
        });
        // add() fills a prefix of banks, possibly shorter than the CPU
        // count on small machines. Keep empty metadata out of the rotation.
        let populated = banks.iter().take_while(|b| b.available() != 0).count();
        let mut total = 0;
        for (bank, frames) in self.banks.iter().zip(banks) {
            total += frames.available();
            *bank.frames.lock() = frames;
        }
        self.populated.store(populated, Relaxed);
        self.free.store(total, Relaxed);
    }

    pub(super) fn capacity(&self) -> usize {
        self.banks.iter().map(|b| b.frames.with_irqs_masked(|f| f.capacity())).sum()
    }

    pub(super) fn available(&self) -> usize { self.free.load(Relaxed) }

    /// Hold only one leaf lock. The atomic count admits a run against the
    /// global reserve while its bank is locked; the bank lock publishes
    /// page contents and references.
    pub(super) fn take(&self, preferred: usize, order: usize, ceiling: usize, reserve: usize) -> Option<Token> {
        if order > ORDER { return None; }
        let pages = 1 << order;
        if self.available() < reserve.checked_add(pages)? { return None; }
        let count = self.populated.load(Relaxed);
        if count == 0 { return None; }
        let start = if preferred < count { preferred } else { preferred % count };
        // A preempted vCPU can stall a whole FIFO. Prefer an unlocked
        // bank, then queue normally if contention was the only obstacle.
        // A busy low DMA bank must not turn into a false allocation failure.
        for wait in [false, true] {
            let mut busy = false;
            for i in (start..count).chain(0..start) {
                let bank = &self.banks[i];
                if order >= bank.unavailable.load(Relaxed) { continue; }
                let token = crate::interrupt::without_interrupts(|| {
                    let mut frames = if wait {
                        bank.frames.lock()
                    } else if let Some(guard) = bank.frames.try_lock() {
                        guard
                    } else {
                        busy = true;
                        return None;
                    };
                    let Some((zone, page)) = frames.take(order, ceiling) else {
                        if ceiling == usize::MAX {
                            bank.unavailable.fetch_min(order, Relaxed);
                        }
                        return None;
                    };
                    if reserve == 0 {
                        self.free.fetch_sub(pages, Relaxed);
                    } else if self.free.try_update(Relaxed, Relaxed, |free| {
                        free.checked_sub(pages).filter(|left| *left >= reserve)
                    }).is_err() {
                        frames.release((zone, page), order);
                        return None;
                    }
                    *frames.refs(zone, page) = 1;
                    Some(Token { page, bank: i as u16, zone: zone as u16, order: order as u8 })
                });
                if token.is_some() { return token; }
            }
            if !busy { break; }
        }
        None
    }

    pub(super) fn exclusive(&self, token: &mut Token) -> bool {
        self.banks[token.bank as usize].frames.with_irqs_masked(|frames| {
            *frames.refs(token.zone as usize, token.page) == 1
        })
    }

    /// Consume an exclusive run and return independent, initially unshared
    /// page tokens. Physical addresses and bank ownership stay unchanged.
    pub(super) fn split<const COUNT: usize>(&self, token: Token) -> [Token; COUNT] {
        assert_eq!(COUNT, 1 << token.order);
        self.banks[token.bank as usize].frames.with_irqs_masked(|frames| {
            frames.split(token.zone as usize, token.page, token.order as usize);
        });
        core::array::from_fn(|i| Token { page: token.page + i, order: 0, ..token })
    }

    pub(super) fn share(&self, token: &Token) -> Option<Token> {
        assert_eq!(token.order, 0);
        self.banks[token.bank as usize].frames.with_irqs_masked(|frames| {
            let refs = frames.refs(token.zone as usize, token.page);
            *refs = refs.checked_add(1)?;
            Some(Token { ..*token })
        })
    }

    pub(super) fn release(&self, token: &Token) {
        let bank = &self.banks[token.bank as usize];
        bank.frames.with_irqs_masked(|frames| {
            let refs = frames.refs(token.zone as usize, token.page);
            *refs = refs.checked_sub(1).expect("invalid frame reference");
            if *refs == 0 {
                frames.release((token.zone as usize, token.page), token.order as usize);
                bank.unavailable.store(ORDER + 1, Relaxed);
                self.free.fetch_add(1 << token.order, Relaxed);
            }
        });
    }
}

#[test]
fn busy_bank_allows_progress_and_remains_eligible_for_dma() {
    extern crate std;
    let mut zones = [const { Zone::EMPTY }; 2];
    let pool = Pool::<4>::new();
    pool.populate(&mut zones, |add| add(1024, 3072));
    std::thread::scope(|s| {
        let held = pool.banks[0].frames.lock();
        let (tx, rx) = std::sync::mpsc::channel();
        let pool = &pool;
        s.spawn(move || {
            let high = pool.take(0, 0, usize::MAX, 0).unwrap();
            tx.send(high.page).unwrap();
            let low = pool.take(0, 0, 2048, 0).unwrap();
            assert_eq!(low.page, 1024);
            pool.release(&low);
            pool.release(&high);
        });
        let page = rx.recv_timeout(std::time::Duration::from_secs(5));
        drop(held);
        assert_eq!(page.unwrap(), 2048);
    });
    assert_eq!(pool.available(), 2048);
}
