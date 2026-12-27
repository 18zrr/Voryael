// Adapted from rust-fs-ext4 caf015b339a697936289c0b35eff540ea0c76a9b (MIT, see LICENSES/ext4-core.txt).
//! ext4 filesystem creation (mkfs).
//!
//! Standard ext4 layout with a checksummed internal journal. For small
//! volumes with one block of group descriptors:
//!
//! - Block 0 (offset 0..1024)    : zero (boot sector)
//! - Block 0 (offset 1024..2048) : primary superblock
//! - Block 1                     : block group descriptor table
//! - Block 2                     : group 0 block bitmap
//! - Block 3                     : group 0 inode bitmap
//! - Blocks 4..N                 : group 0 inode table
//! - Block (4+itable_blocks)     : root directory data block
//! - The blocks after it         : `/lost+found`'s directory blocks
//!
//! Features enabled: FILETYPE, EXTENTS, 64BIT, METADATA_CSUM, SPARSE_SUPER,
//! LARGE_FILE, HAS_JOURNAL. Inode 8 holds a checksummed internal JBD2 log.
//!
//! Inode 1 is reserved (unused), inode 2 is the root `/` directory, and
//! inode 11, the first one past the reserved range, is `/lost+found`.

use crate::block_io::BlockDevice;
use crate::checksum::{linux_crc32c, Checksummer};
use crate::dir::{self, DirEntryType};
use crate::error::{Error, Result};
use crate::features::{Compat, FsFlavor, Incompat, RoCompat};
use crate::prelude::Vec;

const EXT4_MAGIC: u16 = 0xEF53;
const EXT4_VALID_FS: u16 = 0x0001;
const EXT4_ROOT_INO: u32 = 2;
const I_EXTRA_ISIZE: u16 = 32; // covers checksum_hi, ctime/mtime/atime extra, crtime
const ROOT_MODE: u16 = 0o40755; // S_IFDIR | 0755
/// `/lost+found`: the first inode past the reserved ones (`s_first_ino`),
/// a directory only root may enter, as `mke2fs` makes it (#443).
const LOST_FOUND_INO: u32 = 11;
const LOST_FOUND_MODE: u16 = 0o40700; // S_IFDIR | 0700
const LOST_FOUND_NAME: &[u8] = b"lost+found";
const EXTENT_MAGIC: u16 = 0xF30A;
const JOURNAL_BLOCKS: u32 = 1024;

/// Format an exclusively owned NEW device. UUID generation is the caller's
/// responsibility. Never advertise a valid primary before initializing data.
pub fn format(dev: &dyn BlockDevice, label: &str, uuid: [u8; 16]) -> Result<()> {
    format_inner(dev, label, uuid, false, &mut |_, _| Ok(()))
}

/// Format after the owner has exclusively checked the initial table and
/// entire journal area for zeros. Never infer this from discard support.
pub fn format_verified(
    dev: &dyn BlockDevice,
    label: &str,
    uuid: [u8; 16],
    mut progress: impl FnMut(usize, usize) -> Result<()>,
) -> Result<()> {
    format_inner(dev, label, uuid, true, &mut progress)
}

fn format_inner(
    dev: &dyn BlockDevice,
    label: &str,
    uuid: [u8; 16],
    verified: bool,
    progress: &mut dyn FnMut(usize, usize) -> Result<()>,
) -> Result<()> {
    let bytes = dev.size_bytes();
    if !dev.is_writable() {
        return Err(Error::ReadOnly);
    }
    if uuid == [0; 16]
        || label.len() > 16
        || label.contains('\0')
        || !(16 * 1024 * 1024..=2u64 << 40).contains(&bytes)
        || bytes % 4096 != 0
    {
        return Err(Error::InvalidArgument("ext4 volume size, UUID or label"));
    }
    let mut options = FormatOptions::new(FsFlavor::Ext4);
    if bytes > 32 << 20 && bytes <= crate::MAX_PROFILE_BLOCKS * 4096 {
        // Keep the original geometry through 512 groups. Above that the
        // minimum is one table block per group.
        let groups = bytes.div_ceil(128 << 20) as u32;
        let per_group = if groups == 1 {
            8192
        } else {
            (8192 / groups / 16 * 16).clamp(16, 3072)
        };
        options.inodes_count = Some(groups * per_group);
    }
    if !verified {
        dev.flush()?;
    }
    format_block_groups(
        dev,
        Some(label),
        Some(uuid),
        bytes,
        4096,
        &options,
        verified,
        progress,
    )
}

/// Ranges (512-byte sectors) covering the native formatter and its first
/// mkdir. The installer checks these and confines the writer to them.
pub fn profile_areas(sectors: usize) -> Result<Vec<core::ops::Range<usize>>> {
    const MIB: usize = 2048;
    const GROUP: usize = 128 * MIB;
    if !(16 * MIB..=crate::MAX_PROFILE_BLOCKS as usize * 8).contains(&sectors) || sectors % MIB != 0
    {
        return Err(Error::OutOfBounds);
    }
    let groups = sectors.div_ceil(GROUP);
    let mut areas = Vec::new();
    // Include both ends, including common superblock/signature locations.
    // Group zero holds the journal. Orlov places /profile in group one
    // when it exists. Backup groups carry a whole descriptor table.
    let mut add = |range: core::ops::Range<usize>| {
        if let Some(last) = areas.last_mut() {
            let last: &mut core::ops::Range<usize> = last;
            if range.start <= last.end {
                last.end = last.end.max(range.end);
                return;
            }
        }
        areas.push(range);
    };
    add(0..sectors.min(16 * MIB));
    for group in 1..groups {
        let start = group * GROUP;
        let mut blocks = group_meta_blocks(group as u64, groups.div_ceil(64) as u32) as usize;
        if group + 1 == groups {
            blocks += 1;
        }
        if group == 1 {
            blocks += 256;
        }
        if blocks > 0 {
            add(start..(start + blocks * 8).min(sectors));
        }
    }
    add(sectors - MIB..sectors);
    Ok(areas)
}

/// The most blocks a group may hold: 2^16 - 8, the largest group e2fsprogs
/// will open.
///
/// A group's bitmap block has `8 * block_size` bits, which is the natural
/// group size up to 8 KiB blocks and too many from 16 KiB on (#429).
/// e2fsprogs refuses a larger group as a corrupt superblock ("The ext2
/// superblock is corrupt") before checking anything, so `e2fsck`,
/// `dumpe2fs` and `debugfs` cannot
/// open the volume, and `mke2fs` caps its groups here for the same reason.
pub const MAX_BLOCKS_PER_GROUP: u32 = (1 << 16) - 8;

/// Blocks per group for `block_size`: one bitmap block's worth of bits,
/// capped at [`MAX_BLOCKS_PER_GROUP`] -- the value `mke2fs -b <size>` picks.
fn blocks_per_group_for(block_size: u32) -> u32 {
    (8 * block_size).min(MAX_BLOCKS_PER_GROUP)
}

/// How many blocks `/lost+found` is given at format time.
///
/// `e2fsck` reconnects an orphaned inode into `/lost+found` and has to add
/// an entry to it while repairing, so the directory is made with room to
/// spare rather than one block. What `mke2fs` 1.47 does, read back with
/// `debugfs -R 'stat /lost+found'` at every block size from 1 KiB to
/// 64 KiB: 16 KiB of blocks, never fewer than two, and at most twelve,
/// which is every block reachable from `i_block` without an indirect block
/// on a volume without extents. `tests/mkfs_lost_found_oracle.rs` compares
/// against `mke2fs` directly.
pub(crate) fn lost_found_blocks(block_size: u32) -> u32 {
    (16 * 1024 / block_size).clamp(2, 12)
}

/// The block size `mkfs` uses when the caller does not choose one.
///
/// Named because it was written out at three sites — the CLI's default,
/// its help text, and the library — which is three places to change and
/// two chances to forget. The help text reads it too, and so does
/// `fs_ext4_mkfs` for a block size of 0 (#180).
pub const DEFAULT_BLOCK_SIZE: u32 = 4096;

/// Smallest filesystem block size this formatter will lay out.
pub const MIN_BLOCK_SIZE: u32 = 1024;
/// Largest filesystem block size this formatter will lay out.
pub const MAX_BLOCK_SIZE: u32 = 65536;

/// True if `block_size` is a block size a volume may be formatted with: a
/// power of two in [`MIN_BLOCK_SIZE`]`..=`[`MAX_BLOCK_SIZE`].
///
/// Public because this rule has two enforcers and they must not drift. The
/// formatter checks it on entry, which is the last line of defence. A caller
/// that acquires resources before formatting — the `mkfs.ext4` CLI opens the
/// target read-write and prints a "formatting" line — has to reject the same
/// value *earlier*, and a second hand-written copy of "power of two,
/// 1024..=65536" is one more thing to keep in step. There is one predicate,
/// and both call it.
#[must_use]
pub fn is_valid_block_size(block_size: u32) -> bool {
    block_size.is_power_of_two() && (MIN_BLOCK_SIZE..=MAX_BLOCK_SIZE).contains(&block_size)
}

/// The smallest bytes-per-inode ratio a format accepts: one inode per KiB.
pub const MIN_BYTES_PER_INODE: u32 = 1024;
/// The largest bytes-per-inode ratio a format accepts: one inode per 64 MiB.
pub const MAX_BYTES_PER_INODE: u32 = 64 << 20;

/// The bytes-per-inode ratio `mke2fs` uses for a volume of `volume_bytes`
/// when it is given neither an inode count nor a ratio: one inode per
/// 8 KiB below 3 MiB, per 4 KiB below 512 MiB, per 16 KiB below 4 TiB, per
/// 32 KiB below 16 TiB, and per 64 KiB from there.
///
/// The ratio used is never below the block size (see `inodes_wanted`).
/// `tests/mkfs_default_inode_count_oracle.rs` holds the counts this gives
/// to `mke2fs` either side of 512 MiB and below 3 MiB. The two largest
/// bands are not held to it: a volume that size is beyond what the oracle
/// tier formats.
#[must_use]
pub fn default_bytes_per_inode(volume_bytes: u64) -> u32 {
    const MIB: u64 = 1 << 20;
    const TIB: u64 = 1 << 40;
    match volume_bytes {
        b if b < 3 * MIB => 8 << 10,
        b if b < 512 * MIB => 4 << 10,
        b if b < 4 * TIB => 16 << 10,
        b if b < 16 * TIB => 32 << 10,
        _ => 64 << 10,
    }
}

/// What a format may be asked for beyond the device, label, UUID and block
/// size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatOptions {
    /// The on-disk dialect; see [`format_filesystem_with_flavor`].
    pub flavor: FsFlavor,
    /// How many inodes the volume should have, as `mke2fs -N` takes it, or
    /// `None` for one per [`Self::bytes_per_inode`] bytes of the volume.
    /// A count takes precedence over a ratio.
    ///
    /// The count is spread over the groups as `mke2fs` spreads it: each
    /// group gets `ceil(count / groups)`, rounded up to fill whole
    /// inode-table blocks, then down to whole bytes of the inode bitmap.
    /// Where a table block holds fewer than eight inodes that can leave a
    /// few fewer than asked. A group holds at most 65536 inodes less one
    /// table block's worth, and a count past that is clamped to it. Zero,
    /// a count that leaves group 0 too few inodes for the reserved ones and
    /// `/lost+found`, or one the layout cannot hold -- more inodes in a
    /// group than its bitmap block has bits, or an inode table that leaves
    /// a group no room -- is [`Error::InvalidArgument`], and nothing is
    /// written.
    pub inodes_count: Option<u32>,
    /// One inode for every this many bytes of the volume, as `mke2fs -i`
    /// takes it, or `None` for [`default_bytes_per_inode`] of the volume's
    /// size. The count it gives is spread and rounded as
    /// [`Self::inodes_count`] is. A ratio outside
    /// [`MIN_BYTES_PER_INODE`]`..=`[`MAX_BYTES_PER_INODE`] is
    /// [`Error::InvalidArgument`], and nothing is written.
    pub bytes_per_inode: Option<u32>,
}

impl FormatOptions {
    /// `flavor`, with every other choice left to the formatter.
    pub fn new(flavor: FsFlavor) -> Self {
        Self {
            flavor,
            inodes_count: None,
            bytes_per_inode: None,
        }
    }
}

/// The inodes a group may hold are fewer than this by one inode-table
/// block's worth: 65472, 65408 and 65280 at 16, 32 and 64 KiB blocks with
/// 256-byte inodes. `mke2fs` clamps a larger request to it, and `e2fsck`
/// refuses a superblock past it as corrupt.
/// `tests/mkfs_inode_count_oracle.rs` holds the clamp to `mke2fs`.
const INODES_PER_GROUP_CEILING: u32 = 1 << 16;

/// How many inodes a volume of `volume_bytes` in `block_size` blocks should
/// have: the caller's count, or one per bytes-per-inode ratio of the
/// volume (see [`FormatOptions::inodes_count`] and
/// [`FormatOptions::bytes_per_inode`]).
///
/// The default ratio is never below the block size, so by default a volume
/// never has more inodes than blocks: one per 8 KiB block on 256 MiB, not
/// one per 4 KiB. A ratio the caller chooses is taken as given. Both are
/// what `mke2fs` does, held to it by
/// `tests/mkfs_default_inode_count_oracle.rs`.
fn inodes_wanted(opts: &FormatOptions, volume_bytes: u64, block_size: u32) -> Result<u64> {
    if let Some(count) = opts.inodes_count {
        if count == 0 {
            return Err(Error::InvalidArgument(
                "mkfs: inode count must be at least 1",
            ));
        }
        return Ok(u64::from(count));
    }
    let ratio = opts
        .bytes_per_inode
        .unwrap_or_else(|| default_bytes_per_inode(volume_bytes).max(block_size));
    if !(MIN_BYTES_PER_INODE..=MAX_BYTES_PER_INODE).contains(&ratio) {
        return Err(Error::InvalidArgument(
            "mkfs: bytes per inode must be from 1 KiB to 64 MiB",
        ));
    }
    Ok(volume_bytes / u64::from(ratio))
}

/// Inodes per group for a volume of `groups` groups, from the `wanted`
/// inodes [`inodes_wanted`] gives (see [`FormatOptions::inodes_count`]).
fn inodes_per_group_for(wanted: u64, groups: u64, block_size: u32, inode_size: u16) -> Result<u32> {
    // Up to whole inode-table blocks, then down to whole bytes of the
    // inode bitmap, whose checksum covers `inodes_per_group / 8` bytes:
    // what `mke2fs` does, read back from it at 1, 2 and 4 KiB blocks.
    let per_block = u64::from(block_size / u32::from(inode_size));
    let per_group = wanted.div_ceil(groups).div_ceil(per_block) * per_block;
    let per_group = (per_group / 8 * 8).min(u64::from(INODES_PER_GROUP_CEILING) - per_block);
    // Inode numbers are 1-based and group 0 holds the reserved ones and
    // lost+found, so it needs one past it before a file can be made.
    if per_group <= u64::from(LOST_FOUND_INO) {
        return Err(Error::InvalidArgument(
            "mkfs: too few inodes per group for the reserved inodes and lost+found",
        ));
    }
    if per_group > u64::from(block_size) * 8 {
        return Err(Error::InvalidArgument(
            "mkfs: more inodes per group than one inode bitmap block can track",
        ));
    }
    Ok(per_group as u32)
}

fn set_bitmap_range(bitmap: &mut [u8], start: u64, end: u64) {
    for bit in start..end {
        let byte = (bit / 8) as usize;
        if byte >= bitmap.len() {
            break;
        }
        bitmap[byte] |= 1 << (bit % 8);
    }
}

/// One empty directory block: a single unused entry (`inode = 0`) spanning
/// the block, and the `ext4_dir_entry_tail` checksum slot on metadata_csum
/// volumes, left for the caller to stamp.
fn empty_dir_block(block_size: u32, dir_csum_tail: usize) -> Vec<u8> {
    let mut block = vec![0u8; block_size as usize];
    let usable = block_size as usize - dir_csum_tail;
    // One big tombstone entry that fills the usable region. The dir helper
    // splits this on each add.
    block[0..4].copy_from_slice(&0u32.to_le_bytes()); // inode = 0 (tombstone)
    block[4..6].copy_from_slice(&(usable as u16).to_le_bytes());
    block
}

/// Build the root directory's data block: `.`, `..` and `lost+found`, plus
/// the `ext4_dir_entry_tail` checksum slot on metadata_csum volumes.
fn build_root_dir(block_size: u32, dir_csum_tail: usize, csum: &Checksummer) -> Result<Vec<u8>> {
    let mut root_dir = empty_dir_block(block_size, dir_csum_tail);
    for (ino, name) in [
        (EXT4_ROOT_INO, &b"."[..]),
        (EXT4_ROOT_INO, b".."),
        (LOST_FOUND_INO, LOST_FOUND_NAME),
    ] {
        dir::add_entry_to_block(
            &mut root_dir,
            ino,
            name,
            DirEntryType::Directory,
            true,
            dir_csum_tail,
        )?;
    }

    // Generation 0: a freshly formatted root has never been reused.
    csum.patch_dir_entry_tail(EXT4_ROOT_INO, 0, &mut root_dir);
    Ok(root_dir)
}

/// Build `/lost+found`'s `blocks` directory blocks, back to back: `.` and
/// `..` in the first, and every other block empty, each with its checksum
/// tail on metadata_csum volumes.
fn build_lost_found_dir(
    block_size: u32,
    blocks: u32,
    dir_csum_tail: usize,
    csum: &Checksummer,
) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(blocks as usize * block_size as usize);
    for i in 0..blocks {
        let mut block = empty_dir_block(block_size, dir_csum_tail);
        if i == 0 {
            for (ino, name) in [(LOST_FOUND_INO, &b"."[..]), (EXT4_ROOT_INO, b"..")] {
                dir::add_entry_to_block(
                    &mut block,
                    ino,
                    name,
                    DirEntryType::Directory,
                    true,
                    dir_csum_tail,
                )?;
            }
        }
        csum.patch_dir_entry_tail(LOST_FOUND_INO, 0, &mut block);
        out.extend_from_slice(&block);
    }
    Ok(out)
}

/// Write the block/inode bitmap checksums and the descriptor's own CRC into a
/// block-group descriptor `bgd`.
fn finalize_bgd_checksum(
    bgd: &mut [u8],
    group: u32,
    bb_csum: u32,
    ib_csum: u32,
    desc_size: u16,
    csum: &Checksummer,
) {
    bgd[0x18..0x1A].copy_from_slice(&((bb_csum & 0xFFFF) as u16).to_le_bytes());
    bgd[0x1A..0x1C].copy_from_slice(&((ib_csum & 0xFFFF) as u16).to_le_bytes());
    if desc_size >= 64 {
        bgd[0x38..0x3A].copy_from_slice(&((bb_csum >> 16) as u16).to_le_bytes());
        bgd[0x3A..0x3C].copy_from_slice(&((ib_csum >> 16) as u16).to_le_bytes());
    }
    let mut tmp = bgd.to_vec();
    tmp[0x1E] = 0;
    tmp[0x1F] = 0;
    let bgd_csum = (csum.crc_with_prefix(group, &tmp) & 0xFFFF) as u16;
    bgd[0x1E..0x20].copy_from_slice(&bgd_csum.to_le_bytes());
}

/// The fewest data blocks a short last group must have room for, past its
/// own metadata, to be part of the volume.
///
/// A device whose size is not a whole number of groups ends in a short
/// group. `mke2fs` leaves it off -- the volume is then a little smaller
/// than the device, and the superblock's block count says so -- when it
/// cannot hold its bitmaps, its inode table, any superblock backup and
/// descriptor table copy, and 50 blocks of data besides.
/// `tests/mkfs_short_last_group_oracle.rs` holds the threshold to `mke2fs`
/// either side of it.
const MIN_LAST_GROUP_DATA_BLOCKS: u64 = 50;

/// Blocks at the start of group `g` before its bitmaps: a superblock backup
/// and a copy of the `gdt_blocks`-block descriptor table in the groups
/// that carry one, nothing in the rest.
fn group_meta_blocks(g: u64, gdt_blocks: u32) -> u64 {
    if group_has_super(g) {
        1 + u64::from(gdt_blocks)
    } else {
        0
    }
}

/// Format an ext4 volume as one or more block groups. Superblock + GDT
/// backups follow the classic RO_COMPAT_SPARSE_SUPER rule (groups 0, 1, and
/// powers of 3/5/7); every group gets its own block and inode bitmaps plus an
/// inode table. Classic non-flex_bg layout, journal in group zero.
#[allow(clippy::too_many_lines)]
fn format_block_groups(
    dev: &dyn BlockDevice,
    label: Option<&str>,
    uuid: Option<[u8; 16]>,
    size_bytes: u64,
    block_size: u32,
    opts: &FormatOptions,
    verified: bool,
    progress: &mut dyn FnMut(usize, usize) -> Result<()>,
) -> Result<()> {
    let (inode_size, desc_size, _, dir_csum_tail) = FsFlavor::Ext4.geometry();

    let bs = block_size as u64;
    let log_block_size = (block_size.trailing_zeros() as i32 - 10) as u32;
    let blocks_per_group: u32 = blocks_per_group_for(block_size);
    let bpg = blocks_per_group as u64;
    // The volume is the device's whole groups, and its last short group
    // only when that group can hold its own metadata and
    // MIN_LAST_GROUP_DATA_BLOCKS of data besides. A group left off
    // changes how the inodes are spread -- and, without a count, how many
    // the smaller volume gets -- so every group's inode table changes, and
    // the layout is worked out again until the last group stays. Each pass
    // leaves one group fewer, and a full group always holds its metadata,
    // so this ends.
    let mut blocks_count: u64 = size_bytes / bs;
    let (group_count, gdt_blocks, inodes_per_group, inode_table_blocks) = loop {
        let group_count: u64 = blocks_count.div_ceil(bpg);
        let gdt_blocks: u32 = (group_count * desc_size as u64).div_ceil(bs) as u32;
        let wanted = inodes_wanted(opts, blocks_count * bs, block_size)?;
        let inodes_per_group = inodes_per_group_for(wanted, group_count, block_size, inode_size)?;
        let inode_table_blocks: u32 =
            (inodes_per_group as u64 * inode_size as u64).div_ceil(bs) as u32;
        let last = group_count - 1;
        let last_len = blocks_count - last * bpg;
        // A 1 MiB tail at group 5^6 fits the 245-block descriptor
        // backup, two bitmaps, table and seven data blocks. Keep the
        // exact partition length for native MiB-aligned profiles.
        let last_needs = group_meta_blocks(last, gdt_blocks)
            + 2
            + u64::from(inode_table_blocks)
            + if size_bytes % (1 << 20) == 0 {
                1
            } else {
                MIN_LAST_GROUP_DATA_BLOCKS
            };
        if last > 0 && last_len < last_needs {
            blocks_count = last * bpg;
            continue;
        }
        break (
            group_count,
            gdt_blocks,
            inodes_per_group,
            inode_table_blocks,
        );
    };

    if bpg <= 4 + gdt_blocks as u64 + inode_table_blocks as u64 {
        return Err(Error::InvalidArgument(
            "mkfs: group descriptor table does not fit in a single block group",
        ));
    }

    let inodes_count: u64 = group_count * inodes_per_group as u64;
    if inodes_count > u32::MAX as u64 {
        return Err(Error::InvalidArgument("mkfs: too many inodes for layout"));
    }
    // The reserved inodes, and lost+found (inode 11) past them.
    let total_free_inodes: u64 = inodes_count - u64::from(LOST_FOUND_INO);
    let lf_blocks = lost_found_blocks(block_size);

    let uuid = uuid.ok_or(Error::InvalidArgument("explicit volume UUID required"))?;
    let csum = Checksummer {
        seed: linux_crc32c(!0, &uuid),
        enabled: true,
    };

    // Group `g`'s layout: its length, where its bitmaps and inode table
    // start, how many of its blocks the format uses, and how many it
    // leaves free.
    let layout = |g: u64| -> Result<(u64, u64, u64, u64, u64)> {
        let gstart = g * bpg;
        let glen = bpg.min(blocks_count - gstart);
        let bb_block = gstart + group_meta_blocks(g, gdt_blocks);
        let ib_block = bb_block + 1;
        let it_block = ib_block + 1;
        let data_start = it_block + inode_table_blocks as u64;
        // Group 0 also holds the root's directory block and lost+found's.
        let used = (data_start - gstart)
            + if g == 0 {
                1 + u64::from(lf_blocks + JOURNAL_BLOCKS)
            } else {
                0
            };
        let free = glen.checked_sub(used).ok_or(Error::InvalidArgument(
            "mkfs: group overhead exceeds group size",
        ))?;
        Ok((bb_block, ib_block, it_block, used, free))
    };
    // Every group is laid out before any is written: a short final group
    // too small for its inode table is refused with the device untouched,
    // not after the groups before it have been written.
    for g in 0..group_count {
        layout(g)?;
    }

    let mut gdt = vec![0u8; gdt_blocks as usize * block_size as usize];
    let mut total_free_blocks: u64 = 0;
    let mut root_dir_block: u64 = 0;
    let mut journal_backup = [0; 68];
    let zero = vec![0u8; block_size as usize];
    if !verified {
        dev.write_at(0, &zero)?;
        dev.flush()?;
    }

    for g in 0..group_count {
        let glen = bpg.min(blocks_count - g * bpg);
        let (bb_block, ib_block, it_block, used, free) = layout(g)?;
        if g == 0 {
            root_dir_block = it_block + inode_table_blocks as u64;
        }
        total_free_blocks += free;

        // Classic, non-flex layout. Group zero contains the journal and
        // initial namespace. ext4 requires a real last block bitmap even
        // when the final group is full. Unwritten checksums stay zero.
        let lazy_blocks = g != 0 && g + 1 != group_count;
        let lazy_inodes = g != 0;
        let bgd = &mut gdt[g as usize * desc_size as usize..(g as usize + 1) * desc_size as usize];
        write_bgd_group(
            bgd,
            bb_block,
            ib_block,
            it_block,
            free,
            if lazy_inodes {
                inodes_per_group
            } else {
                inodes_per_group - LOST_FOUND_INO
            },
            if lazy_inodes { 0 } else { 2 },
            desc_size,
        );
        if lazy_inodes {
            let mut flags = crate::bgd::BgdFlags::INODE_UNINIT;
            if lazy_blocks {
                flags |= crate::bgd::BgdFlags::BLOCK_UNINIT;
            }
            bgd[0x12..0x14].copy_from_slice(&flags.bits().to_le_bytes());
            bgd[0x1c..0x1e].copy_from_slice(&(inodes_per_group as u16).to_le_bytes());
            if lazy_blocks {
                finalize_bgd_checksum(bgd, g as u32, 0, 0, desc_size, &csum);
                continue;
            }
        } else {
            bgd[0x12..0x14]
                .copy_from_slice(&crate::bgd::BgdFlags::ITABLE_ZEROED.bits().to_le_bytes());
        }
        let mut block_bitmap = vec![0u8; block_size as usize];
        set_bitmap_range(&mut block_bitmap, 0, used);
        // Pad blocks past a short final group, and the bits past the group
        // when it is smaller than the bitmap block (16 KiB blocks and up),
        // as mke2fs and the kernel both write them:
        set_bitmap_range(&mut block_bitmap, glen, bs * 8);
        let bb_csum = csum.crc(&block_bitmap[..blocks_per_group as usize / 8]);
        dev.write_at(bb_block * bs, &block_bitmap)?;
        if lazy_inodes {
            finalize_bgd_checksum(bgd, g as u32, bb_csum, 0, desc_size, &csum);
            continue;
        }

        let mut inode_bitmap = vec![0u8; block_size as usize];
        if g == 0 {
            set_bitmap_range(&mut inode_bitmap, 0, u64::from(LOST_FOUND_INO));
        }
        set_bitmap_range(&mut inode_bitmap, inodes_per_group as u64, bs * 8);
        let ib_csum = csum.crc(&inode_bitmap[..inodes_per_group as usize / 8]);

        let table_len = if verified { 1 } else { inode_table_blocks };
        let mut inode_table = vec![0u8; table_len as usize * block_size as usize];
        if g == 0 {
            write_dir_inodes(
                &mut inode_table,
                root_dir_block,
                root_dir_block + 1,
                block_size,
                FsFlavor::Ext4,
                inode_size,
                &csum,
            );
            let first = root_dir_block + 1 + u64::from(lf_blocks);
            let len = inode_size as usize;
            write_initial_inode(
                &mut inode_table[7 * len..8 * len],
                InitialInode {
                    ino: 8,
                    mode: 0o100600,
                    links: 1,
                    first_block: first,
                    blocks: JOURNAL_BLOCKS,
                },
                block_size,
                FsFlavor::Ext4,
                inode_size,
                &csum,
            );
            let inode = &inode_table[7 * len..8 * len];
            journal_backup[..60].copy_from_slice(&inode[40..100]);
            journal_backup[64..].copy_from_slice(&inode[4..8]);
            if !verified {
                for block in 1..JOURNAL_BLOCKS {
                    dev.write_at((first + u64::from(block)) * bs, &zero)?;
                }
            }
            dev.write_at(
                first * bs,
                &build_jbd2_superblock(block_size, JOURNAL_BLOCKS, &uuid),
            )?;
        }

        finalize_bgd_checksum(bgd, g as u32, bb_csum, ib_csum, desc_size, &csum);

        dev.write_at(ib_block * bs, &inode_bitmap)?;
        dev.write_at(it_block * bs, &inode_table)?;
    }

    let mut sb = build_superblock(
        inodes_count as u32,
        blocks_count,
        total_free_blocks,
        total_free_inodes as u32,
        0,
        log_block_size,
        blocks_per_group,
        inodes_per_group,
        &uuid,
        label.unwrap_or(""),
        FsFlavor::Ext4,
        inode_size,
        desc_size,
        8,
    );
    sb[0xfd] = 1;
    sb[0x10c..0x150].copy_from_slice(&journal_backup);
    let c = linux_crc32c(!0, &sb[..0x3FC]);
    sb[0x3FC..0x400].copy_from_slice(&c.to_le_bytes());

    let root_dir = build_root_dir(block_size, dir_csum_tail, &csum)?;
    let lost_found = build_lost_found_dir(block_size, lf_blocks, dir_csum_tail, &csum)?;

    let total = (0..group_count).filter(|&g| group_has_super(g)).count() * gdt.len();
    let mut done = 0;
    let mut write_table = |at: u64| -> Result<()> {
        for chunk in gdt.chunks(64 * 1024) {
            progress(done, total)?;
            dev.write_at(at + (done % gdt.len()) as u64, chunk)?;
            done += chunk.len();
        }
        Ok(())
    };
    write_table(bs)?;
    dev.write_at(root_dir_block * bs, &root_dir)?;
    dev.write_at((root_dir_block + 1) * bs, &lost_found)?;

    // Superblock/GDT backups go into sparse-super groups 0, 1, and further
    // following powers of 3/5/7.
    //
    // Each backup is a verbatim GDT combined with a copy of the primary
    // superblock differing only in `s_block_group_nr` (and thus its checksum);
    // `e2fsck` reads them to recover a damaged primary block. The backup
    // superbock sits at offset 0 of the group's first block, with the GDT copy
    // in the blocks immediately after.
    for g in 1..group_count {
        if !group_has_super(g) {
            continue;
        }
        let gstart = g * bpg;
        let mut sb_blk = vec![0u8; block_size as usize];
        sb_blk[..sb.len()].copy_from_slice(&sb);
        sb_blk[0x5A..0x5C].copy_from_slice(&(g as u16).to_le_bytes());
        let c = linux_crc32c(!0, &sb_blk[..0x3FC]);
        sb_blk[0x3FC..0x400].copy_from_slice(&c.to_le_bytes());
        dev.write_at(gstart * bs, &sb_blk)?;
        write_table((gstart + 1) * bs)?;
    }

    dev.flush()?;
    dev.write_at(crate::superblock::SUPERBLOCK_OFFSET, &sb)?;
    dev.flush()?;
    progress(total, total)
}

/// True if block group `g` carries a superblock + GDT backup.
///
/// `mkfs` always writes the classic sparse layout, so it asks for that
/// rule directly. Reading an existing filesystem must not — see
/// [`crate::superblock::Superblock::group_has_super`], which consults the
/// flags, because the filesystem in hand may have been made by something
/// that chose differently.
pub(crate) use crate::superblock::classic_sparse_super as group_has_super;

/// Build a clean JBD2 v2 superblock for a fresh ext4 journal. Layout per
/// `jbd2.rs` module docs (big-endian throughout, magic 0xc03b3998 + V2
/// block_type = 4). All fields zero except the spec-required ones:
/// `block_size`, `max_len`, `first = 1` (block 0 is the JSB itself),
/// `sequence = 1` (replay starts here on first mount), `start = 0`
/// (journal is clean — nothing to replay), per-volume `uuid`.
pub(crate) fn build_jbd2_superblock(block_size: u32, max_len: u32, uuid: &[u8; 16]) -> Vec<u8> {
    let mut buf = vec![0u8; block_size as usize];
    // Header: magic + block_type + h_sequence (big-endian).
    buf[0x00..0x04].copy_from_slice(&crate::jbd2::JBD2_MAGIC_NUMBER.to_be_bytes());
    buf[0x04..0x08].copy_from_slice(&crate::jbd2::JBD2_SUPERBLOCK_V2.to_be_bytes());
    buf[0x08..0x0C].copy_from_slice(&1u32.to_be_bytes()); // h_sequence
                                                          // s_blocksize, s_maxlen, s_first, s_sequence, s_start, s_errno.
    buf[0x0C..0x10].copy_from_slice(&block_size.to_be_bytes());
    buf[0x10..0x14].copy_from_slice(&max_len.to_be_bytes());
    buf[0x14..0x18].copy_from_slice(&1u32.to_be_bytes()); // s_first = 1
    buf[0x18..0x1C].copy_from_slice(&1u32.to_be_bytes()); // s_sequence = 1
    buf[0x1C..0x20].copy_from_slice(&0u32.to_be_bytes()); // s_start = 0 (clean)
                                                          // s_errno = 0 (already zero from vec init)
    use crate::jbd2::JbdIncompat as J;
    let flags = J::REVOKE | J::BIT64 | J::CSUM_V3;
    buf[0x28..0x2c].copy_from_slice(&flags.bits().to_be_bytes());
    buf[0x30..0x40].copy_from_slice(uuid);
    buf[0x40..0x44].copy_from_slice(&1u32.to_be_bytes()); // s_nr_users = 1
    buf[0x50] = 4;
    let sum = linux_crc32c(!0, &buf[..1024]);
    buf[0xfc..0x100].copy_from_slice(&sum.to_be_bytes());
    buf
}

fn build_superblock(
    inodes_count: u32,
    blocks_count: u64,
    free_blocks: u64,
    free_inodes: u32,
    first_data_block: u32,
    log_block_size: u32,
    blocks_per_group: u32,
    inodes_per_group: u32,
    uuid: &[u8; 16],
    label: &str,
    flavor: FsFlavor,
    inode_size: u16,
    desc_size: u16,
    journal_inum: u32,
) -> Vec<u8> {
    let mut sb = vec![0u8; 1024];

    let blocks_lo = (blocks_count & 0xFFFF_FFFF) as u32;
    let blocks_hi = (blocks_count >> 32) as u32;
    let free_lo = (free_blocks & 0xFFFF_FFFF) as u32;
    let free_hi = (free_blocks >> 32) as u32;

    sb[0x00..0x04].copy_from_slice(&inodes_count.to_le_bytes());
    sb[0x04..0x08].copy_from_slice(&blocks_lo.to_le_bytes());
    // 0x08..0x0C s_r_blocks_count_lo (reserved blocks) — 0 is fine.
    sb[0x0C..0x10].copy_from_slice(&free_lo.to_le_bytes());
    sb[0x10..0x14].copy_from_slice(&free_inodes.to_le_bytes());
    sb[0x14..0x18].copy_from_slice(&first_data_block.to_le_bytes());
    sb[0x18..0x1C].copy_from_slice(&log_block_size.to_le_bytes());
    // 0x1C..0x20 s_log_cluster_size — must mirror s_log_block_size when bigalloc off.
    sb[0x1C..0x20].copy_from_slice(&log_block_size.to_le_bytes());
    sb[0x20..0x24].copy_from_slice(&blocks_per_group.to_le_bytes());
    // 0x24..0x28 s_clusters_per_group (mirrors blocks_per_group, no bigalloc).
    sb[0x24..0x28].copy_from_slice(&blocks_per_group.to_le_bytes());
    sb[0x28..0x2C].copy_from_slice(&inodes_per_group.to_le_bytes());

    // s_mtime, s_wtime stay 0 — ext4 spec allows; no Y2038 trap here.
    // s_mnt_count = 0, s_max_mnt_count = 0xFFFF (no fsck nag).
    sb[0x34..0x36].copy_from_slice(&0u16.to_le_bytes()); // mnt_count
    sb[0x36..0x38].copy_from_slice(&0xFFFFu16.to_le_bytes()); // max_mnt_count

    sb[0x38..0x3A].copy_from_slice(&EXT4_MAGIC.to_le_bytes());
    sb[0x3A..0x3C].copy_from_slice(&EXT4_VALID_FS.to_le_bytes()); // state
    sb[0x3C..0x3E].copy_from_slice(&1u16.to_le_bytes()); // errors = continue
    sb[0x3E..0x40].copy_from_slice(&0u16.to_le_bytes()); // minor_rev_level

    // 0x40..0x44 s_lastcheck = 0
    // 0x44..0x48 s_checkinterval = 0
    sb[0x48..0x4C].copy_from_slice(&0u32.to_le_bytes()); // creator_os = 0 (Linux)

    sb[0x4C..0x50].copy_from_slice(&1u32.to_le_bytes()); // rev_level = DYNAMIC
    sb[0x50..0x52].copy_from_slice(&0u16.to_le_bytes()); // def_resuid
    sb[0x52..0x54].copy_from_slice(&0u16.to_le_bytes()); // def_resgid

    // Dynamic-rev fields.
    sb[0x54..0x58].copy_from_slice(&11u32.to_le_bytes()); // first_ino (>= 11 reserved-end)
    sb[0x58..0x5A].copy_from_slice(&inode_size.to_le_bytes());
    sb[0x5A..0x5C].copy_from_slice(&0u16.to_le_bytes()); // block_group_nr (this SB's group = 0)

    // Per-flavor feature bits. Ext2 advertises FILETYPE only (so directory
    // entries carry a file_type byte); ext4 layers on EXTENTS + 64BIT for
    // wide block addressing and METADATA_CSUM for the on-disk CRCs the
    // checksum_type=crc32c byte selects below.
    //
    // Every flavor carries LARGE_FILE, as `mke2fs` sets it by default
    // (`tests/large_file_oracle.rs` compares the two with `dumpe2fs`):
    // without it a regular file past 2 GiB - 1 is an error to `e2fsck`.
    let (feat_compat, feat_incompat, feat_ro_compat): (u32, u32, u32) = match flavor {
        FsFlavor::Ext2 => (0u32, Incompat::FILETYPE.bits(), RoCompat::LARGE_FILE.bits()),
        FsFlavor::Ext3 => (
            // HAS_JOURNAL signals that `s_journal_inum` (set below) names a
            // valid journal inode. Mounters that don't grok HAS_JOURNAL will
            // (correctly) refuse the volume — historically that's how ext2-
            // only drivers stayed safe in the face of a dirty ext3 journal.
            Compat::HAS_JOURNAL.bits(),
            Incompat::FILETYPE.bits(),
            RoCompat::LARGE_FILE.bits(),
        ),
        FsFlavor::Ext4 => (
            Compat::HAS_JOURNAL.bits(),
            Incompat::FILETYPE.bits() | Incompat::EXTENTS.bits() | Incompat::BIT64.bits(),
            // SPARSE_SUPER: backups in groups 0, 1, and powers of 3/5/7.
            RoCompat::METADATA_CSUM.bits()
                | RoCompat::SPARSE_SUPER.bits()
                | RoCompat::LARGE_FILE.bits(),
        ),
    };
    sb[0x5C..0x60].copy_from_slice(&feat_compat.to_le_bytes());
    sb[0x60..0x64].copy_from_slice(&feat_incompat.to_le_bytes());
    sb[0x64..0x68].copy_from_slice(&feat_ro_compat.to_le_bytes());

    sb[0x68..0x78].copy_from_slice(uuid);

    // Volume label — 16 bytes, NUL-padded.
    let lbl = label.as_bytes();
    let n = lbl.len().min(16);
    sb[0x78..0x78 + n].copy_from_slice(&lbl[..n]);

    // s_last_mounted (64 bytes at 0x88) stays zero.
    // Algorithm bits / prealloc / reserved (0xC8..0xD8) zero.

    // Internal journal inode number, not an external journal device.
    // 0xE0..0xE4 is s_journal_inum, which the line below writes. The two
    // comments that used to sit here named it 0xDC (s_journal_dev) and
    // then claimed 0xE0 was s_last_orphan — contradicting the write
    // immediately above them and this crate's own reader, which parses
    // the journal inode from 0xE0 and documents s_last_orphan at 0xE8.
    //
    // s_journal_dev (0xE4) and s_last_orphan (0xE8) are both left zero;
    // neither is written here.
    sb[0xE0..0xE4].copy_from_slice(&journal_inum.to_le_bytes());
    // 0xEC..0xFC s_hash_seed[4] — pick a stable nonzero seed. (Only matters
    // if HTree is in play; we don't set DIR_INDEX, but ext4 formatter still seeds
    // these so tools don't whine.)
    //
    // AT 0xEC, NOT 0xE4 (#225). Written eight bytes early, the seed put
    // 0xC1A2B3C4 in s_journal_dev and 0xD5E6F7A8 in s_last_orphan -- an
    // orphan chain headed by inode 3,588,683,688 on every fresh volume,
    // which the first mount then "recovered" -- and left the last half of
    // the seed zero.
    sb[0xEC..0xF0].copy_from_slice(&0xC1A2B3C4u32.to_le_bytes());
    sb[0xF0..0xF4].copy_from_slice(&0xD5E6F7A8u32.to_le_bytes());
    sb[0xF4..0xF8].copy_from_slice(&0xB9CADBECu32.to_le_bytes());
    sb[0xF8..0xFC].copy_from_slice(&0xFD0E1F2Au32.to_le_bytes());

    sb[0xFC] = 1; // s_def_hash_version = HALF_MD4
                  // 0xFD reserved_char_pad
                  // 0xFE..0x100 s_desc_size
                  // s_desc_size: only meaningful when INCOMPAT_64BIT is set (i.e. ext4).
                  // Spec says leave 0 for legacy 32-byte BGDs; the reader treats 0 as 32.
    let on_disk_desc_size: u16 = if matches!(flavor, FsFlavor::Ext4) {
        desc_size
    } else {
        0
    };
    sb[0xFE..0x100].copy_from_slice(&on_disk_desc_size.to_le_bytes());

    // 0x100..0x104 s_default_mount_opts = 0
    // 0x104..0x108 s_first_meta_bg     = 0 (no META_BG)
    // 0x108..0x10C s_mkfs_time         = 0
    // 0x10C..0x14C s_jnl_blocks[17]    = 0

    // s_blocks_count_hi at 0x150 (64BIT).
    sb[0x150..0x154].copy_from_slice(&blocks_hi.to_le_bytes());
    // s_r_blocks_count_hi 0x154 = 0.
    sb[0x158..0x15C].copy_from_slice(&free_hi.to_le_bytes()); // free_blocks_count_hi

    // s_min_extra_isize / s_want_extra_isize (0x15C / 0x15E): only meaningful
    // when on-disk inodes carry the post-128 extra section (ext4 with
    // 256-byte inodes). Ext2's 128-byte inodes leave both fields zero.
    if inode_size >= 160 {
        sb[0x15C..0x15E].copy_from_slice(&I_EXTRA_ISIZE.to_le_bytes());
        sb[0x15E..0x160].copy_from_slice(&I_EXTRA_ISIZE.to_le_bytes());
    }

    // s_flags 0x160..0x164: bit 0 = signed dirhash (matches ext4 formatter default).
    sb[0x160..0x164].copy_from_slice(&0x1u32.to_le_bytes());

    // 0x164..0x166 s_raid_stride / 0x166..0x168 mmp_update_interval / etc — zero.

    // s_kbytes_written at 0x148..0x150 = 0 (no writes yet).

    // s_inode_size at 0x58 already set; s_min_extra_isize done above.

    // s_log_groups_per_flex (0x174) — 0 means flex_bg disabled.

    // s_checksum_type at 0x175 = 1 (crc32c) when METADATA_CSUM is on. Ext2
    // leaves it 0 (no algorithm) since no on-disk checksums are written.
    if matches!(flavor, FsFlavor::Ext4) {
        sb[0x175] = 1;
    }

    // s_encryption_level (0x176) reserved-pad (0x177) zero.

    // s_kbytes_written (0x148): 0.

    // s_snapshot_inum / list / id_xattr — zero.

    // s_creator_os already 0.

    // Leave s_checksum (0x3FC..0x400) as zero — caller patches it.
    sb
}

#[allow(clippy::too_many_arguments)]
fn write_bgd_group(
    out: &mut [u8],
    block_bitmap_block: u64,
    inode_bitmap_block: u64,
    inode_table_block: u64,
    free_blocks: u64,
    free_inodes: u32,
    used_dirs: u32,
    desc_size: u16,
) {
    // Lo halves: present in both 32-byte and 64-byte BGD layouts.
    out[0x00..0x04].copy_from_slice(&(block_bitmap_block as u32).to_le_bytes());
    out[0x04..0x08].copy_from_slice(&(inode_bitmap_block as u32).to_le_bytes());
    out[0x08..0x0C].copy_from_slice(&(inode_table_block as u32).to_le_bytes());
    out[0x0C..0x0E].copy_from_slice(&(free_blocks as u16).to_le_bytes());
    out[0x0E..0x10].copy_from_slice(&(free_inodes as u16).to_le_bytes());
    out[0x10..0x12].copy_from_slice(&(used_dirs as u16).to_le_bytes());
    out[0x12..0x14].copy_from_slice(&0u16.to_le_bytes()); // bg_flags = 0 (initialised)
                                                          // 0x14..0x18 exclude_bitmap reserved.
                                                          // 0x18..0x1A block_bitmap_csum_lo, 0x1A..0x1C inode_bitmap_csum_lo — leave 0;
                                                          // only validated on metadata_csum volumes.
    out[0x1C..0x1E].copy_from_slice(&0u16.to_le_bytes()); // itable_unused_lo
                                                          // 0x1E..0x20 checksum — patched after struct is complete.

    // 64-bit hi halves only present in the 64-byte BGD layout.
    if desc_size >= 64 {
        out[0x20..0x24].copy_from_slice(&((block_bitmap_block >> 32) as u32).to_le_bytes());
        out[0x24..0x28].copy_from_slice(&((inode_bitmap_block >> 32) as u32).to_le_bytes());
        out[0x28..0x2C].copy_from_slice(&((inode_table_block >> 32) as u32).to_le_bytes());
        // The high halves of the counts. A group never holds 65536 inodes
        // (`INODES_PER_GROUP_CEILING`), so the inode and directory ones are
        // zero, but they are written from the counts all the same.
        out[0x2C..0x2E].copy_from_slice(&((free_blocks >> 16) as u16).to_le_bytes()); // free_blocks_hi
        out[0x2E..0x30].copy_from_slice(&((free_inodes >> 16) as u16).to_le_bytes()); // free_inodes_hi
        out[0x30..0x32].copy_from_slice(&((used_dirs >> 16) as u16).to_le_bytes()); // used_dirs_hi
        out[0x32..0x34].copy_from_slice(&0u16.to_le_bytes()); // itable_unused_hi
                                                              // 0x34..0x38 reserved
        out[0x38..0x3A].copy_from_slice(&0u16.to_le_bytes()); // bb_csum_hi
        out[0x3A..0x3C].copy_from_slice(&0u16.to_le_bytes()); // ib_csum_hi
                                                              // 0x3C..0x40 reserved
    }
}

/// Write the two directories a fresh volume holds into group 0's inode
/// table: the root (inode 2), one block at `root_dir_block`, and
/// `/lost+found` (inode 11), [`lost_found_blocks`] blocks from
/// `lost_found_start`.
fn write_dir_inodes(
    inode_table: &mut [u8],
    root_dir_block: u64,
    lost_found_start: u64,
    block_size: u32,
    flavor: FsFlavor,
    inode_size: u16,
    csum: &Checksummer,
) {
    let slot = |ino: u32| {
        let off = (ino as usize - 1) * inode_size as usize;
        off..off + inode_size as usize
    };
    // The root's links: its own `.` and `..`, and lost+found's `..`.
    write_initial_inode(
        &mut inode_table[slot(EXT4_ROOT_INO)],
        InitialInode {
            ino: EXT4_ROOT_INO,
            mode: ROOT_MODE,
            links: 3,
            first_block: root_dir_block,
            blocks: 1,
        },
        block_size,
        flavor,
        inode_size,
        csum,
    );
    write_initial_inode(
        &mut inode_table[slot(LOST_FOUND_INO)],
        InitialInode {
            ino: LOST_FOUND_INO,
            mode: LOST_FOUND_MODE,
            links: 2,
            first_block: lost_found_start,
            blocks: lost_found_blocks(block_size),
        },
        block_size,
        flavor,
        inode_size,
        csum,
    );
}

/// An initial inode `mkfs` writes: its number, mode and link count, and
/// the contiguous run of `blocks` blocks from `first_block` that holds it.
struct InitialInode {
    ino: u32,
    mode: u16,
    links: u16,
    first_block: u64,
    blocks: u32,
}

/// Write one initial inode. Layout depends on `flavor`: ext4 maps the run
/// with one extent in an extent header in `i_block`; ext2/3 use direct
/// pointers, one per block, which is why a run is at most twelve blocks.
/// The inode checksum is stamped on metadata_csum volumes.
fn write_initial_inode(
    slot: &mut [u8],
    dir: InitialInode,
    block_size: u32,
    flavor: FsFlavor,
    inode_size: u16,
    csum: &Checksummer,
) {
    assert!(
        (1..=12).contains(&dir.blocks) || (dir.ino == 8 && dir.blocks == JOURNAL_BLOCKS),
        "invalid initial extent"
    );
    let size = dir.blocks * block_size;
    slot[0x00..0x02].copy_from_slice(&dir.mode.to_le_bytes()); // i_mode
    slot[0x04..0x08].copy_from_slice(&size.to_le_bytes()); // i_size_lo
                                                           // i_atime, i_ctime, i_mtime — left zero; mkfs convention but not required.
    slot[0x1A..0x1C].copy_from_slice(&dir.links.to_le_bytes()); // i_links_count
                                                                // i_blocks_lo: 512-byte units.
    slot[0x1C..0x20].copy_from_slice(&(size / 512).to_le_bytes());

    if flavor.uses_extents() {
        // i_flags: EXT4_EXTENTS_FL
        slot[0x20..0x24].copy_from_slice(&crate::inode::InodeFlags::EXTENTS.bits().to_le_bytes());

        // i_block[60]: extent header + one extent.
        // Header: magic, entries=1, max=4, depth=0, generation=0
        slot[0x28..0x2A].copy_from_slice(&EXTENT_MAGIC.to_le_bytes());
        slot[0x2A..0x2C].copy_from_slice(&1u16.to_le_bytes()); // entries
        slot[0x2C..0x2E].copy_from_slice(&4u16.to_le_bytes()); // max
        slot[0x2E..0x30].copy_from_slice(&0u16.to_le_bytes()); // depth
        slot[0x30..0x34].copy_from_slice(&0u32.to_le_bytes()); // generation
                                                               // First extent at 0x34..0x40: ee_block (logical 0), ee_len,
                                                               // ee_start_hi, ee_start_lo. The rest of i_block stays zero.
        slot[0x34..0x38].copy_from_slice(&0u32.to_le_bytes()); // ee_block
        slot[0x38..0x3A].copy_from_slice(&(dir.blocks as u16).to_le_bytes()); // ee_len
        slot[0x3A..0x3C].copy_from_slice(&((dir.first_block >> 32) as u16).to_le_bytes());
        slot[0x3C..0x40].copy_from_slice(&(dir.first_block as u32).to_le_bytes());
    } else {
        // ext2/3: i_flags clear, i_block[0..blocks] = direct pointers to the
        // run. ext2/3 cap addresses at 32 bits, so the high half of the run
        // is asserted zero by the geometry the caller picked (single-group
        // volumes fit comfortably in u32).
        debug_assert!(
            dir.first_block + u64::from(dir.blocks) <= u32::MAX as u64,
            "ext2 i_block pointer overflow"
        );
        slot[0x20..0x24].copy_from_slice(&0u32.to_le_bytes()); // i_flags = 0
        for i in 0..dir.blocks as usize {
            let block = (dir.first_block + i as u64) as u32;
            slot[0x28 + 4 * i..0x2C + 4 * i].copy_from_slice(&block.to_le_bytes());
        }
    }

    slot[0x64..0x68].copy_from_slice(&0u32.to_le_bytes()); // i_generation
                                                           // i_file_acl_lo (0x68), i_size_hi (0x6C), obso_faddr (0x70) — zero.
                                                           // i_blocks_hi (0x74), i_file_acl_hi (0x76), i_uid_hi (0x78), i_gid_hi (0x7A)
                                                           // — zero. i_checksum_lo at 0x7C — patched below when csum is on.

    // Extra section (only present when on-disk inode size >= 160 bytes).
    // Ext2's 128-byte inodes skip this entirely.
    if inode_size >= 160 && slot.len() > 0x80 {
        slot[0x80..0x82].copy_from_slice(&I_EXTRA_ISIZE.to_le_bytes());
        // i_checksum_hi (0x82..0x84) patched below on csum volumes.
        // 0x84..0x98 *_extra timestamps + crtime — zero.
    }

    if csum.enabled {
        csum.patch_inode_checksum(dir.ino, 0, slot);
    }
}
