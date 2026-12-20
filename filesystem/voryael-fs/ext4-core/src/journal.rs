// Adapted from rust-fs-ext4 caf015b339a697936289c0b35eff540ea0c76a9b (MIT, see LICENSES/ext4-core.txt).
//! JBD2 transaction walker — read-only replay-plan producer.
//!
//! Walks the on-disk journal starting at `jsb.start`, decodes descriptor /
//! commit / revoke blocks, and yields a `ReplayPlan` describing what WOULD
//! be written during replay. This module only reads; the plan goes to
//! [`crate::journal_apply::apply`], which writes each block to its final
//! location when a writable mount replays a dirty journal.
//!
//! All JBD2 on-disk data is **big-endian**. Journal block numbers are
//! relative to the journal file (logical block 0 = superblock); the caller
//! resolves them to physical fs blocks via [`jbd2::journal_block_to_physical`].
//!
//! Tag layout per the "Descriptor Block" section of the kernel.org journal
//! format documentation, confirmed against journals the kernel and
//! e2fsprogs write:
//!
//! - **Classical tag** (JBD1 / no CSUM_V3): at least 8 bytes
//!   - `__be32 t_blocknr`         (low 32 bits of fs block)
//!   - `__be16 t_checksum`        (per-block crc, valid with CSUM_V2 only)
//!   - `__be16 t_flags`
//!   - `__be32 t_blocknr_high`    (iff INCOMPAT_BIT64)
//!   - If `SAME_UUID` flag is not set, a 16-byte UUID follows inline.
//!
//!   - The tag is 12 bytes with BIT64 and 8 without, plus 2 with CSUM_V2.
//!
//! - **CSUM_V3 tag** (JBD2_FEATURE_INCOMPAT_CSUM_V3): 16 bytes
//!   - `__be32 t_blocknr`
//!   - `__be32 t_flags`
//!   - `__be32 t_blocknr_high`    (iff INCOMPAT_BIT64; zero and still present otherwise)
//!   - `__be32 t_checksum`        (crc32c of sequence+block)
//!   - If `SAME_UUID` is not set, a 16-byte UUID follows, as in the classical layout.
//!
//! Tag flags:
//!   - `0x1` ESCAPED   — block begins with JBD magic; first 4 bytes were zeroed during write
//!   - `0x2` SAME_UUID — skip the inline UUID (same as previous tag's)
//!   - `0x4` DELETED   — historical; not used in modern JBD2
//!   - `0x8` LAST_TAG  — final tag in this descriptor block
//!
//! Commit block: a `journal_header_t`, with `h_chksum[0]` at offset 16 on a
//! checksummed journal.
//! Revoke block: `journal_header_t` + `__be32 r_count` + array of `__be32`/`__be64`
//! fs block numbers (depending on INCOMPAT_BIT64); records blocks whose
//! contents in earlier transactions should NOT be replayed.
//!
//! ### What is believed (#81)
//!
//! A transaction's writes and revokes join the plan only once its commit
//! block has been read and, on a CSUM_V2/V3 journal, has passed its
//! checksum. A commit block failing its checksum ends the log there: the
//! format documentation says a transaction with no commit record, or one
//! whose checksums do not match, is discarded during replay, and that is
//! what a crash mid-commit leaves. A
//! committed transaction -- one whose commit checks out -- with a
//! descriptor, data or revoke block failing its checksum is corruption
//! rather than a crash, and the walk refuses with [`Error::BadChecksum`]
//! before anything is replayed. A journal declaring
//! an incompat feature outside [`jbd2::SUPPORTED_JBD_INCOMPAT`], a checksum
//! declaration JBD2 refuses, or a block size other than the filesystem's, is
//! refused outright.

use crate::error::{Error, Result};
use crate::fs::Filesystem;
use crate::inode::Inode;
use crate::jbd2::{
    self, JournalSuperblock, JBD2_COMMIT_BLOCK, JBD2_DESCRIPTOR_BLOCK, JBD2_MAGIC_NUMBER,
    JBD2_REVOKE_BLOCK,
};
use crate::prelude::Vec;

/// Tag flag bits.
pub const TAG_ESCAPED: u32 = 0x1;
pub const TAG_SAME_UUID: u32 = 0x2;
pub const TAG_DELETED: u32 = 0x4;
pub const TAG_LAST: u32 = 0x8;

/// One entry in the replay plan: "during replay, fs_block should receive the
/// contents of journal_block". Callers wanting the actual bytes still need to
/// read them from the journal — we only produce the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayEntry {
    /// Sequence number of the containing transaction.
    pub transaction: u32,
    /// Target fs block to overwrite.
    pub fs_block: u64,
    /// Source journal block holding the new contents.
    pub journal_block: u64,
    /// Tag flags (ESCAPED/SAME_UUID/etc). ESCAPED means the reader must
    /// restore the first 4 bytes to the JBD2 magic before writing.
    pub flags: u32,
    /// Recheck the payload when loading it for checkpoint, after the walk.
    pub(crate) checksum: u32,
}

/// A revoke record: transaction N tells replay "do NOT overwrite this fs block
/// from any transaction with sequence <= N".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokeEntry {
    pub transaction: u32,
    pub fs_block: u64,
}

/// Ordered list of writes + revocations produced by walking the log.
#[derive(Debug, Default, Clone)]
pub struct ReplayPlan {
    pub writes: Vec<ReplayEntry>,
    pub revokes: Vec<RevokeEntry>,
    /// Last committed transaction sequence seen.
    pub last_commit: u32,
    /// Sequence to allocate after the last complete transaction (None if none).
    pub next_sequence: Option<u32>,
    /// Number of journal blocks walked (for sanity / tests).
    pub blocks_walked: u64,
}

impl ReplayPlan {
    /// Apply revoke records to the write list: drop any write whose fs_block
    /// was revoked by a later-or-equal transaction: the rule the format
    /// documentation gives for revoke blocks ("Revocation Block").
    pub fn filter_revoked(&mut self) {
        if self.revokes.is_empty() {
            return;
        }
        // For each fs_block, track the highest transaction seen in a revoke.
        let mut highest: heap::collections::BTreeMap<u64, u32> = heap::collections::BTreeMap::new();
        for r in &self.revokes {
            let e = highest.entry(r.fs_block).or_insert(r.transaction);
            if sequence_after(r.transaction, *e) {
                *e = r.transaction;
            }
        }
        self.writes.retain(|w| match highest.get(&w.fs_block) {
            Some(&t) => sequence_after(w.transaction, t),
            None => true,
        });
    }
}

/// JBD2 transaction IDs wrap at u32, so they are compared in wrapping
/// serial-number order (RFC 1982): by the sign of their wrapping difference.
fn sequence_after(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) > 0
}

/// Walk the journal from `jsb.start` and build a [`ReplayPlan`].
///
/// Returns `Ok(ReplayPlan::default())` when the journal is clean (no writes,
/// no revokes). Stops at the first block whose header is not a valid
/// JBD2 block, or once a transaction's commit block has been processed and
/// the sequence number rolls past what we expected.
pub fn walk(fs: &Filesystem, jsb: &JournalSuperblock) -> Result<ReplayPlan> {
    let mut plan = ReplayPlan::default();
    if jsb.is_clean() {
        return Ok(plan);
    }

    if jsb.unsupported_incompat() != 0 {
        return Err(Error::Unsupported(
            "journal declares an incompat feature this driver cannot replay",
        ));
    }
    if let Some(why) = jsb.checksum_declaration_error() {
        return Err(Error::Corrupt(why));
    }
    if jsb.block_size != fs.sb.block_size() {
        return Err(Error::Corrupt(
            "journal block size differs from the filesystem's",
        ));
    }
    if jsb.first == 0
        || jsb.first >= jsb.max_len
        || jsb.start < jsb.first
        || jsb.start >= jsb.max_len
    {
        return Err(Error::Corrupt("invalid journal geometry"));
    }

    let raw = fs.read_inode_raw(fs.sb.journal_inode)?;
    let jinode = Inode::parse(&raw)?;
    let block_size = jsb.block_size as u64;
    let mut cur = jsb.start as u64;
    let mut expect_seq = jsb.sequence;
    let seed = jsb.uses_csum_v2_or_v3().then(|| jsb.csum_seed());
    // The open transaction's writes and revokes, moved into the plan only
    // when its commit block checks out. A data or revoke block failing its
    // checksum is judged at the commit: in a transaction the crash tore it
    // is only the end of the log; in a committed one it is corruption.
    let mut pending = ReplayPlan::default();
    let mut pending_corrupt: Option<&'static str> = None;

    // Upper bound: never scan more than the whole ring once, counting the
    // descriptor payload blocks as well as the metadata blocks. A real
    // replay follows a circular log; here we stop when a block header does
    // not match the expected pattern or when we hit the sb block (0).
    let limit = u64::from(jsb.max_len - jsb.first);

    while plan.blocks_walked < limit {
        let block_buf = read_journal_block(fs, &jinode, cur, block_size)?;
        plan.blocks_walked += 1;

        // Every JBD2 metadata block begins with a 12-byte header whose magic
        // MUST be JBD2_MAGIC_NUMBER. A block without the magic is a data
        // block (referenced by a preceding descriptor tag) — we stop here.
        let Some(hdr) = try_parse_header(&block_buf) else {
            break;
        };

        // If the header's sequence is not what we expected, we've walked off
        // the end of valid transactions.
        if hdr.sequence != expect_seq {
            break;
        }

        match hdr.block_type {
            JBD2_DESCRIPTOR_BLOCK => {
                // A descriptor failing its checksum is judged at the commit,
                // as the kernel's journal recovery judges it: with no
                // valid commit after it, a crash tore the transaction and the
                // log ends; with one, the log is corrupt. Its tags still say
                // how many data blocks to step over, if they parse at all.
                let torn = seed.is_some_and(|seed| !tail_checksum_matches(seed, &block_buf));
                let tags = match parse_descriptor_tags(&block_buf, &mut cur, jsb, expect_seq) {
                    Ok(tags) => tags,
                    Err(_) if torn => break,
                    Err(e) => return Err(e),
                };
                if torn {
                    pending_corrupt = Some("journal descriptor block of a committed transaction");
                }
                plan.blocks_walked += tags.len() as u64;
                if plan.blocks_walked > limit {
                    return Err(Error::Corrupt("journal transaction exceeds ring"));
                }
                for (entry, stored) in tags {
                    if let Some(seed) = seed {
                        let data =
                            read_journal_block(fs, &jinode, entry.journal_block, block_size)?;
                        let computed = jbd2::tag_checksum(seed, expect_seq, &data);
                        let computed = if jsb.uses_csum_v3() {
                            computed
                        } else {
                            computed & 0xFFFF
                        };
                        if computed != stored {
                            pending_corrupt = Some("journal data block of a committed transaction");
                        }
                    }
                    pending.writes.push(entry);
                }
            }
            JBD2_COMMIT_BLOCK => {
                if let Some(seed) = seed {
                    let stored = u32::from_be_bytes(
                        block_buf[jbd2::COMMIT_CHECKSUM_AT..jbd2::COMMIT_CHECKSUM_AT + 4]
                            .try_into()
                            .unwrap(),
                    );
                    if jbd2::commit_block_checksum(seed, &block_buf) != stored {
                        break;
                    }
                }
                if let Some(what) = pending_corrupt {
                    return Err(Error::BadChecksum { what });
                }
                plan.writes.append(&mut pending.writes);
                plan.revokes.append(&mut pending.revokes);
                plan.last_commit = expect_seq;
                expect_seq = expect_seq.wrapping_add(1);
                plan.next_sequence = Some(expect_seq);
            }
            JBD2_REVOKE_BLOCK => {
                if seed.is_some_and(|seed| !tail_checksum_matches(seed, &block_buf)) {
                    pending_corrupt = Some("journal revoke block of a committed transaction");
                }
                let revokes = parse_revoke_block(&block_buf, jsb, expect_seq)?;
                pending.revokes.extend(revokes);
            }
            _ => break,
        }

        cur = advance(cur, 1, jsb);
    }

    plan.filter_revoked();
    Ok(plan)
}

/// Advance a journal cursor by `n` blocks, wrapping around the circular log.
///
/// The log lives in `[jsb.first .. jsb.first + jsb.max_len - 1]` (block 0 is
/// the superblock, so `first` is typically 1). When the cursor reaches the
/// end it wraps back to `first`.
fn advance(cur: u64, n: u64, jsb: &JournalSuperblock) -> u64 {
    let first = jsb.first as u64;
    let capacity = (jsb.max_len as u64).saturating_sub(first);
    if capacity == 0 {
        return cur; // degenerate journal
    }
    let offset = cur - first;
    let new_off = (offset + n) % capacity;
    first + new_off
}

struct JournalHeader {
    block_type: u32,
    sequence: u32,
}

/// Whether a descriptor or revoke block's four-byte tail holds its checksum.
fn tail_checksum_matches(seed: u32, block: &[u8]) -> bool {
    let at = block.len() - jbd2::BLOCK_TAIL_BYTES;
    let stored = u32::from_be_bytes(block[at..].try_into().unwrap());
    jbd2::block_tail_checksum(seed, block) == stored
}

fn try_parse_header(block: &[u8]) -> Option<JournalHeader> {
    if block.len() < 12 {
        return None;
    }
    let magic = u32::from_be_bytes(block[0..4].try_into().ok()?);
    if magic != JBD2_MAGIC_NUMBER {
        return None;
    }
    Some(JournalHeader {
        block_type: u32::from_be_bytes(block[4..8].try_into().ok()?),
        sequence: u32::from_be_bytes(block[8..12].try_into().ok()?),
    })
}

/// Read one journal block (journal-relative block number) by resolving it
/// through the journal inode's extent tree.
fn read_journal_block(
    fs: &Filesystem,
    jinode: &Inode,
    journal_block: u64,
    block_size: u64,
) -> Result<Vec<u8>> {
    let phys = jbd2::journal_block_to_physical(fs, jinode, journal_block)?
        .ok_or(Error::Corrupt("journal block unmapped"))?;
    let mut buf = vec![0u8; block_size as usize];
    fs.dev.read_at(phys * block_size, &mut buf)?;
    Ok(buf)
}

/// Parse the tag array that follows a descriptor header. Each tag names one
/// data block that will appear next in the journal. Advances `cur` past those
/// data blocks (they are consumed, not walked for JBD2 headers). Each entry
/// comes with the tag's stored checksum: all 32 bits of a CSUM_V3 tag, the
/// 16 of a classical one.
fn parse_descriptor_tags(
    block: &[u8],
    cur: &mut u64,
    jsb: &JournalSuperblock,
    transaction: u32,
) -> Result<Vec<(ReplayEntry, u32)>> {
    let mut out = Vec::new();
    let uses_64bit = jsb.uses_64bit();
    let uses_v3 = jsb.uses_csum_v3();
    let tag_size = jsb.tag_bytes();
    // A checksummed journal keeps the last four bytes for the block's tail.
    let usable = if jsb.uses_csum_v2_or_v3() {
        block.len() - jbd2::BLOCK_TAIL_BYTES
    } else {
        block.len()
    };

    let mut pos = 12usize; // skip header
    loop {
        if pos + tag_size > usable {
            return Err(Error::Corrupt("descriptor tag overruns block"));
        }

        let blocknr_lo = u32::from_be_bytes(block[pos..pos + 4].try_into().unwrap());

        let (flags, checksum) = if uses_v3 {
            (
                u32::from_be_bytes(block[pos + 4..pos + 8].try_into().unwrap()),
                u32::from_be_bytes(block[pos + 12..pos + 16].try_into().unwrap()),
            )
        } else {
            // Classic: __be16 t_checksum + __be16 t_flags at offset 4
            (
                u16::from_be_bytes(block[pos + 6..pos + 8].try_into().unwrap()) as u32,
                u16::from_be_bytes(block[pos + 4..pos + 6].try_into().unwrap()) as u32,
            )
        };
        if flags & !(TAG_SAME_UUID | TAG_ESCAPED | TAG_LAST) != 0 {
            return Err(Error::Unsupported("unexpected JBD2 tag flags"));
        }
        let uuid_follows_size = if flags & TAG_SAME_UUID != 0 { 0 } else { 16 };
        if uuid_follows_size != 0 {
            let start = pos + tag_size;
            if start + 16 > usable || block[start..start + 16] != jsb.uuid {
                return Err(Error::Corrupt("foreign or truncated journal tag UUID"));
            }
        }

        let blocknr = if uses_64bit {
            let hi = u32::from_be_bytes(block[pos + 8..pos + 12].try_into().unwrap());
            ((hi as u64) << 32) | (blocknr_lo as u64)
        } else {
            blocknr_lo as u64
        };

        // Advance the journal cursor for the data block that accompanies this tag.
        *cur = advance(*cur, 1, jsb);
        let data_journal_block = *cur;

        out.push((
            ReplayEntry {
                transaction,
                fs_block: blocknr,
                journal_block: data_journal_block,
                flags,
                checksum,
            },
            checksum,
        ));

        pos += tag_size + uuid_follows_size;

        if flags & TAG_LAST != 0 {
            break;
        }
        if pos + tag_size > usable {
            return Err(Error::Corrupt("journal descriptor missing LAST_TAG"));
        }
    }
    Ok(out)
}

fn parse_revoke_block(
    block: &[u8],
    jsb: &JournalSuperblock,
    transaction: u32,
) -> Result<Vec<RevokeEntry>> {
    // Layout: header (12) + __be32 r_count (total bytes incl. header) + records.
    if block.len() < 16 {
        return Err(Error::Corrupt("revoke block too small"));
    }
    let r_count = u32::from_be_bytes(block[12..16].try_into().unwrap()) as usize;
    let record_size = if jsb.uses_64bit() { 8 } else { 4 };
    // `r_count` is bounded by the block less its `r_checksum` tail, never
    // clamped to it: a larger count is corrupt (e2fsck refuses it too), and
    // reading on would take the checksum for a record (#301).
    let usable = if jsb.uses_csum_v2_or_v3() {
        block.len() - jbd2::BLOCK_TAIL_BYTES
    } else {
        block.len()
    };
    if r_count < 16 || r_count > usable || (r_count - 16) % record_size != 0 {
        return Err(Error::Corrupt("invalid journal revoke block count"));
    }
    let mut out = Vec::new();
    let mut pos = 16usize;
    let end = r_count;
    while pos + record_size <= end {
        let fs_block = if jsb.uses_64bit() {
            u64::from_be_bytes(block[pos..pos + 8].try_into().unwrap())
        } else {
            u32::from_be_bytes(block[pos..pos + 4].try_into().unwrap()) as u64
        };
        out.push(RevokeEntry {
            transaction,
            fs_block,
        });
        pos += record_size;
    }
    Ok(out)
}
