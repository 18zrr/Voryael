// Adapted from rust-fs-ext4 caf015b339a697936289c0b35eff540ea0c76a9b (MIT, see LICENSES/ext4-core.txt).
//! Metadata checksum verification (RO_COMPAT_METADATA_CSUM).
//!
//! Spec: kernel.org/doc/html/latest/filesystems/ext4/checksums.html
//!
//! When `RO_COMPAT_METADATA_CSUM` is set, ext4 stores a CRC32C of every
//! metadata structure to detect on-disk corruption. The checksum is salted
//! by the **filesystem UUID** (or by `s_checksum_seed` when
//! `INCOMPAT_CSUM_SEED` is also set) so the same byte pattern in two
//! different filesystems hashes differently.
//!
//! The spec uses a chained CRC pattern:
//!
//! 1. Start with the seed (UUID or s_checksum_seed).
//! 2. For per-group/per-inode structures, fold in the group number / inode
//!    number / generation as a "context" prefix.
//! 3. Then CRC the actual structure with the checksum field zeroed.
//!
//! This module exposes two helpers:
//!   - [`Checksummer::seed`] — derived once at mount time
//!   - [`Checksummer::superblock`], [`Checksummer::inode`], etc.
//!
//! Verification is enforced, not informational. A superblock or group
//! descriptor whose checksum does not match aborts the mount with
//! `Error::BadChecksum`, as does an inode read through
//! `Filesystem::read_inode_verified`, and extent and directory blocks are
//! checked as they are read. Every write recomputes the checksums of what it
//! rewrites -- inodes in `finalize_inode_raw`, group descriptors and the
//! superblock in `buffer_patch_bgd_counters` / `buffer_patch_sb_counters`,
//! and the tails of directory and extent blocks -- so a new write path that
//! rewrites a metadata block must recompute its checksum too (#90).

use crate::features::{Incompat, RoCompat};
use crate::superblock::Superblock;

/// CRC32C as ext4 and JBD2 chain it: the seed goes in as the register
/// value and nothing is inverted at either end. The `crc32c` crate's
/// `crc32c_append(s, d)` is `~iterate(~s, d)`; the chaining form is
/// `iterate(c, d)`. Wrap to get that form out of the crate.
///
/// Public so write-path callers that rewrite a metadata block (dir, BGD, SB)
/// can recompute the tail checksum inline without rebuilding a `Checksummer`.
#[inline]
pub fn linux_crc32c(seed: u32, data: &[u8]) -> u32 {
    crate::crc32c(seed, data)
}

/// CRC-16 with polynomial 0x8005, reflected, no final XOR (the parameters
/// catalogued as CRC-16/ARC). Only `GDT_CSUM` group descriptors use it; the
/// format documentation's checksum table names it as their `crc16`.
pub fn crc16(mut crc: u16, data: &[u8]) -> u16 {
    for &b in data {
        crc ^= u16::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// The checksum group descriptor `group` must carry at 0x1E, or `None`
/// when the volume asks for none.
///
/// The ingredients are the "Group Descriptors" row of the checksum table
/// in the kernel.org ext4 format documentation. With `METADATA_CSUM` it is
/// the low 16 bits of `crc32c(seed, group_le32 || desc)`. Otherwise, with
/// `GDT_CSUM`, it is `crc16(~0, uuid || group_le32 || desc[..0x1E])`, plus
/// the bytes past the checksum field only when `INCOMPAT_64BIT` is set.
/// Either way the checksum field itself counts as zero. `desc` must hold
/// at least `sb.desc_size` bytes; `None` is also returned when it doesn't.
pub fn group_desc_csum(
    sb: &Superblock,
    csum: &Checksummer,
    group: u32,
    desc: &[u8],
) -> Option<u16> {
    let n = sb.desc_size as usize;
    if desc.len() < n || n < 0x20 {
        return None;
    }
    let le_group = group.to_le_bytes();
    if sb.feature_ro_compat & RoCompat::METADATA_CSUM.bits() != 0 {
        let mut c = linux_crc32c(csum.seed, &le_group);
        c = linux_crc32c(c, &desc[..0x1E]);
        c = linux_crc32c(c, &[0, 0]);
        c = linux_crc32c(c, &desc[0x20..n]);
        return Some(c as u16);
    }
    if sb.feature_ro_compat & RoCompat::GDT_CSUM.bits() == 0 {
        return None;
    }
    let mut c = crc16(!0, &sb.uuid);
    c = crc16(c, &le_group);
    c = crc16(c, &desc[..0x1E]);
    if sb.feature_incompat & Incompat::BIT64.bits() != 0 {
        c = crc16(c, &desc[0x20..n]);
    }
    Some(c)
}

/// Where an extent block's `ext4_extent_tail` is: after the header and the
/// `eh_max` entry slots. `None` when those and the sum do not fit the block.
fn extent_tail_offset(block: &[u8]) -> Option<usize> {
    const NODE: usize = crate::extent::EXT4_EXT_NODE_SIZE;
    let slots = usize::from(u16::from_le_bytes(block.get(4..6)?.try_into().ok()?));
    let tail = NODE + NODE * slots;
    (tail + 4 <= block.len()).then_some(tail)
}

/// Where an extent block's checksum was found.
///
/// The format puts it right after the block's last entry slot. That is the block's
/// last four bytes in 1, 4, 16 and 64 KiB blocks, so there is only one place there.
/// In 2, 8 and 32 KiB blocks it is four bytes earlier, and releases up to v0.8.0
/// wrote it at the block's end: Linux does not find it there and refuses the block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtentTailPlace {
    /// Where the format puts it (or checksums are off).
    Right,
    /// At the block's end in a 2, 8 or 32 KiB block, where this driver used to put it.
    /// Reading accepts it; Linux refuses it.
    OldPlace,
    /// Nowhere: the block does not match its checksum.
    Wrong,
}

/// Per-mount checksum context: the seed and "is it enabled" flag.
#[derive(Debug, Clone, Copy)]
pub struct Checksummer {
    pub seed: u32,
    pub enabled: bool,
}

/// `file_type` of the fake dirent that ends a checksummed directory
/// block: the `det_reserved_ft` value the format documentation gives for
/// `struct ext4_dir_entry_tail`.
///
/// Not a real file type: it is out of range for one, which is how a
/// reader tells the tail apart from an entry.
pub const DIR_ENTRY_TAIL_FILE_TYPE: u8 = 0xDE;

impl Checksummer {
    /// Derive the checksum context from a parsed superblock.
    ///
    /// Per spec: if `INCOMPAT_CSUM_SEED` is set, use the explicit
    /// `s_checksum_seed` field. Otherwise, the seed is crc32c(~0, UUID)
    /// (format documentation, `s_checksum_seed`) — i.e. our
    /// `linux_crc32c(!0, UUID)`.
    pub fn from_superblock(sb: &Superblock) -> Self {
        let enabled = (sb.feature_ro_compat & RoCompat::METADATA_CSUM.bits()) != 0;
        let seed = if (sb.feature_incompat & Incompat::CSUM_SEED.bits()) != 0 {
            sb.checksum_seed
        } else {
            linux_crc32c(!0, &sb.uuid)
        };
        Self { seed, enabled }
    }

    /// Linux-semantics CRC32C of a buffer using the mount-wide seed.
    pub fn crc(&self, data: &[u8]) -> u32 {
        linux_crc32c(self.seed, data)
    }

    /// Linux-semantics CRC32C with a 32-bit context prefix folded in first.
    pub fn crc_with_prefix(&self, prefix: u32, data: &[u8]) -> u32 {
        let mid = linux_crc32c(self.seed, &prefix.to_le_bytes());
        linux_crc32c(mid, data)
    }

    /// Verify the superblock checksum. Stored at byte offset 0x3FC; CRC
    /// covers the first 0x3FC bytes. Initial seed is `~0` (NOT the per-FS
    /// seed — superblock checksum is special since the seed lives inside it).
    pub fn verify_superblock(&self, sb_raw: &[u8]) -> bool {
        if !self.enabled {
            return true;
        }
        if sb_raw.len() < 1024 {
            return false;
        }
        let stored = u32::from_le_bytes(sb_raw[0x3FC..0x400].try_into().unwrap());
        let computed = linux_crc32c(!0, &sb_raw[..0x3FC]);
        stored == computed
    }

    /// Verify a block group descriptor's checksum.
    ///
    /// Per spec (`ext4/group_descr.html`), when `RO_COMPAT_METADATA_CSUM` is
    /// set the GDT checksum is computed as:
    ///
    /// ```text
    ///   crc32c(seed, group_no_le_u32 || bgd_with_csum_zeroed) & 0xFFFF
    /// ```
    ///
    /// `desc_size` is the on-disk descriptor size (32 or 64).
    /// `bgd_raw` must be at least `desc_size` bytes; the stored checksum at
    /// offset 0x1E is treated as zero for the computation.
    pub fn verify_bgd(&self, group_no: u32, bgd_raw: &[u8], desc_size: u16) -> bool {
        if !self.enabled {
            return true;
        }
        let n = desc_size as usize;
        if bgd_raw.len() < n || n < 0x20 {
            return false;
        }
        let stored = u16::from_le_bytes(bgd_raw[0x1E..0x20].try_into().unwrap());

        let mut tmp = bgd_raw[..n].to_vec();
        tmp[0x1E] = 0;
        tmp[0x1F] = 0;

        let computed16 = self.crc_with_prefix(group_no, &tmp) as u16;
        computed16 == stored
    }

    /// Verify a directory block's trailing `ext4_dir_entry_tail` checksum.
    ///
    /// Linear directory blocks with `metadata_csum` enabled end in a 12-byte
    /// `struct ext4_dir_entry_tail { u32 det_reserved_zero1; u16 det_rec_len;
    /// u8 det_reserved_zero2; u8 det_reserved_ft; u32 det_checksum; }`.
    ///
    /// The format documentation's checksum table ("Directory Entries"): the
    /// CRC covers **`block[0..block_size - 12]`** — i.e. everything BEFORE
    /// the fake entry that holds it.
    /// The tail's own bytes (including `det_checksum`) are excluded:
    ///
    /// ```text
    ///   crc32c(seed, ino_le) → crc32c(., gen_le) → crc32c(., block[..len-12])
    /// ```
    ///
    /// `block` is the whole directory block including the trailing tail.
    pub fn verify_dir_entry_tail(&self, ino: u32, generation: u32, block: &[u8]) -> bool {
        if !self.enabled {
            return true;
        }
        if block.len() < 12 {
            return false;
        }
        let end = block.len();
        let stored = u32::from_le_bytes(block[end - 4..end].try_into().unwrap());

        let mut c = linux_crc32c(self.seed, &ino.to_le_bytes());
        c = linux_crc32c(c, &generation.to_le_bytes());
        c = linux_crc32c(c, &block[..end - 12]);
        c == stored
    }

    /// Plant the `ext4_dir_entry_tail` and checksum a directory block.
    ///
    /// The mirror of [`Self::verify_dir_entry_tail`], and the sibling
    /// that was missing: `patch_extent_tail` and `patch_xattr_block`
    /// both existed, so the one recipe written most often was the one
    /// with no helper. It was hand-rolled at **sixteen** sites across
    /// `fs.rs`, `fsck.rs`, `mkfs.rs` and the tests, in two different
    /// addressing idioms (`bs - 12` with `+4/+6/+7`, and
    /// `block.len()` with `-8/-6/-5`) that a reader has to prove
    /// equivalent at each one.
    ///
    /// The tail is a **fake directory entry** occupying the last 12
    /// bytes: `inode = 0` so no scan mistakes it for a real one,
    /// `rec_len = 12` so a walk steps over it, `name_len = 0`, and
    /// `file_type = 0xDE` as the marker `has_csum_tail` looks for. The
    /// CRC then covers `block[..len - 12]` — the whole block *except*
    /// the tail entry, which is what separates this from
    /// [`Self::patch_extent_tail`], where only the trailing 4 bytes are
    /// excluded.
    ///
    /// Planting is idempotent: a block that already carries the tail
    /// gets the same twelve bytes back, so callers that only need the
    /// checksum recomputed can use this too rather than keeping a
    /// second recipe for that case.
    ///
    /// Every constant here has to agree with e2fsprogs, and a
    /// disagreement produces no error until the volume is mounted
    /// somewhere else — which is the argument for there being one copy
    /// of them.
    ///
    /// No-op when checksums are disabled or the block is under 12
    /// bytes; returns true when it patched.
    pub fn patch_dir_entry_tail(&self, ino: u32, generation: u32, block: &mut [u8]) -> bool {
        if !self.enabled || block.len() < 12 {
            return false;
        }
        let end = block.len();
        block[end - 12..end - 8].copy_from_slice(&0u32.to_le_bytes()); // inode = 0
        block[end - 8..end - 6].copy_from_slice(&12u16.to_le_bytes()); // rec_len
        block[end - 6] = 0; // name_len
        block[end - 5] = DIR_ENTRY_TAIL_FILE_TYPE;

        let mut c = linux_crc32c(self.seed, &ino.to_le_bytes());
        c = linux_crc32c(c, &generation.to_le_bytes());
        c = linux_crc32c(c, &block[..end - 12]);
        block[end - 4..end].copy_from_slice(&c.to_le_bytes());
        true
    }

    /// Whether an htree block's `dx_tail` checksum is the one its contents
    /// give: `Some(true)` or `Some(false)`, or `None` when checksums are off
    /// or the count/limit pair leaves no room for a tail to check.
    ///
    /// The same computation as [`Checksummer::patch_dx_tail`], compared
    /// rather than written.
    pub fn verify_dx_tail(
        &self,
        ino: u32,
        generation: u32,
        block: &[u8],
        count_offset: usize,
    ) -> Option<bool> {
        let mut copy = block.to_vec();
        if !self.patch_dx_tail(ino, generation, &mut copy, count_offset) {
            return None;
        }
        Some(copy == block)
    }

    /// Recompute the checksum in an htree block's `dx_tail`.
    ///
    /// The "HTREE Nodes" row of the format documentation's checksum table:
    /// crc32c over the inode number and
    /// generation, the block up to the last used `dx_entry`, and the tail's
    /// reserved word, with the checksum field itself counted as zero. The
    /// tail sits right after `limit` entries. `count_offset` is where the
    /// count/limit pair starts: 32 in a `dx_root`, 8 in an interior node.
    /// Returns `false` (and writes nothing) when checksums are off or the
    /// count/limit pair does not leave room for a tail in this block.
    pub fn patch_dx_tail(
        &self,
        ino: u32,
        generation: u32,
        block: &mut [u8],
        count_offset: usize,
    ) -> bool {
        if !self.enabled || block.len() < count_offset + 4 {
            return false;
        }
        let limit = u16::from_le_bytes([block[count_offset], block[count_offset + 1]]) as usize;
        let count = u16::from_le_bytes([block[count_offset + 2], block[count_offset + 3]]) as usize;
        let tail = count_offset + limit * 8;
        if count > limit || tail + 8 > block.len() {
            return false;
        }
        let mut c = linux_crc32c(self.seed, &ino.to_le_bytes());
        c = linux_crc32c(c, &generation.to_le_bytes());
        c = linux_crc32c(c, &block[..count_offset + count * 8]);
        c = linux_crc32c(c, &block[tail..tail + 4]);
        c = linux_crc32c(c, &[0; 4]);
        block[tail + 4..tail + 8].copy_from_slice(&c.to_le_bytes());
        true
    }

    /// Verify an extent-block tail checksum.
    ///
    /// Extent index/leaf blocks (those read off-inode when the tree has
    /// internal nodes) carry a 4-byte `struct ext4_extent_tail
    /// { u32 et_checksum; }` right after their last entry slot (`eh_max`),
    /// and the CRC covers every byte before it:
    ///
    /// ```text
    ///   crc32c(seed, ino_le) → crc32c(., gen_le) → crc32c(., block[..tail])
    /// ```
    ///
    /// That is the block's last four bytes only where a whole number of
    /// 12-byte entries fits (1, 4, 16 and 64 KiB blocks). In 2, 8 and 32 KiB
    /// blocks it is four bytes earlier, and releases to v0.8.0 wrote the sum at
    /// the block's end there, so a block of one of those three sizes whose sum
    /// matches at the end is accepted too: its file is not lost. A write puts
    /// right only the blocks it rewrites; `fsck.ext4 -y` puts right all of them
    /// ([`Self::extent_tail_place`] says which are not).
    ///
    /// Different from `verify_dir_entry_tail`, which excludes the full
    /// 12-byte tail entry.
    pub fn verify_extent_tail(&self, ino: u32, generation: u32, block: &[u8]) -> bool {
        self.extent_tail_place(ino, generation, block) != ExtentTailPlace::Wrong
    }

    /// [`Self::verify_extent_tail`], saying where the checksum was found: a block
    /// whose sum is at its end in a 2, 8 or 32 KiB block is [`ExtentTailPlace::OldPlace`],
    /// which is accepted on reading and is a fault to report, since Linux refuses it.
    pub fn extent_tail_place(&self, ino: u32, generation: u32, block: &[u8]) -> ExtentTailPlace {
        if !self.enabled {
            return ExtentTailPlace::Right;
        }
        let Some(tail) = extent_tail_offset(block) else {
            return ExtentTailPlace::Wrong;
        };
        let at = |at: usize| {
            let stored = u32::from_le_bytes(block[at..at + 4].try_into().unwrap());
            self.extent_block_sum(ino, generation, &block[..at]) == stored
        };
        if at(tail) {
            ExtentTailPlace::Right
        } else if tail != block.len() - 4 && at(block.len() - 4) {
            ExtentTailPlace::OldPlace
        } else {
            ExtentTailPlace::Wrong
        }
    }

    fn extent_block_sum(&self, ino: u32, generation: u32, covered: &[u8]) -> u32 {
        let c = linux_crc32c(self.seed, &ino.to_le_bytes());
        let c = linux_crc32c(c, &generation.to_le_bytes());
        linux_crc32c(c, covered)
    }

    /// Verify a parsed inode's checksum.
    /// Chained: seed → ino_le → gen_le → inode_bytes (with checksum slots zeroed).
    pub fn verify_inode(&self, ino: u32, generation: u32, inode_raw: &[u8]) -> bool {
        if !self.enabled {
            return true;
        }
        // A truncated read is a refusal, not a pass — the same answer
        // `verify_superblock`, `verify_dir_entry_tail` and
        // `verify_extent_tail` give, and for the same reason: the
        // caller got fewer bytes than it asked for, so a checksum
        // computed here would cover bytes that are not the ones on
        // disk. Reporting `true` says an inode verified when nothing
        // verified it.
        //
        // This used to read `if !self.enabled || inode_raw.len() < 128`,
        // one `||` instead of two `if`s — a difference invisible unless
        // you read all four verifiers together.
        if inode_raw.len() < crate::inode::GOOD_OLD_INODE_SIZE {
            return false;
        }
        let stored_lo = u16::from_le_bytes(inode_raw[0x7C..0x7E].try_into().unwrap()) as u32;
        // Only where `i_checksum_hi` exists. Below `i_extra_isize = 4` the
        // bytes at 0x82 are ordinary inode bytes the checksum covers, and
        // the kernel and libext2fs compare the low 16 bits alone (#380).
        let stored_hi = if checksum_hi_fits(inode_raw) {
            u16::from_le_bytes(inode_raw[0x82..0x84].try_into().unwrap()) as u32
        } else {
            0
        };
        let stored = (stored_hi << 16) | stored_lo;
        match self.compute_inode_checksum(ino, generation, inode_raw) {
            Some((lo, hi)) => ((hi as u32) << 16 | lo as u32) == stored,
            None => true, // disabled / too short — accept
        }
    }

    /// Write the `ext4_extent_tail.et_checksum` u32 after the last entry slot
    /// of a built extent index/leaf block, and zero what follows it. Mirrors
    /// `verify_extent_tail`. No-op when checksums are disabled or the block
    /// has no room for the slots it claims; returns true when it patched.
    pub fn patch_extent_tail(&self, ino: u32, generation: u32, block: &mut [u8]) -> bool {
        if !self.enabled {
            return false;
        }
        let Some(tail) = extent_tail_offset(block) else {
            return false;
        };
        let sum = self.extent_block_sum(ino, generation, &block[..tail]);
        block[tail..].fill(0);
        block[tail..tail + 4].copy_from_slice(&sum.to_le_bytes());
        true
    }

    /// Verify an external xattr block's checksum.
    ///
    /// The format documentation's checksum table gives the block with its
    /// checksum field zeroed; the block number goes in ahead of it as well,
    /// and blocks the kernel and e2fsprogs write verify this way. The
    /// recipe is:
    ///
    /// ```text
    ///   crc32c(seed, block_nr_le_u64)
    ///   → crc32c(., block[0x00..0x10])      // magic, refcount, blocks, hash
    ///   → crc32c(., [0u32])                  // h_checksum slot zeroed (4 bytes)
    ///   → crc32c(., block[0x14..end])        // rest of block
    /// ```
    ///
    /// The stored u32 lives at offset 0x10 of the block.
    pub fn verify_xattr_block(&self, block_nr: u64, block: &[u8]) -> bool {
        if !self.enabled {
            return true;
        }
        if block.len() < 0x20 {
            return false;
        }
        let stored = u32::from_le_bytes(block[0x10..0x14].try_into().unwrap());
        let computed = self.compute_xattr_block_csum(block_nr, block);
        stored == computed
    }

    /// Patch the `h_checksum` field of an external xattr block in place.
    /// Mirrors [`verify_xattr_block`]. No-op when checksums are disabled.
    /// Returns `true` when the block was patched.
    pub fn patch_xattr_block(&self, block_nr: u64, block: &mut [u8]) -> bool {
        if !self.enabled || block.len() < 0x20 {
            return false;
        }
        let csum = self.compute_xattr_block_csum(block_nr, block);
        block[0x10..0x14].copy_from_slice(&csum.to_le_bytes());
        true
    }

    fn compute_xattr_block_csum(&self, block_nr: u64, block: &[u8]) -> u32 {
        let mut c = linux_crc32c(self.seed, &block_nr.to_le_bytes());
        c = linux_crc32c(c, &block[0x00..0x10]);
        c = linux_crc32c(c, &0u32.to_le_bytes());
        c = linux_crc32c(c, &block[0x14..]);
        c
    }

    /// Compute the inode checksum as two u16 halves (lo=checksum_lo at 0x7C,
    /// hi=checksum_hi at 0x82). Returns `None` when checksums are disabled
    /// or the buffer is too short to patch. Callers use this after mutating
    /// an inode image to restore the checksum before writing back.
    pub fn compute_inode_checksum(
        &self,
        ino: u32,
        generation: u32,
        inode_raw: &[u8],
    ) -> Option<(u16, u16)> {
        if !self.enabled || inode_raw.len() < crate::inode::GOOD_OLD_INODE_SIZE {
            return None;
        }
        // i_checksum_hi (0x82) is part of the checksum only when i_extra_isize
        // (0x80) is large enough to cover it: a field past the 128-byte base
        // exists only if i_extra_isize reaches its end, which here means
        // i_extra_isize >= 4 (the format documentation's inode table puts
        // i_checksum_hi at 0x82). On a zeroed freed inode
        // (i_extra_isize = 0) the kernel uses ONLY the 16-bit lo checksum and
        // treats 0x82 as ordinary (zero) data; zeroing hi and storing a full
        // 32-bit value there mismatches ("checksum does not match inode").
        let fits_hi = checksum_hi_fits(inode_raw);
        let mut tmp = inode_raw.to_vec();
        tmp[0x7C] = 0;
        tmp[0x7D] = 0;
        if fits_hi {
            tmp[0x82] = 0;
            tmp[0x83] = 0;
        }
        let mut c = linux_crc32c(self.seed, &ino.to_le_bytes());
        c = linux_crc32c(c, &generation.to_le_bytes());
        c = linux_crc32c(c, &tmp);
        let lo = (c & 0xFFFF) as u16;
        let hi = if fits_hi {
            ((c >> 16) & 0xFFFF) as u16
        } else {
            0
        };
        Some((lo, hi))
    }

    /// Checksum `inode_raw` and store it: `i_checksum_lo` always, and
    /// `i_checksum_hi` only where the inode has one.
    ///
    /// EVERY WRITER USED TO STORE BOTH HALVES. With `i_extra_isize < 4`
    /// [`compute_inode_checksum`](Self::compute_inode_checksum) covers
    /// 0x82..0x84 as ordinary bytes and returns a `hi` of 0, and storing
    /// that 0 at 0x82 afterwards changed a byte the checksum had just
    /// covered -- and on an inode whose in-inode xattr area was placed at
    /// 0x80, erased the area's magic (#380). No-op when checksums are off.
    pub(crate) fn patch_inode_checksum(&self, ino: u32, generation: u32, inode_raw: &mut [u8]) {
        if let Some((lo, hi)) = self.compute_inode_checksum(ino, generation, inode_raw) {
            inode_raw[0x7C..0x7E].copy_from_slice(&lo.to_le_bytes());
            if checksum_hi_fits(inode_raw) {
                inode_raw[0x82..0x84].copy_from_slice(&hi.to_le_bytes());
            }
        }
    }
}

/// Whether the inode has an `i_checksum_hi`: `i_extra_isize` (0x80) covers
/// 0x82..0x84. A field in the extended part of the inode exists only when
/// `i_extra_isize` reaches its end (format documentation, "Inode Size").
fn checksum_hi_fits(inode_raw: &[u8]) -> bool {
    inode_raw.len() >= 0x84 && u16::from_le_bytes(inode_raw[0x80..0x82].try_into().unwrap()) >= 4
}
