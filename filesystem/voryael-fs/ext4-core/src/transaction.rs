// Adapted from rust-fs-ext4 caf015b339a697936289c0b35eff540ea0c76a9b (MIT, see LICENSES/ext4-core.txt).
//! JBD2 transaction writer (E11).
//!
//! Takes the plan-layer outputs from E5 (bitmap), E7 (extent), E8 (dir), E9
//! (htree), E10 (file) and serializes them into JBD2 journal blocks the
//! caller writes to the journal inode. Produces, in this order:
//!
//!   1. One or more **descriptor groups**, when there are writes: a
//!      descriptor block tagging as many dirty fs blocks as fit in it, then
//!      a **data block** for each of its tags with the new content. A write
//!      set larger than one descriptor holds spills into further groups, each
//!      ending in its own LAST tag.
//!   2. Zero or more **revoke blocks** for fs blocks whose earlier-journal
//!      contents must NOT be replayed (typically: freed leaf/index blocks so
//!      a crash during free doesn't restore stale pointers), as many as the
//!      records need.
//!   3. A **commit block** — the single marker that atomically makes the
//!      transaction visible to recovery.
//!
//! `the_serialised_shape_is_descriptor_groups_then_revokes_then_commit`
//! pins this shape.
//!
//! All JBD2 data is **big-endian** on disk (opposite of ext4 filesystem body).
//!
//! This module is the dual of [`crate::journal`] (the replay walker): given
//! the same tag+data layout, `journal::walk` should reproduce the mutations
//! this module serialised. The round-trip property is covered by tests.
//!
//! ### What we serialize vs. what we don't
//!
//! - **Serialize**: the journal blocks themselves (bytes you write to the
//!   journal inode's logical block range).
//! - **Do NOT serialize**: the actual final-location writes. The caller
//!   sequences: write journal blocks → fsync → write final locations →
//!   update `jsb.start` on next checkpoint. That write-ordering discipline
//!   lives in the future E12+/capi write path; this module only produces
//!   the journal-format bytes.
//!
//! ### Checksum scope
//!
//! A journal declaring CSUM_V2 or CSUM_V3 checksums three things, all seeded
//! from the crc32c of its UUID: every tag (the sequence and the data block
//! it names -- 32 bits in a v3 tag, the low 16 in a v2 one), the descriptor
//! and revoke blocks (a four-byte tail over the rest of the block), and the
//! commit block (`h_chksum[0]`). Linux's recovery takes a commit that fails
//! its checksum for the end of the log, so a transaction written with zeros
//! there is one only this crate would replay (#80).
//!
//! [`Transaction::commit_for`] lays the blocks out for a given journal and
//! fills every checksum it declares. [`Transaction::commit`] knows only the
//! flags the transaction was begun with and no seed: it lays out the same
//! blocks with the checksum fields zero, which is right only for a journal
//! without checksums.

use crate::error::{Error, Result};
use crate::jbd2::{
    self, JbdIncompat, JournalSuperblock, BLOCK_TAIL_BYTES, COMMIT_CHECKSUM_AT, JBD2_COMMIT_BLOCK,
    JBD2_DESCRIPTOR_BLOCK, JBD2_MAGIC_NUMBER, JBD2_REVOKE_BLOCK,
};
use crate::journal::{TAG_ESCAPED, TAG_LAST, TAG_SAME_UUID};
use crate::prelude::Vec;

/// One buffered write the transaction will journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournaledBlock {
    /// Target fs block (absolute — the same value that will end up in the
    /// descriptor tag's `t_blocknr`).
    pub fs_block: u64,
    /// Full block contents (must be exactly `block_size` bytes).
    pub bytes: Vec<u8>,
}

/// How a journal lays out and checksums its transaction blocks.
#[derive(Debug, Clone, Copy)]
struct Layout {
    tag_bytes: usize,
    uses_64bit: bool,
    /// The tail reserved at the end of descriptor and revoke blocks.
    tail_bytes: usize,
    /// `Some(seed)` when the checksum fields are to be filled.
    seed: Option<u32>,
    /// CSUM_V3 (32-bit tag checksum) rather than CSUM_V2 (16-bit).
    csum_v3: bool,
}

impl Layout {
    fn for_journal(jsb: &JournalSuperblock) -> Self {
        let checksummed = jsb.uses_csum_v2_or_v3();
        Self {
            tag_bytes: jsb.tag_bytes(),
            uses_64bit: jsb.uses_64bit(),
            tail_bytes: if checksummed { BLOCK_TAIL_BYTES } else { 0 },
            seed: checksummed.then(|| jsb.csum_seed()),
            csum_v3: jsb.feature_incompat & JbdIncompat::CSUM_V3.bits() != 0,
        }
    }

    /// The tags after the descriptor header and before its checksum tail.
    fn tags_per_descriptor(self, block_size: u32) -> usize {
        let usable = block_size as usize - 12 - self.tail_bytes;
        (usable / self.tag_bytes).max(1)
    }
}

/// Transaction builder. Call [`Transaction::add_write`] to buffer a mutated
/// fs block; call [`Transaction::add_revoke`] to mark an older block's
/// contents as unreachable; call [`Transaction::commit`] to serialise.
#[derive(Debug, Clone)]
pub struct Transaction {
    pub sequence: u32,
    pub block_size: u32,
    pub uses_64bit: bool,
    pub uses_csum_v3: bool,
    pub writes: Vec<JournaledBlock>,
    pub revokes: Vec<u64>,
}

impl Transaction {
    /// Begin a new transaction with the given sequence number (next value from
    /// the JBD2 superblock).
    pub fn begin(sequence: u32, block_size: u32, uses_64bit: bool, uses_csum_v3: bool) -> Self {
        Self {
            sequence,
            block_size,
            uses_64bit,
            uses_csum_v3,
            writes: Vec::new(),
            revokes: Vec::new(),
        }
    }

    /// Buffer a dirty fs block. Panics in debug if `bytes.len() != block_size`.
    pub fn add_write(&mut self, fs_block: u64, bytes: Vec<u8>) -> Result<()> {
        if bytes.len() != self.block_size as usize {
            return Err(Error::Corrupt("add_write: bytes size != block_size"));
        }
        self.writes.push(JournaledBlock { fs_block, bytes });
        Ok(())
    }

    /// Record a revoke — tell replay to ignore earlier writes to this fs block.
    pub fn add_revoke(&mut self, fs_block: u64) {
        self.revokes.push(fs_block);
    }

    /// Serialize the transaction into journal blocks. Returns a single flat
    /// `Vec<Vec<u8>>` where each inner Vec is one `block_size` byte journal
    /// block, in the order they should be written to the journal log:
    ///
    ///   [descriptor, data..., descriptor, data..., revoke..., commit]
    ///
    /// A descriptor block tags at most `tags_per_descriptor()` data blocks, so
    /// a write set larger than that is split across several descriptor blocks,
    /// each immediately followed by the data blocks it tags and each ending in
    /// a tag with `TAG_LAST` set. Revoke records are chunked the same way, at
    /// `revokes_per_block()` per block. A small transaction therefore still
    /// produces the familiar `[descriptor, data_0 ..= data_N, revoke, commit]`.
    ///
    /// Empty transactions (no writes, no revokes) return a single commit
    /// block — matches kernel's "empty transaction" handling.
    ///
    /// The checksum fields are left zero; a journal that declares checksums
    /// needs [`Self::commit_for`].
    pub fn commit(&self) -> Result<Vec<Vec<u8>>> {
        let layout = if self.uses_csum_v3 {
            Layout {
                tag_bytes: 16,
                uses_64bit: self.uses_64bit,
                tail_bytes: BLOCK_TAIL_BYTES,
                seed: None,
                csum_v3: true,
            }
        } else {
            Layout {
                tag_bytes: if self.uses_64bit { 12 } else { 8 },
                uses_64bit: self.uses_64bit,
                tail_bytes: 0,
                seed: None,
                csum_v3: false,
            }
        };
        self.serialize(layout)
    }

    /// Serialize for `jsb`'s journal, with every checksum it declares
    /// filled in (#80). Refuses a journal whose incompat bits this driver
    /// does not handle, and a transaction begun for a different block size
    /// or tag width than `jsb` declares.
    pub fn commit_for(&self, jsb: &JournalSuperblock) -> Result<Vec<Vec<u8>>> {
        if jsb.unsupported_incompat() != 0 {
            return Err(Error::Unsupported(
                "journal declares an incompat feature this driver does not write",
            ));
        }
        if let Some(why) = jsb.checksum_declaration_error() {
            return Err(Error::Corrupt(why));
        }
        if self.block_size != jsb.block_size
            || self.uses_64bit != jsb.uses_64bit()
            || self.uses_csum_v3 != jsb.uses_csum_v3()
        {
            return Err(Error::InvalidArgument(
                "transaction was begun for a different journal layout",
            ));
        }
        self.serialize(Layout::for_journal(jsb))
    }

    fn serialize(&self, layout: Layout) -> Result<Vec<Vec<u8>>> {
        let mut out = Vec::new();

        // A transaction may touch more blocks than a single descriptor can tag.
        // JBD2 permits several descriptor blocks per transaction, each followed
        // by its own data blocks and each ending in a LAST_TAG. Emit as many as
        // the write set needs instead of failing the whole write.
        if !self.writes.is_empty() {
            for chunk in self
                .writes
                .chunks(layout.tags_per_descriptor(self.block_size))
            {
                out.push(self.build_descriptor_block(chunk, layout)?);
                for w in chunk {
                    out.push(logged_copy(&w.bytes));
                }
            }
        }
        if !self.revokes.is_empty() {
            for chunk in self.revokes.chunks(self.revokes_per_block(layout)) {
                out.push(self.build_revoke_block(chunk, layout)?);
            }
        }
        out.push(self.build_commit_block(layout)?);
        Ok(out)
    }

    /// How many revoke records fit in one revoke block: after its header and
    /// byte count, and before the checksum tail.
    fn revokes_per_block(&self, layout: Layout) -> usize {
        let record_size = if layout.uses_64bit { 8 } else { 4 };
        let usable = self.block_size as usize - 16 - layout.tail_bytes;
        (usable / record_size).max(1)
    }

    fn build_descriptor_block(&self, writes: &[JournaledBlock], layout: Layout) -> Result<Vec<u8>> {
        let mut blk = vec![0u8; self.block_size as usize];
        self.write_header(&mut blk, JBD2_DESCRIPTOR_BLOCK);

        let tag_size = layout.tag_bytes;
        let usable = blk.len() - layout.tail_bytes;
        let mut pos = 12usize;
        let last_idx = writes.len().saturating_sub(1);
        for (i, w) in writes.iter().enumerate() {
            let mut flags: u32 = if i == last_idx { TAG_LAST } else { 0 };
            // Always set SAME_UUID so we don't have to carry a per-tag UUID
            // (journal's own s_uuid is used implicitly).
            flags |= TAG_SAME_UUID;
            if needs_escape(&w.bytes) {
                flags |= TAG_ESCAPED;
            }

            if pos + tag_size > usable {
                return Err(Error::Corrupt("descriptor block overflow (too many tags)"));
            }

            let blocknr_lo = (w.fs_block & 0xFFFF_FFFF) as u32;
            blk[pos..pos + 4].copy_from_slice(&blocknr_lo.to_be_bytes());
            let checksum = layout
                .seed
                // Over the block as logged -- escaped -- since that is what
                // recovery reads and verifies before it restores the magic.
                .map(|seed| jbd2::tag_checksum(seed, self.sequence, &logged_copy(&w.bytes)));

            if layout.csum_v3 {
                // journal_block_tag3_t: t_blocknr, t_flags, t_blocknr_high,
                // t_checksum -- 16 bytes whether or not the high half is used.
                blk[pos + 4..pos + 8].copy_from_slice(&flags.to_be_bytes());
                if layout.uses_64bit {
                    let hi = (w.fs_block >> 32) as u32;
                    blk[pos + 8..pos + 12].copy_from_slice(&hi.to_be_bytes());
                }
                if let Some(c) = checksum {
                    blk[pos + 12..pos + 16].copy_from_slice(&c.to_be_bytes());
                }
            } else {
                // Classical: __be16 t_checksum + __be16 t_flags
                let c16 = checksum.map_or(0, |c| c as u16);
                blk[pos + 4..pos + 6].copy_from_slice(&c16.to_be_bytes());
                blk[pos + 6..pos + 8].copy_from_slice(&(flags as u16).to_be_bytes());
                if layout.uses_64bit {
                    let hi = (w.fs_block >> 32) as u32;
                    blk[pos + 8..pos + 12].copy_from_slice(&hi.to_be_bytes());
                }
            }
            pos += tag_size;
        }
        Self::seal_tail(&mut blk, layout);
        Ok(blk)
    }

    /// Fill a descriptor or revoke block's checksum tail.
    fn seal_tail(blk: &mut [u8], layout: Layout) {
        if let Some(seed) = layout.seed {
            let c = jbd2::block_tail_checksum(seed, blk);
            let at = blk.len() - BLOCK_TAIL_BYTES;
            blk[at..].copy_from_slice(&c.to_be_bytes());
        }
    }

    fn build_revoke_block(&self, revokes: &[u64], layout: Layout) -> Result<Vec<u8>> {
        let mut blk = vec![0u8; self.block_size as usize];
        self.write_header(&mut blk, JBD2_REVOKE_BLOCK);

        let record_size = if layout.uses_64bit { 8 } else { 4 };
        let records_bytes = revokes.len() * record_size;
        let total_bytes = 16 + records_bytes; // header(12) + count(4) + records
        if total_bytes > blk.len() - layout.tail_bytes {
            return Err(Error::Corrupt("revoke block overflow"));
        }
        blk[12..16].copy_from_slice(&(total_bytes as u32).to_be_bytes());
        let mut pos = 16usize;
        for &b in revokes {
            if layout.uses_64bit {
                blk[pos..pos + 8].copy_from_slice(&b.to_be_bytes());
            } else {
                blk[pos..pos + 4].copy_from_slice(&(b as u32).to_be_bytes());
            }
            pos += record_size;
        }
        Self::seal_tail(&mut blk, layout);
        Ok(blk)
    }

    fn build_commit_block(&self, layout: Layout) -> Result<Vec<u8>> {
        let mut blk = vec![0u8; self.block_size as usize];
        self.write_header(&mut blk, JBD2_COMMIT_BLOCK);
        if let Some(seed) = layout.seed {
            let c = jbd2::commit_block_checksum(seed, &blk);
            blk[COMMIT_CHECKSUM_AT..COMMIT_CHECKSUM_AT + 4].copy_from_slice(&c.to_be_bytes());
        }
        Ok(blk)
    }

    fn write_header(&self, blk: &mut [u8], block_type: u32) {
        blk[0..4].copy_from_slice(&JBD2_MAGIC_NUMBER.to_be_bytes());
        blk[4..8].copy_from_slice(&block_type.to_be_bytes());
        blk[8..12].copy_from_slice(&self.sequence.to_be_bytes());
    }
}

/// Whether a data block begins with the journal magic and so must be
/// escaped in the log.
///
/// Recovery tells journal blocks from data by their first four bytes. A data
/// block that begins with the magic, logged as it is, is one a recovery scan
/// that reaches it -- the stale tail of an earlier, longer transaction, just
/// past the last commit -- takes for a descriptor or commit block: a file's
/// contents could then be replayed as a transaction of its own. JBD2 has the
/// writer zero those four bytes in the logged copy and set `TAG_ESCAPED` on
/// its tag; replay puts the magic back (format documentation, "Journal
/// (jbd2)": the block tag's "escaped" flag).
fn needs_escape(bytes: &[u8]) -> bool {
    bytes.get(0..4) == Some(&JBD2_MAGIC_NUMBER.to_be_bytes()[..])
}

/// The copy of a data block that goes into the log: the block itself, with
/// the magic zeroed when [`needs_escape`] says so. The final-location write
/// keeps the original bytes.
fn logged_copy(bytes: &[u8]) -> Vec<u8> {
    let mut logged = bytes.to_vec();
    if needs_escape(bytes) {
        logged[0..4].fill(0);
    }
    logged
}
