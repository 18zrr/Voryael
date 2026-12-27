// Adapted from rust-fs-ext4 caf015b339a697936289c0b35eff540ea0c76a9b (MIT, see LICENSES/ext4-core.txt).
//! Buffer cache wrapping a `BlockDevice`.
//!
//! `CachedDevice` is the single source of truth for block contents
//! within a mount session. It plays the part a buffer cache plays for a
//! journaled filesystem: reads are served from the cache, writes
//! update the cache, and the cache holds journaled-but-not-yet-
//! checkpointed bytes so that subsequent reads see them before the
//! data area on disk catches up.
//!
//! Design:
//! - **LRU clean entries** — `entries` holds blocks read from disk
//!   or written through `write_at`. LRU-evictable; the disk has the
//!   same bytes so eviction is safe.
//! - **Pinned entries** — `pinned` holds blocks whose bytes only
//!   exist in this map and the journal log on disk; the data area on
//!   disk still has the pre-commit content. Pinned entries are
//!   NEVER evicted, since evicting them would lose the only
//!   in-memory copy and the next allocator scan would re-read stale
//!   bytes from disk. Checked recovery stages the final view from the
//!   bounded journal ring, then calls `unpin_all` after its checkpoint
//!   barrier. External inspection never pins data. A journaled commit pins
//!   nothing: it checkpoints before returning, and its write-through
//!   leaves clean entries (#328).
//! - **Write-through update** — `write_at` UPDATES the cache (not
//!   invalidates) and forwards to the inner device. This keeps the
//!   cache consistent with disk for checkpoint writes and means a read-after-write is satisfied
//!   from the cache without bouncing to disk.
//! - **Read runs** — aligned reads through 64 KiB coalesce consecutive
//!   misses. Large scans bypass the clean LRU and still see pinned bytes.
//! - **Crash safety unchanged.** Pinned bytes are also persisted in
//!   the journal log (the caller replayed them from it); on crash,
//!   replay applies them. Clean LRU
//!   entries match disk by construction.
//! - **No external LRU crate** — hand-rolled to avoid pulling in
//!   GPL/LGPL deps and to keep the cache logic auditable.

use crate::block_io::BlockDevice;
use crate::error::Result;
use crate::prelude::Vec;
use crate::Mutex;
use heap::collections::BTreeMap as HashMap;

/// Inner cache state held under a Mutex on `CachedDevice`.
///
/// Two maps:
/// - `entries`: clean blocks (LRU-evictable; disk has the same bytes).
/// - `pinned`: blocks whose bytes only exist here and in the journal
///   log on disk. NEVER evicted until `unpin_all`.
///
/// Read order: `pinned` → `entries` → inner device.
/// Write through `write_at`: updates `entries` only; pinned stays.
/// Populate via `populate`: inserts into `pinned`.
struct CacheState {
    capacity: usize,
    entries: HashMap<u64, (Vec<u8>, u64)>,
    pinned: HashMap<u64, Vec<u8>>,
    next_seq: u64,
    hits: u64,
    misses: u64,
    generation: u64,
}

impl CacheState {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: HashMap::new(),
            pinned: HashMap::new(),
            next_seq: 0,
            hits: 0,
            misses: 0,
            generation: 0,
        }
    }

    fn next_seq(&mut self) -> u64 {
        let s = self.next_seq;
        self.next_seq = s.wrapping_add(1);
        s
    }

    /// Look up `block`. Pinned wins over LRU. On miss: None.
    fn get(&mut self, block: u64) -> Option<&[u8]> {
        let seq = self.next_seq();
        if let Some(bytes) = self.pinned.get(&block) {
            self.hits += 1;
            return Some(bytes);
        }
        if let Some(slot) = self.entries.get_mut(&block) {
            slot.1 = seq;
            self.hits += 1;
            Some(&slot.0)
        } else {
            self.misses += 1;
            None
        }
    }

    /// Insert/update a clean LRU entry. Evicts the LRU victim if full.
    /// Pinned entries are never considered for eviction.
    fn put(&mut self, block: u64, bytes: Vec<u8>) {
        // If the block is already pinned, replace its pinned bytes
        // (a journaled write superseded by a direct write — unlikely
        // in practice but kept consistent).
        if let heap::collections::btree_map::Entry::Occupied(mut e) = self.pinned.entry(block) {
            e.insert(bytes);
            return;
        }
        // Capacity zero keeps no clean blocks: every read reaches the
        // device, which is the uncached baseline `read_path_cost` measures
        // (#68). Pinned blocks are unaffected.
        if self.capacity == 0 {
            return;
        }
        if self.entries.len() >= self.capacity && !self.entries.contains_key(&block) {
            if let Some((&victim, _)) = self.entries.iter().min_by_key(|(_, (_, seq))| *seq) {
                self.entries.remove(&victim);
            }
        }
        let seq = self.next_seq();
        self.entries.insert(block, (bytes, seq));
    }

    /// Stash a block whose bytes live only here and in the journal
    /// log. Will not be evicted until `unpin_all`. If the block was
    /// in the LRU, the LRU entry is dropped — pinned takes priority.
    fn pin(&mut self, block: u64, bytes: Vec<u8>) {
        self.generation = self.generation.wrapping_add(1);
        self.entries.remove(&block);
        self.pinned.insert(block, bytes);
    }

    /// Move all pinned entries into the LRU (now safe to evict).
    fn unpin_all(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        // Drain pinned. Each entry becomes an LRU candidate;
        // capacity-bound eviction kicks in if the LRU was already full.
        let drained = core::mem::take(&mut self.pinned);
        for (block, bytes) in drained {
            if self.capacity == 0 {
                continue;
            }
            if self.entries.len() >= self.capacity {
                if let Some((&victim, _)) = self.entries.iter().min_by_key(|(_, (_, seq))| *seq) {
                    self.entries.remove(&victim);
                }
            }
            let seq = self.next_seq();
            self.entries.insert(block, (bytes, seq));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_hit_does_not_evict_unrelated_blocks_and_replay_stays_pinned() {
        let mut state = CacheState::new(2);
        state.put(1, vec![1]);
        state.put(2, vec![2]);
        state.put(2, vec![3]);
        assert_eq!(state.get(1), Some(&[1][..]));
        assert_eq!(state.get(2), Some(&[3][..]));
        state.pin(2, vec![9]);
        for i in 3..128 { state.put(i, vec![i as u8]); }
        assert_eq!(state.get(2), Some(&[9][..]));
        state.unpin_all();
        assert_eq!(state.get(2), Some(&[9][..]));
        state.put(128, vec![0]);
        state.put(129, vec![0]);
        assert_eq!(state.get(2), None);
    }
}

/// Write-through LRU for one mount. Its owner serializes filesystem writes.
pub struct CachedDevice {
    inner: heap::sync::Arc<dyn BlockDevice>,
    block_size: u32,
    state: Mutex<CacheState>,
}

impl CachedDevice {
    /// Wrap `inner` with an LRU of `capacity` blocks. Pick `capacity`
    /// based on workload: 64 blocks (256 KiB at 4 KiB) is a reasonable
    /// default for general use; bigger directory walks benefit from 256+.
    pub fn new(inner: heap::sync::Arc<dyn BlockDevice>, block_size: u32, capacity: usize) -> Self {
        Self {
            inner,
            block_size,
            state: Mutex::new(CacheState::new(capacity)),
        }
    }

    /// Snapshot (hits, misses) — useful for benchmarks and tests.
    pub fn stats(&self) -> (u64, u64) {
        let s = self.state.lock();
        (s.hits, s.misses)
    }

    /// How many blocks are pinned: held whatever the capacity, because their
    /// bytes are not yet at their final location on the device.
    pub fn pinned_blocks(&self) -> usize {
        let s = self.state.lock();
        s.pinned.len()
    }

    /// Return the number of clean payload bytes retired. No disk access,
    /// checkpoint, allocation or wait for an in-progress cache operation.
    /// An older miss cannot refill the cache after a pressure notification.
    pub fn reclaim_clean(&self) -> usize {
        let entries = {
            let Some(mut state) = self.state.try_lock() else { return 0 };
            state.generation = state.generation.wrapping_add(1);
            core::mem::take(&mut state.entries)
        };
        entries.len() * self.block_size as usize
    }

    /// Read whole blocks only. Keep the original contiguous disk transfer
    /// on a cold miss. Never hold the cache lock while waiting for the disk.
    fn read_run(&self, mut block: u64, mut out: &mut [u8]) -> Result<()> {
        let bs = self.block_size as usize;
        while !out.is_empty() {
            let (generation, count) = {
                let mut state = self.state.lock();
                if let Some(bytes) = state.get(block) {
                    out[..bs].copy_from_slice(bytes);
                    out = &mut out[bs..];
                    block += 1;
                    continue;
                }
                let mut count = 1;
                while count < out.len() / bs {
                    let next = block + count as u64;
                    if state.pinned.contains_key(&next) || state.entries.contains_key(&next) {
                        break;
                    }
                    count += 1;
                }
                state.misses += (count - 1) as u64;
                (state.generation, count)
            };
            let (run, rest) = out.split_at_mut(count * bs);
            self.inner.read_at(block * bs as u64, run)?;
            let mut state = self.state.lock();
            if state.generation == generation && state.capacity != 0 {
                for (i, bytes) in run.chunks_exact(bs).enumerate() {
                    let mut copy = Vec::new();
                    if copy.try_reserve_exact(bs).is_err() { break; }
                    copy.extend_from_slice(bytes);
                    state.put(block + i as u64, copy);
                }
            }
            block += count as u64;
            out = rest;
        }
        Ok(())
    }
}

impl BlockDevice for CachedDevice {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let bs = self.block_size as u64;
        let block = offset / bs;
        let off_in_block = (offset % bs) as usize;
        let len = buf.len();
        let end = offset.checked_add(len as u64).ok_or(crate::Error::OutOfBounds)?;
        if end > self.size_bytes() { return Err(crate::Error::OutOfBounds); }
        if len == 0 { return Ok(()); }

        // Block-aligned single-block read: cache fast path.
        if off_in_block + len <= bs as usize {
            // Try the cache first.
            let generation = {
                let mut state = self.state.lock();
                if let Some(blk) = state.get(block) {
                    buf.copy_from_slice(&blk[off_in_block..off_in_block + len]);
                    return Ok(());
                }
                state.generation
            };
            // Miss: read the whole block from the inner device, then cache.
            let mut blk = vec![0u8; bs as usize];
            self.inner.read_at(block * bs, &mut blk)?;
            buf.copy_from_slice(&blk[off_in_block..off_in_block + len]);
            let mut state = self.state.lock();
            // A concurrent fill may overlap a write, invalidation or journal
            // replay. Never publish the old image over the newer one.
            if state.generation == generation { state.put(block, blk); }
            return Ok(());
        }

        if off_in_block == 0 && len <= 65536 && len.is_multiple_of(bs as usize) {
            return self.read_run(block, buf);
        }

        // Other multi-block reads: pass through, then lay any pinned
        // blocks over it. Pinned bytes are not on disk yet, and the group
        // descriptor table -- read this way -- is exactly what a journal
        // replayed into the cache pins (#72). Clean entries match disk.
        self.inner.read_at(offset, buf)?;
        let state = self.state.lock();
        if state.pinned.is_empty() {
            return Ok(());
        }
        for block in offset / bs..end.div_ceil(bs) {
            let Some(img) = state.pinned.get(&block) else {
                continue;
            };
            let block_start = block * bs;
            let from = offset.max(block_start);
            let to = end.min(block_start + bs);
            buf[(from - offset) as usize..(to - offset) as usize]
                .copy_from_slice(&img[(from - block_start) as usize..(to - block_start) as usize]);
        }
        Ok(())
    }

    fn size_bytes(&self) -> u64 {
        self.inner.size_bytes()
    }

    fn write_at(&self, offset: u64, buf: &[u8]) -> Result<()> {
        let bs = self.block_size as u64;
        // Forward to disk first; if the inner write fails, the cache
        // still reflects whatever was there before — no partial update.
        self.inner.write_at(offset, buf)?;

        // A whole-block run has the same write-through semantics as the
        // individual writes. Update resident buffers in place so a grouped
        // checkpoint does not evict the inode and allocation bitmaps.
        let off_in_block = (offset % bs) as usize;
        let len = buf.len();
        if off_in_block == 0 && len.is_multiple_of(bs as usize) {
            let mut state = self.state.lock();
            state.generation = state.generation.wrapping_add(1);
            for (i, data) in buf.chunks_exact(bs as usize).enumerate() {
                let block = offset / bs + i as u64;
                if let Some(image) = state.pinned.get_mut(&block) {
                    image.copy_from_slice(data);
                } else if state.capacity != 0 {
                    let seq = state.next_seq();
                    if let Some((image, age)) = state.entries.get_mut(&block) {
                        image.copy_from_slice(data);
                        *age = seq;
                    } else {
                        let mut image = Vec::new();
                        // Disk already holds the complete image. A failed
                        // clean-cache allocation can be retried on read.
                        if image.try_reserve_exact(data.len()).is_ok() {
                            image.extend_from_slice(data);
                            state.put(block, image);
                        }
                    }
                }
            }
            return Ok(());
        }

        // Unaligned write. Two layers to handle:
        //
        // - PINNED blocks hold post-commit-pre-checkpoint journaled
        //   bytes that don't yet exist on disk. We MUST NOT
        //   invalidate them — the on-disk data area still has the
        //   pre-commit version, so dropping the pinned image would
        //   make the next read serve stale bytes for the unwritten
        //   portion. Instead, overlay the new sub-block bytes onto
        //   the pinned image so reads see (journaled bytes for the
        //   unwritten portion + new bytes for the written portion).
        //
        // - LRU entries (clean, not pinned) can be dropped: we just
        //   wrote to disk above, so the disk holds the merged truth
        //   (old bytes for unwritten portion + new bytes for written
        //   portion). The next read fetches that merged image.
        //
        // Recovery marker and journal cursor updates can be smaller
        // than a filesystem block.
        let first_block = offset / bs;
        let last_block = (offset + buf.len() as u64).saturating_sub(1) / bs;
        let buf_end_byte = offset + buf.len() as u64;
        let mut state = self.state.lock();
        state.generation = state.generation.wrapping_add(1);
        for b in first_block..=last_block {
            let block_start = b * bs;
            let block_end = block_start + bs;
            let write_start = offset.max(block_start);
            let write_end = buf_end_byte.min(block_end);
            let in_block_off = (write_start - block_start) as usize;
            let in_block_end = (write_end - block_start) as usize;
            let buf_start = (write_start - offset) as usize;
            let buf_end = (write_end - offset) as usize;

            if let Some(img) = state.pinned.get_mut(&b) {
                img[in_block_off..in_block_end].copy_from_slice(&buf[buf_start..buf_end]);
            }
            state.entries.remove(&b);
        }
        Ok(())
    }

    fn flush(&self) -> Result<()> {
        self.inner.flush()
    }

    fn is_writable(&self) -> bool {
        self.inner.is_writable()
    }

    fn populate_cache(&self, block: u64, bytes: Vec<u8>) {
        let mut state = self.state.lock();
        state.pin(block, bytes);
    }

    fn unpin_all(&self) {
        let mut state = self.state.lock();
        state.unpin_all();
    }

    fn invalidate_cache(&self) -> Result<()> {
        let mut state = self.state.lock();
        state.generation = state.generation.wrapping_add(1);
        if !state.pinned.is_empty() {
            return Err(crate::error::Error::Corrupt(
                "cache contains uncheckpointed journal metadata",
            ));
        }
        self.inner.invalidate_cache()?;
        state.entries.clear();
        Ok(())
    }
}
