// Adapted from rust-fs-ext4 caf015b339a697936289c0b35eff540ea0c76a9b (MIT, see LICENSES/ext4-core.txt).
//! Extent tree traversal.
//!
//! Spec: kernel.org/doc/html/latest/filesystems/ext4/blockmap.html#extent-tree
//!
//! When `EXT4_EXTENTS_FL` is set on an inode, the 60-byte `i_block` field holds
//! an `ext4_extent_header` followed by entries. Entries are one of:
//!
//! - **Leaf** (`eh_depth == 0`): `ext4_extent` records mapping logical blocks
//!   to physical blocks.
//! - **Internal** (`eh_depth > 0`): `ext4_extent_idx` records pointing at child
//!   blocks containing further `ext4_extent_header` + entries.
//!
//! Each on-disk node is 12 bytes:
//! ```text
//!  ext4_extent_header (12 bytes):
//!    0x00 u16 eh_magic      (0xF30A)
//!    0x02 u16 eh_entries    (number of valid entries)
//!    0x04 u16 eh_max        (max entries this node can hold)
//!    0x06 u16 eh_depth      (0 = leaf, else internal)
//!    0x08 u32 eh_generation
//!
//!  ext4_extent (leaf, 12 bytes):
//!    0x00 u32 ee_block      (first logical block)
//!    0x04 u16 ee_len        (number of blocks; >32768 means uninitialized)
//!    0x06 u16 ee_start_hi   (upper 16 bits of physical block)
//!    0x08 u32 ee_start_lo   (lower 32 bits of physical block)
//!
//!  ext4_extent_idx (internal, 12 bytes):
//!    0x00 u32 ei_block      (first logical block in subtree)
//!    0x04 u32 ei_leaf_lo    (lower 32 bits of child physical block)
//!    0x08 u16 ei_leaf_hi    (upper 16 bits of child physical block)
//!    0x0A u16 ei_unused
//! ```
//!
//! Uninitialized extents: when `ee_len > 32768`, the extent is a pre-allocated
//! hole — reads return zeros. The actual length is `ee_len - 32768`. Writes
//! convert it to initialised by clearing the high bit.
//!
//! Checksums: when `METADATA_CSUM` or `GDT_CSUM` is enabled, each extent block
//! (i.e. internal-node data, not the inline i_block) has a trailing
//! `ext4_extent_tail` (4-byte CRC32c), verified as each block is read.

use crate::block_io::BlockDevice;
use crate::checksum::Checksummer;
use crate::error::{Error, Result};
use crate::prelude::Vec;

/// Context for verifying extent-block tail checksums during a tree walk.
///
/// Pass `Some(&ctx)` to `lookup_verified` / `map_logical_verified` /
/// `collect_all_verified` when reading a real on-disk extent tree under
/// a `metadata_csum` filesystem. Each off-inode block's
/// `ext4_extent_tail.et_checksum` is verified against
/// `crc32c(seed, ino_le, gen_le, block[..len-4])`.
///
/// Pass `None` to skip verification (tests, callers without a `Filesystem`).
#[derive(Clone, Copy)]
pub struct ExtentVerifyCtx<'a> {
    /// Inode number that owns this extent tree.
    pub ino: u32,
    /// Inode `generation` field (salts the per-inode CRC).
    pub generation: u32,
    /// Mount-wide checksummer (skipped when `csum.enabled == false`).
    pub csum: &'a Checksummer,
}

impl<'a> ExtentVerifyCtx<'a> {
    /// True if every off-inode node read should be CRC-verified.
    fn active(&self) -> bool {
        self.csum.enabled
    }
}

/// Magic number at the start of every extent header.
pub const EXT4_EXT_MAGIC: u16 = 0xF30A;

/// High bit flag on `ee_len` marking an uninitialised (pre-allocated) extent.
/// Actual length = `ee_len & 0x7FFF` if `ee_len > EXT_INIT_MAX_LEN`.
pub const EXT_INIT_MAX_LEN: u16 = 32768;

/// Bytes per on-disk extent node (header or entry).
pub const EXT4_EXT_NODE_SIZE: usize = 12;

/// Maximum extent tree depth we will descend. ext4 spec puts the hard
/// limit at 5; anything above that is a pathological / malformed image
/// and we bail out rather than chase pointers forever.
pub const EXT4_EXT_MAX_DEPTH: u16 = 5;

/// Header at the start of every extent tree node.
#[derive(Debug, Clone, Copy)]
pub struct ExtentHeader {
    pub magic: u16,
    pub entries: u16,
    pub max: u16,
    pub depth: u16,
    pub generation: u32,
}

impl ExtentHeader {
    pub fn parse(raw: &[u8]) -> Result<Self> {
        if raw.len() < EXT4_EXT_NODE_SIZE {
            return Err(Error::CorruptExtentTree("header buffer too small"));
        }
        let magic = u16::from_le_bytes(raw[0x00..0x02].try_into().unwrap());
        let entries = u16::from_le_bytes(raw[0x02..0x04].try_into().unwrap());
        let max = u16::from_le_bytes(raw[0x04..0x06].try_into().unwrap());
        let depth = u16::from_le_bytes(raw[0x06..0x08].try_into().unwrap());
        let generation = u32::from_le_bytes(raw[0x08..0x0C].try_into().unwrap());

        if magic != EXT4_EXT_MAGIC {
            return Err(Error::CorruptExtentTree("bad extent header magic"));
        }
        if entries > max {
            return Err(Error::CorruptExtentTree("entries > max"));
        }
        Ok(Self {
            magic,
            entries,
            max,
            depth,
            generation,
        })
    }

    pub fn is_leaf(&self) -> bool {
        self.depth == 0
    }
}

/// Leaf extent: maps `[ee_block, ee_block+ee_len)` logical to physical.
#[derive(Debug, Clone, Copy)]
pub struct Extent {
    /// First logical block number covered by this extent.
    pub logical_block: u32,
    /// Number of contiguous blocks (after masking the uninit flag).
    pub length: u16,
    /// Physical block where the data lives (assembled from hi/lo).
    pub physical_block: u64,
    /// True if this extent is a pre-allocated hole (reads return zeros).
    pub uninitialized: bool,
}

impl Extent {
    pub fn parse(raw: &[u8]) -> Result<Self> {
        if raw.len() < EXT4_EXT_NODE_SIZE {
            return Err(Error::CorruptExtentTree("leaf extent buffer too small"));
        }
        let logical_block = u32::from_le_bytes(raw[0x00..0x04].try_into().unwrap());
        let ee_len = u16::from_le_bytes(raw[0x04..0x06].try_into().unwrap());
        let start_hi = u16::from_le_bytes(raw[0x06..0x08].try_into().unwrap());
        let start_lo = u32::from_le_bytes(raw[0x08..0x0C].try_into().unwrap());

        let (length, uninitialized) = if ee_len > EXT_INIT_MAX_LEN {
            (ee_len - EXT_INIT_MAX_LEN, true)
        } else {
            (ee_len, false)
        };
        let physical_block = ((start_hi as u64) << 32) | start_lo as u64;

        Ok(Self {
            logical_block,
            length,
            physical_block,
            uninitialized,
        })
    }

    /// Does this extent cover the given logical block?
    pub fn contains(&self, logical: u64) -> bool {
        let start = self.logical_block as u64;
        let end = start + self.length as u64;
        logical >= start && logical < end
    }

    /// Physical block corresponding to `logical` (caller must check contains()).
    pub fn map(&self, logical: u64) -> u64 {
        debug_assert!(self.contains(logical));
        self.physical_block + (logical - self.logical_block as u64)
    }
}

/// Internal (index) node pointing at a child extent block.
#[derive(Debug, Clone, Copy)]
pub struct ExtentIdx {
    /// First logical block in the subtree rooted at this index.
    pub logical_block: u32,
    /// Physical block holding the child header + entries.
    pub leaf_block: u64,
}

impl ExtentIdx {
    pub fn parse(raw: &[u8]) -> Result<Self> {
        if raw.len() < EXT4_EXT_NODE_SIZE {
            return Err(Error::CorruptExtentTree("index entry buffer too small"));
        }
        let logical_block = u32::from_le_bytes(raw[0x00..0x04].try_into().unwrap());
        let leaf_lo = u32::from_le_bytes(raw[0x04..0x08].try_into().unwrap());
        let leaf_hi = u16::from_le_bytes(raw[0x08..0x0A].try_into().unwrap());
        // 0x0A..0x0C reserved.
        let leaf_block = ((leaf_hi as u64) << 32) | leaf_lo as u64;
        Ok(Self {
            logical_block,
            leaf_block,
        })
    }
}

/// Traverse the extent tree rooted in `inode.block` and find the extent covering
/// the given logical block. Reads internal-node blocks via `dev` as needed.
///
/// Returns `Ok(None)` if the logical block falls in a sparse hole (no extent
/// covers it). Returns `Ok(Some(extent))` if a mapping was found.
pub fn lookup(
    root: &[u8],
    dev: &dyn BlockDevice,
    block_size: u32,
    logical_block: u64,
) -> Result<Option<Extent>> {
    lookup_verified(root, dev, block_size, logical_block, None)
}

/// Same as `lookup`, but verifies each off-inode internal-node block's
/// `ext4_extent_tail.et_checksum` when `ctx` is `Some` and enabled.
///
/// A mismatch returns `Error::BadChecksum { what: "extent block" }`.
pub fn lookup_verified(
    root: &[u8],
    dev: &dyn BlockDevice,
    block_size: u32,
    logical_block: u64,
    ctx: Option<&ExtentVerifyCtx>,
) -> Result<Option<Extent>> {
    lookup_run(root, dev, block_size, logical_block, ctx).map(|(extent, _)| extent)
}

/// Return the next possible mapping boundary as well as the current
/// mapping. A hole can extend to the next leaf or across several levels
/// of the index. Keep only the nearest successor on the descent.
pub(crate) fn lookup_run(
    root: &[u8],
    dev: &dyn BlockDevice,
    block_size: u32,
    logical_block: u64,
    ctx: Option<&ExtentVerifyCtx>,
) -> Result<(Option<Extent>, u64)> {
    let mut next = 1u64 << 32;
    // Parse root header from inode.block (the 60-byte i_block area).
    let mut header = ExtentHeader::parse(root)?;
    if block_size == 0 || header.depth > EXT4_EXT_MAX_DEPTH {
        return Err(Error::CorruptExtentTree(
            "extent tree depth exceeds spec maximum",
        ));
    }
    // Holds data for non-root nodes once we descend into internal indices.
    // `cursor` borrows from `root` initially, then from `node` after the first
    // descent — we keep `node` alive for the duration of the lookup.
    let mut node: Vec<u8>;
    let mut cursor: &[u8] = root;
    // Guard against malformed images where an internal node's child
    // references cycle back (self or each other). We never need to
    // recurse more than the root's claimed depth.
    let mut descents_remaining = header.depth as usize;

    loop {
        if header.is_leaf() {
            // Binary-search-ish linear walk (entries are sorted by logical_block).
            // ext4 extent counts per node are small (≤340 for 4 KiB blocks, and
            // ≤4 for the inline root) so linear scan is fine.
            let mut found: Option<Extent> = None;
            for i in 0..header.entries {
                let off = EXT4_EXT_NODE_SIZE * (1 + i as usize);
                if off + EXT4_EXT_NODE_SIZE > cursor.len() {
                    return Err(Error::CorruptExtentTree("leaf entry out of range"));
                }
                let ext = Extent::parse(&cursor[off..off + EXT4_EXT_NODE_SIZE])?;
                if ext.contains(logical_block) {
                    next = next.min(u64::from(ext.logical_block) + u64::from(ext.length));
                    found = Some(ext);
                    break;
                }
                // Past our target — no mapping (sparse hole).
                if (ext.logical_block as u64) > logical_block {
                    next = next.min(u64::from(ext.logical_block));
                    break;
                }
            }
            return Ok((found, next));
        }

        // Internal: find the largest index entry whose ei_block <= logical_block.
        //
        // OR THE FIRST ONE, when the block is below all of them. That is a
        // hole in front of the file's first data, and the leaf below the
        // first index says so by holding no extent that contains it. Refusing
        // here instead called a sound filesystem corrupt, and made every
        // sparse file whose data starts past block 0 unreadable at its
        // leading hole (#260). A block no extent covers is a hole, and
        // e2fsck accepts such a file (tests/leading_hole_deep_tree.rs), so a
        // lookup below every index key descends through the first entry and
        // finds no extent there.
        let mut chosen_idx: Option<ExtentIdx> = None;
        let mut first_idx: Option<ExtentIdx> = None;
        for i in 0..header.entries {
            let off = EXT4_EXT_NODE_SIZE * (1 + i as usize);
            if off + EXT4_EXT_NODE_SIZE > cursor.len() {
                return Err(Error::CorruptExtentTree("index entry out of range"));
            }
            let idx = ExtentIdx::parse(&cursor[off..off + EXT4_EXT_NODE_SIZE])?;
            if first_idx.is_none() {
                first_idx = Some(idx);
            }
            if (idx.logical_block as u64) <= logical_block {
                chosen_idx = Some(idx);
            } else {
                next = next.min(u64::from(idx.logical_block));
                break;
            }
        }
        // An index node with no entries at all is corrupt: there is nothing
        // below it to descend into.
        let idx = chosen_idx
            .or(first_idx)
            .ok_or(Error::CorruptExtentTree("index node holds no entries"))?;

        // Read the child block, parse its header, continue loop.
        if idx.leaf_block == 0 || idx.leaf_block >= dev.size_bytes() / u64::from(block_size) {
            return Err(Error::CorruptExtentTree("extent child outside device"));
        }
        let mut buf = vec![0u8; block_size as usize];
        let child_offset =
            idx.leaf_block
                .checked_mul(block_size as u64)
                .ok_or(Error::CorruptExtentTree(
                    "extent index: child block offset overflow",
                ))?;
        dev.read_at(child_offset, &mut buf)?;
        if let Some(c) = ctx {
            if c.active() && !c.csum.verify_extent_tail(c.ino, c.generation, &buf) {
                return Err(Error::BadChecksum {
                    what: "extent block",
                });
            }
        }
        node = buf;
        cursor = &node[..];
        header = ExtentHeader::parse(cursor)?;
        if descents_remaining == 0 || header.depth as usize + 1 != descents_remaining {
            return Err(Error::CorruptExtentTree(
                "inconsistent child extent depth",
            ));
        }
        descents_remaining -= 1;
    }
}

/// Walk the entire extent tree and collect every leaf extent. Useful for
/// building a file-block list or for testing.
pub fn collect_all(root: &[u8], dev: &dyn BlockDevice, block_size: u32) -> Result<Vec<Extent>> {
    collect_all_with_nodes(root, dev, block_size).map(|(extents, _)| extents)
}

/// Every leaf extent, and every block holding a node of the tree below the
/// inode's inline root: the index and leaf blocks a file owns besides its
/// data. Freeing a file has to free both.
pub fn collect_all_with_nodes(
    root: &[u8],
    dev: &dyn BlockDevice,
    block_size: u32,
) -> Result<(Vec<Extent>, Vec<u64>)> {
    if !matches!(block_size, 1024 | 2048 | 4096) {
        return Err(Error::Unsupported("extent block size"));
    }
    let header = ExtentHeader::parse(root)?;
    if header.depth > EXT4_EXT_MAX_DEPTH {
        return Err(Error::CorruptExtentTree(
            "extent tree depth exceeds spec maximum",
        ));
    }
    let mut out = Vec::new();
    let mut nodes = Vec::new();
    walk(
        root,
        &header,
        dev,
        block_size,
        &mut out,
        &mut nodes,
        header.depth,
    )?;
    Ok((out, nodes))
}

fn walk(
    node: &[u8],
    header: &ExtentHeader,
    dev: &dyn BlockDevice,
    block_size: u32,
    out: &mut Vec<Extent>,
    nodes: &mut Vec<u64>,
    descents_remaining: u16,
) -> Result<()> {
    if header.is_leaf() {
        for i in 0..header.entries {
            let off = EXT4_EXT_NODE_SIZE * (1 + i as usize);
            if off + EXT4_EXT_NODE_SIZE > node.len() {
                return Err(Error::CorruptExtentTree("leaf entry out of range"));
            }
            let extent = Extent::parse(&node[off..off + EXT4_EXT_NODE_SIZE])?;
            if extent.length == 0
                || out.len() >= (dev.size_bytes() / u64::from(block_size)).min(65536) as usize
                || out.last().is_some_and(|last| {
                    u64::from(last.logical_block) + u64::from(last.length)
                        > u64::from(extent.logical_block)
                })
            {
                return Err(Error::CorruptExtentTree(
                    "empty, overlapping or excessive extents",
                ));
            }
            out.push(extent);
        }
        return Ok(());
    }

    if descents_remaining == 0 {
        return Err(Error::CorruptExtentTree(
            "extent tree descended past claimed depth",
        ));
    }

    for i in 0..header.entries {
        let off = EXT4_EXT_NODE_SIZE * (1 + i as usize);
        if off + EXT4_EXT_NODE_SIZE > node.len() {
            return Err(Error::CorruptExtentTree("index entry out of range"));
        }
        let idx = ExtentIdx::parse(&node[off..off + EXT4_EXT_NODE_SIZE])?;
        if nodes.len() >= 4096 || nodes.contains(&idx.leaf_block) {
            return Err(Error::CorruptExtentTree(
                "repeated or excessive extent nodes",
            ));
        }
        let mut buf = vec![0u8; block_size as usize];
        let child_offset =
            idx.leaf_block
                .checked_mul(block_size as u64)
                .ok_or(Error::CorruptExtentTree(
                    "extent walk: child block offset overflow",
                ))?;
        dev.read_at(child_offset, &mut buf)?;
        nodes.push(idx.leaf_block);
        let child_header = ExtentHeader::parse(&buf)?;
        if child_header.depth != header.depth - 1 || child_header.entries == 0 {
            return Err(Error::CorruptExtentTree(
                "invalid extent child depth or count",
            ));
        }
        walk(
            &buf,
            &child_header,
            dev,
            block_size,
            out,
            nodes,
            descents_remaining - 1,
        )?;
    }
    Ok(())
}

/// Map a logical block to its physical block. Returns `None` for sparse holes
/// and for uninitialised extents (callers wanting to read zeros should handle
/// that case explicitly — see `map_for_read`).
pub fn map_logical(
    root: &[u8],
    dev: &dyn BlockDevice,
    block_size: u32,
    logical_block: u64,
) -> Result<Option<u64>> {
    map_logical_verified(root, dev, block_size, logical_block, None)
}

/// Same as `map_logical`, with optional extent-tail CRC verification on
/// every off-inode node read.
pub fn map_logical_verified(
    root: &[u8],
    dev: &dyn BlockDevice,
    block_size: u32,
    logical_block: u64,
    ctx: Option<&ExtentVerifyCtx>,
) -> Result<Option<u64>> {
    match lookup_verified(root, dev, block_size, logical_block, ctx)? {
        Some(ext) if !ext.uninitialized => Ok(Some(ext.map(logical_block))),
        Some(_) => Ok(None), // uninitialised → read as zeros
        None => Ok(None),    // sparse hole → read as zeros
    }
}
