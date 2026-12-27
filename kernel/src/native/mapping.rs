//! Profile mappings present an immutable, permission-checked snapshot.
//! A private or explicitly committable view copies only modified pages.
//! Faults never enter the filesystem; backing survives the handle's use.
use super::{errno, InterruptFrame, Profile, Queue, Space, FILE_LIMIT};
use crate::{native::{anonymous::FILE_WRITE, BASE, NX, PAGE}, paging::{Extent, PageRun}};
use alloc::vec::Vec;
use core::ops::Range;

const SIZE: u64 = PAGE as u64;
const READ: u64 = 0;
const COMMIT: u64 = 2;

pub(in crate::native) struct Mapping {
    fd: u64,
    first: usize,
    offset: u64,
    length: usize,
    size: u64,
    mode: u64,
    original: Vec<PageRun>,
}

impl Mapping {
    fn address(&self) -> u64 { BASE + self.first as u64 * SIZE }
    fn pages(&self) -> Range<usize> { self.first..self.first + self.original.len() }

    /// Called only on unpublished pages. Never expose data from beyond
    /// the authorized interval, including on an in-place refresh.
    fn fill(original: &[PageRun], bytes: &[u8]) {
        debug_assert_eq!(original.len(), bytes.len().div_ceil(PAGE));
        for (page, chunk) in original.iter().zip(bytes.chunks(PAGE)) {
            // SAFETY: the snapshot exclusively owns these detached frames.
            unsafe {
                core::ptr::copy_nonoverlapping(chunk.as_ptr(), page.pointer(), chunk.len());
                page.pointer().add(chunk.len()).write_bytes(0, PAGE - chunk.len());
            }
        }
    }

    fn install(&self, space: &mut Space) {
        let flags = NX | 5 | if self.mode == READ { 0 } else { FILE_WRITE };
        for (i, page) in self.pages().zip(&self.original) {
            let physical = page.physical() as u64;
            debug_assert_eq!(space.ptes[i], 0);
            space.window.readonly_alias(i, physical);
            space.ptes[i] = physical | flags;
        }
    }

    /// Compare only file bytes. The last page's zero padding is private.
    fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.length && bytes.chunks(PAGE).zip(&self.original).all(|(chunk, page)| {
            // SAFETY: the snapshot owner guarantees a fully initialized
            // page with no writable user or supervisor alias in the window.
            unsafe { core::slice::from_raw_parts(page.pointer(), chunk.len()) == chunk }
        })
    }

    fn reset(&mut self, space: &mut Space) {
        // Successful writeback is a new clean snapshot. Only copied pages
        // have a distinct source. No user slice is live in this phase.
        for (i, page) in self.pages().zip(&mut self.original) {
            if space.ptes[i] & 2 == 0 { continue; }
            let n = (self.length - (i - self.first) * PAGE).min(PAGE);
            let p = space.window.address(i * PAGE) as *const u8;
            // SAFETY: private page and original belong to different runs,
            // all participating CPUs have returned to kernel CR3.
            unsafe { core::ptr::copy_nonoverlapping(p, page.pointer(), n); }
        }
        space.ptes.fill(self.pages(), 0);
        space.window.retire(self.pages());
        self.install(space);
    }
}

impl Space {
    pub(in crate::native) fn file_pages(&self) -> usize {
        self.file_maps.iter().map(|m| m.original.len()).sum()
    }

    pub(super) fn file_mapped(&self, fd: u64) -> bool {
        self.file_maps.iter().any(|m| m.fd == fd)
    }

    pub(in crate::native) fn unmap_file(&mut self, addr: u64) -> Option<u64> {
        let i = self.file_maps.iter().position(|m| m.address() == addr)?;
        let map = self.file_maps.swap_remove(i);
        self.ptes.fill(map.pages(), 0);
        self.window.retire(map.pages());
        self.trim_tables(map.pages());
        Some(addr + map.original.len() as u64 * SIZE)
    }
}

impl Profile {
    pub(super) fn map_file(&self, queue: &Queue, space: &mut Space, f: &InterruptFrame) -> Result<i64, i64> {
        let (fd, offset, len, mode) = (f.rdi, f.rsi, f.rdx, f.r10);
        let handle = self.handles.get(fd as usize).and_then(Option::as_ref).ok_or(-9i64)?;
        let mount = self.mount.as_ref().ok_or(-13i64)?;
        if !offset.is_multiple_of(SIZE) || len == 0 || mode > COMMIT
            || offset.checked_add(len).is_none_or(|n| n > FILE_LIMIT) { return Err(-22); }
        if mode == COMMIT && !handle.writable { return Err(-13); }
        if queue.file_busy(fd) || space.file_mapped(fd) { return Err(-16); }
        let count = len.div_ceil(SIZE) as usize;
        let first = space.mapping_gap(count).ok_or(-12i64)?;
        space.file_maps.try_reserve(1).map_err(|_| -12i64)?;
        let mut original = Vec::new();
        original.try_reserve_exact(count).map_err(|_| -12i64)?;
        for _ in 0..count {
            original.push(Extent::single().ok_or(-12i64)?);
        }
        let (size, bytes) = mount.apply(|vol, _| {
            vol.read_selected(handle.selection(), offset, len as usize)
        }).map_err(errno)?;
        if size > FILE_LIMIT || offset + len > size { return Err(-22); }
        if bytes.len() != len as usize { return Err(-5); }
        Mapping::fill(&original, &bytes);
        let mapping = Mapping { fd, first, offset, length: bytes.len(), size, mode, original };
        let addr = mapping.address();
        space.prepare_tables(mapping.pages()).map_err(|_| -12i64)?;
        mapping.install(space);
        space.file_maps.push(mapping);
        Ok(addr as i64)
    }

    /// Refresh the complete view from the same inode. The caller revokes
    /// waits and parked destinations over the returned interval. Refuse
    /// to discard any private copies unless the owner explicitly requests it.
    pub(in crate::native) fn refresh_file(&self, queue: &Queue, space: &mut Space,
                                         addr: u64, flags: u64) -> Result<u64, i64> {
        if flags > 1 { return Err(-22); }
        let index = space.file_maps.iter().position(|m| m.address() == addr).ok_or(-22i64)?;
        let map = &space.file_maps[index];
        if queue.file_busy(map.fd) || flags == 0 && map.pages().any(|i| space.ptes[i] & 2 != 0) {
            return Err(-16);
        }
        let handle = self.handles[map.fd as usize].as_ref().ok_or(-9i64)?;
        let (size, bytes) = self.mount.as_ref().ok_or(-13i64)?.apply(|vol, _| {
            vol.read_selected(handle.selection(), map.offset, map.length)
        }).map_err(|e| match e {
            voryael_storage::FsError::FileNotFound => -116,
            other => errno(other),
        })?;
        if size > FILE_LIMIT || map.offset + map.length as u64 > size { return Err(-116); }
        if bytes.len() != map.length { return Err(-5); }
        // All fallible work is complete. Reuse the pinned original frames
        // and both existing leaf tables. No journal mutation is involved.
        let mut map = space.file_maps.swap_remove(index);
        let end = addr + map.original.len() as u64 * SIZE;
        space.ptes.fill(map.pages(), 0);
        space.window.retire(map.pages());
        Mapping::fill(&map.original, &bytes);
        map.size = size;
        map.install(space);
        space.file_maps.push(map);
        Ok(end)
    }

    pub(super) fn sync_file(&self, queue: &Queue, space: &mut Space, addr: u64) -> Result<i64, i64> {
        let index = space.file_maps.iter().position(|m| m.address() == addr).ok_or(-22i64)?;
        let map = &space.file_maps[index];
        if map.mode != COMMIT { return Err(-13); }
        if queue.file_busy(map.fd) { return Err(-16); }
        let handle = self.handles[map.fd as usize].as_ref().ok_or(-9i64)?;
        if !space.valid(addr, map.length, false) { return Err(-14); }
        // SAFETY: file views are always resident. The owner pins both
        // immutable and COW pages for the duration of this transaction.
        let data = unsafe {
            core::slice::from_raw_parts(space.window.address(map.first * PAGE) as *const u8, map.length)
        };
        // The entire comparison and the journal transaction use one mount
        // guard. A replaced file or changed range cannot be overwritten.
        let current = self.mount.as_ref().ok_or(-13i64)?.apply(|vol, _| {
            let file = handle.selection();
            let (size, bytes) = match vol.read_selected(file, map.offset, map.length) {
                Err(voryael_storage::FsError::FileNotFound) => return Ok(false),
                other => other?,
            };
            if size != map.size || !map.matches(&bytes) { return Ok(false); }
            drop(bytes);
            if !map.matches(data) {
                vol.write_selected(file, map.offset, data, FILE_LIMIT)?;
            }
            Ok(true)
        }).map_err(errno)?;
        if !current { return Err(-116); }
        let mut map = space.file_maps.swap_remove(index);
        map.reset(space);
        space.file_maps.push(map);
        Ok(0)
    }
}
