//! Coherent, non-executable temporary-file and anonymous shared pages.
//! A file alias borrows a pinned frame. An anonymous view owns each frame.
//! Only the joined compatibility broker modifies this sorted pin table.
use super::{DataPage, Namespace, Open, Result, Space, PAGE, NO_WRITES, SEAL_GROW,
            SEAL_SEAL, SEAL_SHRINK, SEAL_WRITE};
use crate::native::{files::{SHARED, SHARED_WRITE}, NX};
use alloc::vec::Vec;
use core::ops::Range;

pub(super) struct Pin {
    page: usize,
    source: Source,
}

enum Source {
    File { inode: usize, offset: usize },
    Anonymous(DataPage),
}

impl Namespace {
    pub(in crate::native::files) fn has_mappings(&self) -> bool {
        !self.pins.is_empty()
    }

    // Refuse operations which would remove backing under an alias. A
    // disjoint truncate or hole punch remains valid on the same inode.
    pub(super) fn pinned(&self, inode: usize, begin: usize, end: usize) -> bool {
        begin < end && self.node(inode).mapped_pages != 0 && self.pins.iter().any(|pin|
            matches!(pin.source, Source::File { inode: id, offset }
                if id == inode && offset < end && offset + PAGE > begin))
    }

    /// Adding seals is atomic across dup, mapping and descriptor operations.
    /// A PROT_NONE mapping may still hold permission to upgrade to writable.
    pub(in crate::native::files) fn seals(&mut self, space: &Space, file: Open,
                                          add: bool, mask: u64) -> i64 {
        let node = self.nodes[file.index].as_mut().unwrap();
        let Some(seals) = &mut node.seals else { return -22 };
        if !add { return *seals as i64; }
        if mask & !(SEAL_SEAL | SEAL_SHRINK | SEAL_GROW | NO_WRITES) != 0 { return -22; }
        if file.flags & 3 == 0 || *seals & SEAL_SEAL != 0 { return -1; }
        if mask & SEAL_WRITE != 0 && node.mapped_pages != 0 && self.pins.iter().any(|pin|
            matches!(pin.source, Source::File { inode, .. } if inode == file.index)
                && space.ptes[pin.page] & SHARED_WRITE != 0)
        {
            return -16;
        }
        *seals |= mask;
        0
    }

    pub(in crate::native::files) fn detach(&mut self, space: &mut Space, pages: Range<usize>) {
        let first = self.pins.partition_point(|p| p.page < pages.start);
        let last = self.pins.partition_point(|p| p.page < pages.end);
        for i in first..last {
            let page = self.pins[i].page;
            let old = space.ptes[page];
            debug_assert_ne!(old & SHARED, 0);
            space.ptes[page] = 0;
            space.window.detach_alias(page);
            match self.pins[i].source {
                Source::File { inode, .. } => {
                    self.nodes[inode].as_mut().unwrap().mapped_pages -= 1;
                    self.reap(inode);
                }
                Source::Anonymous(ref frame) => {
                    debug_assert_eq!(old & 0x000f_ffff_ffff_f000, frame.0.physical() as u64);
                    self.free += 1;
                }
            }
        }
        self.pins.drain(first..last);
    }

    /// All allocation, file quota and permission checks precede any
    /// change to a fixed destination or publication of a new mapping.
    pub(in crate::native::files) fn map_shared(&mut self, space: &mut Space, file: Option<Open>,
                                              pages: Range<usize>, offset: usize, prot: u64)
        -> Result<()>
    {
        if prot & 4 != 0 { return Err(-13); }
        let count = pages.len();
        let mut fresh = Vec::new();
        let writable = if let Some(file) = file {
            let sealed = self.node(file.index).sealed(NO_WRITES);
            if prot & 2 != 0 {
                if file.flags & 3 != 2 { return Err(-13); }
                if sealed { return Err(-1); }
            }
            // mmap checked the rounded end against signed off_t. Never
            // expose writable padding on a partial page.
            let end = offset + count * PAGE;
            if end > self.len(file) { return Err(-22); }
            self.pins.try_reserve(count).map_err(|_| -12i64)?;
            self.materialize(file, offset, end)?;
            !sealed && file.flags & 3 == 2
        } else {
            // Reserve before retiring a MAP_FIXED occupant, even when
            // that occupant would have released some quota on success.
            if count > self.free { return Err(-28); }
            self.pins.try_reserve(count).map_err(|_| -12i64)?;
            fresh.try_reserve_exact(count).map_err(|_| -12i64)?;
            for _ in 0..count { fresh.push(DataPage::new()?); }
            self.free -= count;
            true
        };

        self.detach(space, pages.clone());
        space.ptes.fill(pages.clone(), 0);
        space.window.retire(pages.clone());
        let insert = self.pins.partition_point(|p| p.page < pages.start);
        if let Some(file) = file {
            let node = self.nodes[file.index].as_mut().unwrap();
            node.mapped_pages += count;
            let start = node.pages.partition_point(|p| p.0 < offset / PAGE);
            for (page, (logical, data)) in pages.zip(&node.pages[start..start + count]) {
                let source = Source::File { inode: file.index, offset: logical * PAGE };
                bind(space, page, data, writable, prot);
                self.pins.push(Pin { page, source });
            }
        } else {
            for (page, data) in pages.zip(fresh) {
                bind(space, page, &data, writable, prot);
                self.pins.push(Pin { page, source: Source::Anonymous(data) });
            }
        }
        self.pins[insert..].rotate_right(count);
        Ok(())
    }
}

fn bind(space: &mut Space, page: usize, data: &DataPage, writable: bool, prot: u64) {
    let flags = NX | SHARED | 1 | if writable { SHARED_WRITE } else { 0 }
        | if prot != 0 { 4 } else { 0 } | (prot & 2);
    let physical = data.0.physical() as u64;
    // The supervisor alias may support a later mprotect upgrade.
    // User copies also check the current hardware PTE permission.
    space.window.shared_alias(page, physical, writable);
    space.ptes[page] = physical | flags;
}
