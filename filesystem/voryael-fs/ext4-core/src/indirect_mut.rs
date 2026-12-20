// Adapted from rust-fs-ext4 caf015b339a697936289c0b35eff540ea0c76a9b (MIT, see LICENSES/ext4-core.txt).
//! Mutation primitives for the legacy direct/indirect block-pointer scheme
//! used by ext2 / ext3 (and ext4 inodes that opt out of extents).
//!
//! Two pure-data planners — neither touches the device or the global inode
//! state. The caller is responsible for: invoking the allocator, marking the
//! allocated blocks in the on-disk block bitmap, persisting the indirect
//! tree's block writes, updating BGD/SB counters, and finally publishing the
//! new inode.
//!
//! Companions to `extent_mut.rs`. Same architectural split: planning is pure
//! and unit-testable; the IO/concurrency story lives in `fs.rs`.
//!
//! Spec source: kernel.org/doc/html/latest/filesystems/ext4/blockmap.html
//! (the same scheme ext4 inherited from ext2/ext3) and Carrier,
//! *File System Forensic Analysis*, ch. 14.

use crate::block_io::BlockDevice;
use crate::error::{Error, Result};
use crate::prelude::Vec;

/// Number of direct block pointers in `i_block` (slots 0..=11).
pub const DIRECT_COUNT: u32 = 12;

#[inline]
fn ppb(block_size: u32) -> u32 {
    block_size / 4
}

#[inline]
fn write_u32_le(buf: &mut [u8], idx: usize, val: u32) {
    let off = idx * 4;
    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}

#[inline]
fn read_u32_le(buf: &[u8], idx: usize) -> u32 {
    let off = idx * 4;
    u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
}

/// Plan output: the new `i_block` region, plus the indirect-block writes the
/// caller MUST persist before publishing the inode, plus the list of physical
/// blocks the planner allocated for the indirect tree (which the caller must
/// mark in the block bitmap and credit against BGD/SB counters).
///
/// The data blocks themselves are NOT in `block_writes` — `plan_contiguous`
/// does not own data; it only tracks the indirect-tree metadata blocks. The
/// caller already knows the data block range and writes the payload there
/// directly.
#[derive(Debug, Clone)]
pub struct IndirectPlan {
    pub i_block: [u8; 60],
    pub block_writes: Vec<(u64, Vec<u8>)>,
    pub indirect_blocks_allocated: Vec<u64>,
}

/// Count the indirect-tree metadata blocks needed to address `data_blocks`
/// data blocks via the legacy direct/indirect scheme at `block_size`.
///
/// This lets a caller pre-allocate one contiguous run sized for both the
/// data payload AND the indirect tree, eliminating a second round-trip
/// through the block allocator.
///
/// Counts (for `ppb = block_size / 4`):
/// - 0 if `data_blocks <= 12`
/// - 1 if `data_blocks <= 12 + ppb` (one single-indirect block)
/// - `1 + 1 + ceil((data_blocks - 12 - ppb) / ppb)` for the double tier
///   (single-indirect + double-outer + double-inners)
/// - additional L1 + ceil(remaining / ppb²) L2 + ceil(remaining / ppb) L3
///   for the triple tier
pub fn count_indirect_blocks(data_blocks: u32, block_size: u32) -> u64 {
    let ppb = (block_size / 4) as u64;
    if ppb == 0 {
        return 0;
    }
    let mut remaining = data_blocks as u64;
    let mut count: u64 = 0;

    // Tier 1 (direct): no indirect blocks.
    if remaining <= DIRECT_COUNT as u64 {
        return 0;
    }
    remaining -= DIRECT_COUNT as u64;

    // Tier 2 (single indirect): 1 indirect block holds up to ppb pointers.
    count += 1;
    if remaining <= ppb {
        return count;
    }
    remaining -= ppb;

    // Tier 3 (double indirect): 1 outer + ceil(remaining_in_tier / ppb) inners.
    count += 1; // outer
    let in_double = remaining.min(ppb * ppb);
    count += in_double.div_ceil(ppb);
    if remaining <= ppb * ppb {
        return count;
    }
    remaining -= ppb * ppb;

    // Tier 4 (triple indirect): 1 L1 + L2 layer + L3 layer.
    count += 1; // L1
    let in_triple = remaining.min(ppb * ppb * ppb);
    let l2_count = in_triple.div_ceil(ppb * ppb);
    let l3_count = in_triple.div_ceil(ppb);
    count += l2_count + l3_count;
    count
}

/// Plan an indirect-tree layout that maps logical blocks `0..data_block_count`
/// to physical blocks `first_data_phys..first_data_phys+data_block_count`.
///
/// `alloc_one` is invoked once per indirect-tree block needed:
/// - 0 calls for `count <= 12`
/// - 1 call for `count <= 12 + ppb`
/// - `1 + ceil((count - 12 - ppb) / ppb)` calls in the double-indirect tier
/// - additional calls in the triple-indirect tier
///
/// All pointers are 32-bit (no `INCOMPAT_64BIT` for ext2/3 in any production
/// deployment), so this errors if any input physical block exceeds `u32::MAX`
/// or if `data_block_count` exceeds the triple-indirect address span.
pub fn plan_contiguous<F>(
    data_block_count: u32,
    first_data_phys: u64,
    block_size: u32,
    mut alloc_one: F,
) -> Result<IndirectPlan>
where
    F: FnMut() -> Result<u64>,
{
    if !block_size.is_power_of_two() || block_size < 1024 {
        return Err(Error::InvalidArgument(
            "indirect_mut: block_size out of range",
        ));
    }
    let ppb = ppb(block_size);
    if ppb == 0 {
        return Err(Error::InvalidArgument(
            "indirect_mut: block_size too small for any pointers",
        ));
    }

    let mut plan = IndirectPlan {
        i_block: [0u8; 60],
        block_writes: Vec::new(),
        indirect_blocks_allocated: Vec::new(),
    };

    // Bounds: all data block addresses must fit in u32.
    let last_data_phys = first_data_phys
        .checked_add(data_block_count.saturating_sub(1) as u64)
        .ok_or(Error::InvalidArgument(
            "indirect_mut: physical address overflow",
        ))?;
    if last_data_phys > u32::MAX as u64 {
        return Err(Error::InvalidArgument(
            "indirect_mut: data physical block exceeds u32 (ext2/3 cap)",
        ));
    }

    // Refused here, not once the tree is full: the plan holds every block of
    // it, and each one came from the caller's allocator.
    let ptrs = u64::from(ppb);
    let span = u64::from(DIRECT_COUNT) + ptrs + ptrs * ptrs + ptrs * ptrs * ptrs;
    if u64::from(data_block_count) > span {
        return Err(Error::InvalidArgument(
            "indirect_mut: data block count exceeds triple-indirect address space",
        ));
    }

    let mut remaining = data_block_count;
    let mut logical_offset: u32 = 0;

    // Helper: write a contiguous run of data pointers into `buf` starting at
    // `idx` for `n` pointers. Returns the number of pointers written.
    let emit_data_ptrs = |buf: &mut [u8], idx: usize, n: u32, base: u32| {
        for i in 0..n {
            write_u32_le(buf, idx + i as usize, base + i);
        }
    };

    // ---------- Tier 1: direct (i_block[0..12]) ----------
    {
        let direct_count = remaining.min(DIRECT_COUNT);
        let base = (first_data_phys + logical_offset as u64) as u32;
        emit_data_ptrs(&mut plan.i_block, 0, direct_count, base);
        remaining -= direct_count;
        logical_offset += direct_count;
    }
    if remaining == 0 {
        return Ok(plan);
    }

    // ---------- Tier 2: single indirect (i_block[12]) ----------
    {
        let single_blk = alloc_one()?;
        check_u32(single_blk, "single-indirect block")?;
        plan.indirect_blocks_allocated.push(single_blk);
        write_u32_le(&mut plan.i_block, 12, single_blk as u32);

        let n = remaining.min(ppb);
        let mut buf = vec![0u8; block_size as usize];
        let base = (first_data_phys + logical_offset as u64) as u32;
        emit_data_ptrs(&mut buf, 0, n, base);
        plan.block_writes.push((single_blk, buf));

        remaining -= n;
        logical_offset += n;
    }
    if remaining == 0 {
        return Ok(plan);
    }

    // ---------- Tier 3: double indirect (i_block[13]) ----------
    {
        let outer_blk = alloc_one()?;
        check_u32(outer_blk, "double-indirect outer block")?;
        plan.indirect_blocks_allocated.push(outer_blk);
        write_u32_le(&mut plan.i_block, 13, outer_blk as u32);

        // Cap this tier's contribution at ppb*ppb data pointers.
        let tier_capacity = ppb as u64 * ppb as u64;
        let tier_count = (remaining as u64).min(tier_capacity) as u32;
        let inner_blocks_needed = tier_count.div_ceil(ppb);

        let mut outer_buf = vec![0u8; block_size as usize];
        for outer_idx in 0..inner_blocks_needed {
            let inner_blk = alloc_one()?;
            check_u32(inner_blk, "double-indirect inner block")?;
            plan.indirect_blocks_allocated.push(inner_blk);
            write_u32_le(&mut outer_buf, outer_idx as usize, inner_blk as u32);

            let inner_count = remaining.min(ppb);
            let mut inner_buf = vec![0u8; block_size as usize];
            let base = (first_data_phys + logical_offset as u64) as u32;
            emit_data_ptrs(&mut inner_buf, 0, inner_count, base);
            plan.block_writes.push((inner_blk, inner_buf));

            remaining -= inner_count;
            logical_offset += inner_count;
        }
        plan.block_writes.push((outer_blk, outer_buf));
    }
    if remaining == 0 {
        return Ok(plan);
    }

    // ---------- Tier 4: triple indirect (i_block[14]) ----------
    {
        let l1_blk = alloc_one()?;
        check_u32(l1_blk, "triple-indirect L1 block")?;
        plan.indirect_blocks_allocated.push(l1_blk);
        write_u32_le(&mut plan.i_block, 14, l1_blk as u32);

        let tier_capacity = ppb as u64 * ppb as u64 * ppb as u64;
        let tier_count = (remaining as u64).min(tier_capacity) as u32;
        let l2_blocks_needed = tier_count.div_ceil(ppb * ppb);

        let mut l1_buf = vec![0u8; block_size as usize];
        for l1_idx in 0..l2_blocks_needed {
            let l2_blk = alloc_one()?;
            check_u32(l2_blk, "triple-indirect L2 block")?;
            plan.indirect_blocks_allocated.push(l2_blk);
            write_u32_le(&mut l1_buf, l1_idx as usize, l2_blk as u32);

            // L2 block holds up to ppb pointers; each points at an L3 block
            // holding up to ppb data pointers.
            let l3_capacity_under_this_l2 = ppb as u64 * ppb as u64;
            let l3_count = (remaining as u64).min(l3_capacity_under_this_l2) as u32;
            let l3_blocks_needed = l3_count.div_ceil(ppb);

            let mut l2_buf = vec![0u8; block_size as usize];
            for l2_idx in 0..l3_blocks_needed {
                let l3_blk = alloc_one()?;
                check_u32(l3_blk, "triple-indirect L3 block")?;
                plan.indirect_blocks_allocated.push(l3_blk);
                write_u32_le(&mut l2_buf, l2_idx as usize, l3_blk as u32);

                let inner_count = remaining.min(ppb);
                let mut l3_buf = vec![0u8; block_size as usize];
                let base = (first_data_phys + logical_offset as u64) as u32;
                emit_data_ptrs(&mut l3_buf, 0, inner_count, base);
                plan.block_writes.push((l3_blk, l3_buf));

                remaining -= inner_count;
                logical_offset += inner_count;
            }
            plan.block_writes.push((l2_blk, l2_buf));
        }
        plan.block_writes.push((l1_blk, l1_buf));
    }

    debug_assert_eq!(remaining, 0, "the span check bounds the count");
    Ok(plan)
}

fn check_u32(v: u64, what: &'static str) -> Result<()> {
    if v > u32::MAX as u64 {
        // Static string only — Error::Corrupt takes &'static str. Use a
        // generic message; the `what` is for future logging once we have it.
        let _ = what;
        return Err(Error::Corrupt(
            "indirect_mut: indirect block address exceeds u32 (ext2/3 cap)",
        ));
    }
    Ok(())
}

/// Coalesced run of contiguous data blocks slated for freeing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreeRun {
    pub start: u64,
    pub len: u32,
}

/// Lists a truncate-to-zero produces:
/// - `data_runs`: data blocks, coalesced into contiguous runs (caller frees
///   via the block bitmap; `start..start+len` clears one bitmap range).
/// - `indirect_blocks`: every indirect-tree block reachable from the inode
///   (single block freed each — they're rarely contiguous with each other
///   or with the data, so leaving them as singletons is correct).
#[derive(Debug, Clone, Default)]
pub struct FreedBlocks {
    pub data_runs: Vec<FreeRun>,
    pub indirect_blocks: Vec<u64>,
}

/// Walk the indirect tree rooted in `i_block` and gather every physical
/// block reachable from it (data + indirect). Used by truncate-to-zero
/// before zeroing the inode's block-pointer region.
///
/// Sparse holes (zero pointers) are skipped — they reference no on-disk
/// blocks, so there is nothing to free.
///
/// `expected_data_blocks` lets the caller cap the walk at the file's
/// declared size (so trailing tier capacity beyond `inode.size` doesn't
/// dredge up garbage pointers from beyond-EOF). Pass `u32::MAX` to walk
/// the full address space.
pub fn collect_for_free(
    i_block: &[u8; 60],
    block_size: u32,
    expected_data_blocks: u32,
    dev: &dyn BlockDevice,
) -> Result<FreedBlocks> {
    if !block_size.is_power_of_two() || block_size < 1024 {
        return Err(Error::InvalidArgument(
            "indirect_mut: block_size out of range",
        ));
    }
    let ppb = ppb(block_size);

    let mut data_blocks: Vec<u64> = Vec::new();
    let mut indirect_blocks: Vec<u64> = Vec::new();
    let mut remaining = expected_data_blocks as u64;

    // Tier 1: direct. The first 12 logical blocks live inline.
    let direct_count = (remaining.min(DIRECT_COUNT as u64)) as usize;
    for i in 0..direct_count {
        let p = read_u32_le(i_block, i) as u64;
        if p != 0 {
            data_blocks.push(p);
        }
    }
    remaining = remaining.saturating_sub(direct_count as u64);

    // Tier 2: single indirect.
    let single_blk = read_u32_le(i_block, 12) as u64;
    if remaining > 0 && single_blk != 0 {
        indirect_blocks.push(single_blk);
        let buf = read_block(dev, single_blk, block_size)?;
        let take = remaining.min(ppb as u64) as usize;
        for i in 0..take {
            let p = read_u32_le(&buf, i) as u64;
            if p != 0 {
                data_blocks.push(p);
            }
        }
        remaining = remaining.saturating_sub(take as u64);
    } else {
        remaining = remaining.saturating_sub(ppb as u64);
    }

    // Tier 3: double indirect.
    let double_blk = read_u32_le(i_block, 13) as u64;
    if remaining > 0 && double_blk != 0 {
        indirect_blocks.push(double_blk);
        let outer = read_block(dev, double_blk, block_size)?;
        let outer_take = remaining.min(ppb as u64 * ppb as u64).div_ceil(ppb as u64) as usize;
        for outer_idx in 0..outer_take {
            let inner_blk = read_u32_le(&outer, outer_idx) as u64;
            if inner_blk == 0 {
                remaining = remaining.saturating_sub(ppb as u64);
                continue;
            }
            indirect_blocks.push(inner_blk);
            let inner = read_block(dev, inner_blk, block_size)?;
            let take = remaining.min(ppb as u64) as usize;
            for i in 0..take {
                let p = read_u32_le(&inner, i) as u64;
                if p != 0 {
                    data_blocks.push(p);
                }
            }
            remaining = remaining.saturating_sub(take as u64);
        }
    } else {
        remaining = remaining.saturating_sub(ppb as u64 * ppb as u64);
    }

    // Tier 4: triple indirect.
    let triple_blk = read_u32_le(i_block, 14) as u64;
    if remaining > 0 && triple_blk != 0 {
        indirect_blocks.push(triple_blk);
        let l1 = read_block(dev, triple_blk, block_size)?;
        let l2_count = remaining
            .min(ppb as u64 * ppb as u64 * ppb as u64)
            .div_ceil(ppb as u64 * ppb as u64) as usize;
        for l1_idx in 0..l2_count {
            let l2_blk = read_u32_le(&l1, l1_idx) as u64;
            if l2_blk == 0 {
                remaining = remaining.saturating_sub(ppb as u64 * ppb as u64);
                continue;
            }
            indirect_blocks.push(l2_blk);
            let l2 = read_block(dev, l2_blk, block_size)?;
            let l3_count = remaining.min(ppb as u64 * ppb as u64).div_ceil(ppb as u64) as usize;
            for l2_idx in 0..l3_count {
                let l3_blk = read_u32_le(&l2, l2_idx) as u64;
                if l3_blk == 0 {
                    remaining = remaining.saturating_sub(ppb as u64);
                    continue;
                }
                indirect_blocks.push(l3_blk);
                let l3 = read_block(dev, l3_blk, block_size)?;
                let take = remaining.min(ppb as u64) as usize;
                for i in 0..take {
                    let p = read_u32_le(&l3, i) as u64;
                    if p != 0 {
                        data_blocks.push(p);
                    }
                }
                remaining = remaining.saturating_sub(take as u64);
            }
        }
    }

    // Coalesce data blocks into runs. We sort + merge contiguous addresses.
    data_blocks.sort_unstable();
    data_blocks.dedup();
    let data_runs = coalesce_runs(&data_blocks);

    // Indirect blocks stay as singletons — they're scattered metadata.
    indirect_blocks.sort_unstable();
    indirect_blocks.dedup();

    Ok(FreedBlocks {
        data_runs,
        indirect_blocks,
    })
}

fn read_block(dev: &dyn BlockDevice, block_no: u64, block_size: u32) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; block_size as usize];
    let off = block_no
        .checked_mul(block_size as u64)
        .ok_or(Error::Corrupt("indirect_mut: block byte offset overflow"))?;
    dev.read_at(off, &mut buf)?;
    Ok(buf)
}

fn coalesce_runs(sorted: &[u64]) -> Vec<FreeRun> {
    let mut out: Vec<FreeRun> = Vec::new();
    for &b in sorted {
        if let Some(last) = out.last_mut() {
            if last.start + last.len as u64 == b {
                last.len += 1;
                continue;
            }
        }
        out.push(FreeRun { start: b, len: 1 });
    }
    out
}
