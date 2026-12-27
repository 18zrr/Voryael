//! Translation tables owned by one requester. Never expose a partial grant
//! or free a detached branch while a hardware walk can still reference it.
use super::{entry, load, store, zero_table, Frame, Function, Result, ADDRESS};
use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};

struct Branch {
    frame: Frame,
    parent: usize,
    slot: usize,
    flags: usize,
    detached: bool,
}

pub(super) struct Domain {
    pub device: Function,
    pub id: usize,
    pub root: Frame,
    pub pages: usize,
    levels: usize,
    amd: bool,
    // Parents precede children, including after post-invalidation retain().
    branches: Vec<Branch>,
}

impl Domain {
    pub fn new(device: Function, id: usize, levels: usize, amd: bool) -> Result<Self> {
        Ok(Self {
            device, id, levels, amd, root: zero_table()?, pages: 0, branches: Vec::new(),
        })
    }

    pub fn tables(&self) -> usize { self.branches.len() + 1 }

    fn flags(&self, level: usize) -> usize {
        if self.amd { super::amd::translation(level) } else { 3 }
    }

    fn prepare(&mut self, first: usize, end: usize, start: usize) -> Result<()> {
        for addr in (first..end).step_by(4096) {
            let mut parent = self.root.physical();
            for level in (1..self.levels).rev() {
                let slot = (addr >> (12 + 9 * level)) & 511;
                let live = load(entry(parent, slot));
                if live & 1 != 0 {
                    parent = live & ADDRESS;
                } else if let Some(b) = self.branches[start..].iter().find(|b|
                    b.parent == parent && b.slot == slot)
                {
                    parent = b.frame.physical();
                } else {
                    self.branches.try_reserve(1).map_err(|_| "no IOMMU metadata")?;
                    let frame = zero_table()?;
                    let addr = frame.physical();
                    self.branches.push(Branch {
                        frame, parent, slot, flags: self.flags(level), detached: false,
                    });
                    parent = addr;
                }
            }
            if load(entry(parent, addr >> 12 & 511)) != 0 {
                return Err("overlapping DMA grant");
            }
        }
        Ok(())
    }

    /// Only for a successfully prepared path. A revocation never allocates.
    fn leaf(&self, addr: usize) -> *mut u64 {
        let mut table = self.root.physical();
        for level in (1..self.levels).rev() {
            let next = load(entry(table, (addr >> (12 + 9 * level)) & 511));
            assert_ne!(next & 1, 0);
            table = next & ADDRESS;
        }
        entry(table, addr >> 12 & 511)
    }

    pub fn grant(&mut self, first: usize, end: usize) -> Result<()> {
        let start = self.branches.len();
        if let Err(e) = self.prepare(first, end, start) {
            // Nothing in the hardware tree points to these frames yet.
            self.branches.truncate(start);
            return Err(e);
        }
        for b in self.branches[start..].iter().rev() {
            fence(Ordering::Release);
            store(entry(b.parent, b.slot), b.frame.physical() | b.flags);
        }
        for addr in (first..end).step_by(4096) {
            store(self.leaf(addr), addr | self.flags(0));
        }
        self.pages += (end - first) / 4096;
        Ok(())
    }

    /// Unlink leaves and then empty branches bottom-up. The owner performs
    /// a synchronous invalidation before calling `retire` or dropping us.
    pub fn revoke(&mut self, first: usize, end: usize) {
        for addr in (first..end).step_by(4096) {
            let p = self.leaf(addr);
            assert_eq!(load(p) & ADDRESS, addr);
            store(p, 0);
        }
        self.pages -= (end - first) / 4096;
        if self.pages == 0 { return; }
        for b in self.branches.iter_mut().rev() {
            let table = b.frame.physical();
            if (0..512).all(|n| load(entry(table, n)) == 0) {
                store(entry(b.parent, b.slot), 0);
                b.detached = true;
            }
        }
    }

    pub fn retire(&mut self) {
        self.branches.retain(|b| !b.detached);
    }
}
