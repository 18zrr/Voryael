// Adapted from rust-fs-ext4 caf015b339a697936289c0b35eff540ea0c76a9b (MIT, see LICENSES/ext4-core.txt).
//! JBD2 journal replay applier.
//!
//! Turns a [`journal::ReplayPlan`] (plan-layer output from the walker) into
//! actual `write_at` calls on a writable [`BlockDevice`]. The corresponding
//! read-side walker is [`crate::journal::walk`]; the write-side producer is
//! [`crate::transaction::Transaction`]. Closing the loop:
//!
//!   Transaction::commit ──(journal bytes)──▶ disk
//!                                              │
//!                         journal::walk ◀──────┘
//!                              │
//!                              ▼
//!                   journal_apply::apply  ──▶ final-location disk writes
//!
//! Mount flow (when journal is dirty), in [`replay_if_dirty`]:
//!
//! ```text
//!   1. A read-only device: dirty media is refused by mount.
//!   2. Parse the JBD2 superblock via jbd2::read_superblock; clean: clear a
//!      leftover needs_recovery and return.
//!   3. Refuse a volume with a write-breaking INCOMPAT bit.
//!   4. plan = journal::walk(&fs, &jsb)?; journal_apply::apply(&fs, &plan)?
//!   5. Mark the journal clean, then clear needs_recovery.
//!   6. The mount continues, read-write.
//! ```
//!
//! Once the writes are flushed, the journal superblock gets `s_start = 0`
//! and the sequence one past the first uncommitted transaction, and the ext4
//! superblock loses `needs_recovery` (#228). Left dirty, every later mount
//! replayed the same log again and `e2fsck` reported a journal with data
//! in it. The order matters: a crash between the two leaves a clean
//! journal flagged for recovery, which recovers nothing; the reverse would
//! be a live journal Linux wipes.

use crate::error::{Error, Result};
use crate::fs::Filesystem;
use crate::inode::Inode;
use crate::jbd2::{self, JournalSuperblock};
use crate::journal::ReplayPlan;
use crate::prelude::Vec;

/// Set or clear `INCOMPAT_RECOVER` (`needs_recovery`) in a 1024-byte
/// superblock image, redoing its checksum under `metadata_csum`.
pub(crate) fn set_needs_recovery_in(sb: &mut [u8], on: bool) {
    let recover = crate::features::Incompat::RECOVER.bits();
    let incompat = u32::from_le_bytes(sb[0x60..0x64].try_into().unwrap());
    let incompat = if on {
        incompat | recover
    } else {
        incompat & !recover
    };
    sb[0x60..0x64].copy_from_slice(&incompat.to_le_bytes());
    let ro_compat = u32::from_le_bytes(sb[0x64..0x68].try_into().unwrap());
    if ro_compat & crate::features::RoCompat::METADATA_CSUM.bits() != 0 {
        let csum = crate::checksum::linux_crc32c(!0, &sb[..0x3FC]);
        sb[0x3FC..0x400].copy_from_slice(&csum.to_le_bytes());
    }
}

/// Set or clear `needs_recovery` in the primary superblock on `dev`. Linux
/// replays a journal only when this is set, and wipes one when it is not.
pub(crate) fn write_needs_recovery(dev: &dyn crate::block_io::BlockDevice, on: bool) -> Result<()> {
    let at = crate::superblock::SUPERBLOCK_OFFSET;
    let mut sb = vec![0u8; 1024];
    dev.read_at(at, &mut sb)?;
    set_needs_recovery_in(&mut sb, on);
    dev.write_at(at, &sb)
}

/// Clear `needs_recovery` in the primary superblock, and in the same write
/// set its free block and inode counts to the sums over the group
/// descriptors.
///
/// Those two summary counts are the one part of a crashed volume the
/// descriptors do not vouch for. The kernel keeps them in memory and writes
/// them back lazily, not with each transaction, so its log carries the
/// descriptors' counts and leaves the superblock's behind; once the log is
/// replayed, `e2fsck -fn` reports "Free blocks count wrong" and "Free
/// inodes count wrong" until something recounts (#506,
/// `tests/lazy_write_over_kernel_log.rs`). Recovery is where the volume is
/// brought back to consistent, so the recount happens here.
fn finish_recovery(fs: &Filesystem) -> Result<()> {
    let at = crate::superblock::SUPERBLOCK_OFFSET;
    let mut raw = vec![0u8; 1024];
    fs.dev.read_at(at, &mut raw)?;
    let sb = crate::superblock::Superblock::parse(raw.clone())?;
    let csum = crate::checksum::Checksummer::from_superblock(&sb);
    let groups = crate::bgd::read_all(fs.dev.as_ref(), &sb, &csum)?;
    let free_blocks: u64 = groups.iter().map(|g| g.free_blocks_count as u64).sum();
    let free_inodes: u64 = groups.iter().map(|g| g.free_inodes_count as u64).sum();
    let free_inodes = u32::try_from(free_inodes).map_err(|_| {
        Error::Corrupt("journal_apply: the group descriptors count more free inodes than fit")
    })?;
    raw[0x0C..0x10].copy_from_slice(&(free_blocks as u32).to_le_bytes());
    if sb.is_64bit() {
        raw[0x158..0x15C].copy_from_slice(&((free_blocks >> 32) as u32).to_le_bytes());
    }
    raw[0x10..0x14].copy_from_slice(&free_inodes.to_le_bytes());
    // Clearing the flag re-stamps the checksum over the counts as well.
    set_needs_recovery_in(&mut raw, false);
    fs.dev.write_at(at, &raw)
}

/// Record a replayed journal as done: `s_start = 0` and `s_sequence` the one
/// past the first uncommitted transaction, checksum redone, flushed.
fn mark_journal_clean(fs: &Filesystem, jsb: &JournalSuperblock, plan: &ReplayPlan) -> Result<()> {
    let raw = fs.read_inode_raw(fs.sb.journal_inode)?;
    let jinode = Inode::parse(&raw)?;
    let phys = jbd2::journal_block_to_physical(fs, &jinode, 0)?
        .ok_or(Error::Corrupt("journal_apply: journal superblock unmapped"))?;
    let at = byte_offset_of(fs, phys)?;
    let mut buf = vec![0u8; 1024];
    fs.dev.read_at(at, &mut buf)?;
    if u32::from_be_bytes(buf[0..4].try_into().unwrap()) != jbd2::JBD2_MAGIC_NUMBER {
        return Err(Error::Corrupt(
            "journal_apply: journal superblock lost its magic during replay",
        ));
    }
    // Restart the log one past the first transaction the walk did not find
    // committed, skipping that ID rather than reusing it: a torn tail may
    // already carry it, and
    // reusing it could let a stale block pass as part of the next transaction.
    // `next_sequence` rather than `last_commit`, whose 0 is also a real ID.
    let sequence = plan.next_sequence.unwrap_or(jsb.sequence).wrapping_add(1);
    buf[0x18..0x1C].copy_from_slice(&sequence.to_be_bytes());
    buf[0x1C..0x20].copy_from_slice(&0u32.to_be_bytes());
    if jsb.uses_csum_v2_or_v3() {
        buf[0xFC..0x100].fill(0);
        let csum = crate::checksum::linux_crc32c(!0, &buf);
        buf[0xFC..0x100].copy_from_slice(&csum.to_be_bytes());
    }
    fs.dev.write_at(at, &buf)?;
    fs.dev.flush()
}

/// Where a block number lands on the device, or a refusal.
///
/// Replay is the one operation that writes to a block number the image
/// itself chose. It runs at mount, before anybody has asked for a file,
/// and the number comes from a descriptor tag inside the journal --
/// which is to say, from whoever wrote the image.
///
/// Two things go wrong when that number is taken on trust:
///
///   - a block past the end of the filesystem writes past the end of the
///     device. Against a file-backed image that is not an error at all;
///     the file simply grows, and a tag naming block 0xDEADBEEF turns a
///     16 MiB image into a 15 TB one.
///   - a block number above `2^64 / block_size` wraps. At a 4 KiB block
///     size, block `2^52` multiplies out to exactly 0 -- the boot sector
///     and the primary superblock -- and the replay overwrites them with
///     contents the image supplied, then reports success.
///
/// Neither is a write to be clamped into range. A destination the
/// filesystem does not contain means the journal is not describing this
/// filesystem, so the replay stops and the mount fails rather than
/// applying the part of it that happened to be in range.
pub(crate) fn byte_offset_of(fs: &Filesystem, block: u64) -> Result<u64> {
    byte_offset_in(
        block,
        fs.sb.blocks_count,
        fs.sb.block_size(),
        fs.dev.size_bytes(),
    )
}

/// The same rule, for callers that hold the pieces rather than the
/// `Filesystem` -- `journal_writer` writes through a `&dyn BlockDevice`
/// after the mount has gone out of scope.
pub(crate) fn byte_offset_in(
    block: u64,
    blocks_count: u64,
    block_size: u32,
    device_bytes: u64,
) -> Result<u64> {
    if block >= blocks_count {
        return Err(Error::Corrupt(
            "journal: names a block past the end of the filesystem",
        ));
    }
    let block_size = block_size as u64;
    let offset = block
        .checked_mul(block_size)
        .ok_or(Error::Corrupt("journal: block offset overflows"))?;
    // `blocks_count` is the image's own claim about its size, so a
    // truncated image passes the check above and still reaches past the
    // device. The device is asked directly.
    let end = offset
        .checked_add(block_size)
        .ok_or(Error::Corrupt("journal: block offset overflows"))?;
    if end > device_bytes {
        return Err(Error::Corrupt(
            "journal: names a block past the end of the device",
        ));
    }
    Ok(offset)
}

/// Apply all writes in `plan` to `fs.dev`. Each `ReplayEntry` names a
/// journal-block source and a fs-block destination; we read the source
/// contents and overwrite the destination. Revoked writes are already
/// filtered out of `plan.writes` by [`ReplayPlan::filter_revoked`] (called
/// by [`crate::journal::walk`]).
///
/// Returns the number of blocks written. Errors propagate from either the
/// journal read or the final-location write.
fn apply(fs: &Filesystem, jsb: &JournalSuperblock, plan: &ReplayPlan) -> Result<usize> {
    validate_primary(fs, plan)?;
    if !fs.dev.is_writable() {
        return Err(Error::Corrupt(
            "journal_apply: device is not writable; cannot replay",
        ));
    }

    // EVERY ENTRY IS RESOLVED BEFORE ANY IS WRITTEN. Checked inside the
    // write loop, a bad destination was found after the entries before it
    // were already on disk, and the mount failed over a filesystem it had
    // half replayed (#150). A refusal is only free before the first write.
    //
    // Source: journal_block is a logical block inside the journal inode,
    // resolved to a physical fs block via the extent tree. Destination:
    // fs_block, bounds-checked against the filesystem and the device.
    let resolved = resolve(fs, plan)?;
    // The checked ring is 1023 blocks. Build the final view privately and
    // verify it before any home I/O. Repeated destinations use the latest
    // committed bytes, including if recovery is itself interrupted.
    stage(fs, jsb, plan, &resolved)?;
    validate_checkpoint(fs)?;
    for (w, &(_, destination)) in plan.writes.iter().zip(&resolved) {
        fs.dev.write_at(destination, &fs.read_block(w.fs_block)?)?;
    }

    // The dirty cursor must remain durable until all home writes are stable.
    fs.dev.flush()?;

    fs.dev.unpin_all();
    Ok(resolved.len())
}

pub(crate) fn validate_checkpoint(fs: &Filesystem) -> Result<()> {
    validate_allocation(fs)?;
    // Account partitions have a fixed scan budget. Reject conflicting
    // ownership, including aliases of the journal, before any home write.
    let report = crate::verify::verify(fs)?;
    if !report.is_clean() || !report.warnings.is_empty() {
        return Err(Error::NeedsCheck("inconsistent ext4 block ownership"));
    }
    let logical = fs.audit(fs.sb.inodes_count, 8192)?;
    let live = crate::superblock::Superblock::read(fs.dev.as_ref())?;
    // Inode 8 is the sole allocated non-namespace inode apart from
    // orphan-chain members pending the mount's reclamation pass.
    if !logical.is_clean()
        || (live.last_orphan == 0 && logical.inodes_visited + 1 != report.inodes_walked)
    {
        return Err(Error::NeedsCheck("inconsistent ext4 namespace"));
    }
    Ok(())
}

/// Check the final descriptor table, allocation maps and journal identity.
/// Only counters, checksums and allocation flags can change during recovery.
pub(crate) fn validate_allocation(fs: &Filesystem) -> Result<()> {
    let groups = crate::bgd::read_all(fs.dev.as_ref(), &fs.sb, &fs.csum)?;
    let journal =
        crate::journal_writer::JournalWriter::open(fs)?.ok_or(Error::Corrupt("lost journal"))?;
    let sb = &fs.sb;
    let descriptors =
        (sb.block_group_count() * u64::from(sb.desc_size)).div_ceil(u64::from(sb.block_size()));
    let table_blocks = (u64::from(sb.inodes_per_group) * u64::from(sb.inode_size))
        .div_ceil(u64::from(sb.block_size()));
    for (index, (old, new)) in fs.groups.iter().zip(&groups).enumerate() {
        if (old.inode_table, old.inode_bitmap, old.block_bitmap)
            != (new.inode_table, new.inode_bitmap, new.block_bitmap)
        {
            return Err(Error::Corrupt("replay relocates group metadata"));
        }
        let first = index as u64 * u64::from(sb.blocks_per_group);
        let count = (sb.blocks_count - first).min(u64::from(sb.blocks_per_group));
        let header = if sb.group_has_super(index as u64) {
            1 + descriptors
        } else {
            0
        };
        let reserved = header + 2 + table_blocks;
        if reserved > count
            || new.block_bitmap != first + header
            || new.inode_bitmap != new.block_bitmap + 1
            || new.inode_table != new.inode_bitmap + 1
            || new.flags & !7 != 0
            || new.itable_unused > new.free_inodes_count
            || (new.flags & !old.flags & 3) != 0
        {
            return Err(Error::Unsupported("non-native block group layout"));
        }
        for (block, bits, stored, free, valid, required) in [
            (
                new.block_bitmap,
                sb.blocks_per_group,
                new.block_bitmap_csum,
                new.free_blocks_count,
                count,
                reserved,
            ),
            (
                new.inode_bitmap,
                sb.inodes_per_group,
                new.inode_bitmap_csum,
                new.free_inodes_count,
                u64::from(sb.inodes_per_group),
                if index == 0 { 10 } else { 0 },
            ),
        ] {
            // Only admit canonical empty groups. The descriptor checksum
            // binds the derived counts and native metadata locations. A
            // replay may materialize a map but must never hide a live one.
            let inode = block == new.inode_bitmap;
            let lazy = if inode {
                crate::bgd::BgdFlags::INODE_UNINIT
            } else {
                crate::bgd::BgdFlags::BLOCK_UNINIT
            };
            if new.flags().contains(lazy) {
                if index == 0
                    || stored != 0
                    || u64::from(free) != valid - required
                    || (inode && (new.itable_unused != bits || new.used_dirs_count != 0))
                    || (!inode
                        && (index + 1 == groups.len()
                            || !new.flags().contains(crate::bgd::BgdFlags::INODE_UNINIT)))
                {
                    return Err(Error::Corrupt("invalid lazy allocation group"));
                }
                continue;
            }
            let bytes = fs.read_block(block)?;
            let bitmap = bytes
                .get(..(bits / 8) as usize)
                .ok_or(Error::Corrupt("oversized bitmap"))?;
            if bits % 8 != 0 || fs.csum.crc(bitmap) != stored {
                return Err(Error::BadChecksum {
                    what: "allocation bitmap",
                });
            }
            let allocated = |bit: u64| {
                bitmap
                    .get((bit / 8) as usize)
                    .is_some_and(|byte| byte & (1 << (bit % 8)) != 0)
            };
            if bitmap.iter().map(|b| b.count_zeros()).sum::<u32>() != free
                || !(0..required).all(allocated)
                || !(valid..u64::from(bits)).all(allocated)
                || (inode && (bits - new.itable_unused..bits).any(|i| allocated(i.into())))
                || (index == 0
                    && block == new.block_bitmap
                    && !journal.blocks().iter().copied().all(allocated))
            {
                return Err(Error::Corrupt(
                    "allocation counter, padding or reserved bit",
                ));
            }
        }
    }
    Ok(())
}

/// Never infer a new CRC for damaged metadata. A split primary is
/// recoverable only when a fully committed JBD2 transaction supplies a
/// valid replacement with identical immutable fields. Validate before
/// writing any home locations, even when the current header is intact.
pub(crate) fn validate_primary(fs: &Filesystem, plan: &ReplayPlan) -> Result<()> {
    let mut verified = fs.csum.verify_superblock(&fs.sb.raw);
    for w in plan.writes.iter().filter(|w| w.fs_block == 0) {
        let (inode, _) = fs.read_inode_verified(fs.sb.journal_inode)?;
        let source = jbd2::journal_block_to_physical(fs, &inode, w.journal_block)?
            .ok_or(Error::Corrupt("unmapped journaled primary"))?;
        let block = fs.read_block(source)?;
        let logged = block
            .get(1024..2048)
            .ok_or(Error::Corrupt("short journaled primary"))?;
        if !fs.csum.verify_superblock(logged) {
            return Err(Error::BadChecksum {
                what: "journaled primary",
            });
        }
        // Only free counts, label, orphan head, write time and CRC may
        // change under the native profile. In particular the UUID, flags,
        // journal mapping and descriptor geometry must all match.
        for i in 0..1024 {
            if !matches!(i, 0x0c..=0x13 | 0x30..=0x33 | 0x78..=0x87 | 0xe8..=0xeb | 0x158..=0x15b | 0x3fc..=0x3ff)
                && logged[i] != fs.sb.raw[i]
            {
                return Err(Error::Corrupt(
                    "journaled primary changes identity or geometry",
                ));
            }
        }
        verified = true;
    }
    if !verified {
        return Err(Error::BadChecksum { what: "superblock" });
    }
    Ok(())
}

fn stage(
    fs: &Filesystem,
    jsb: &JournalSuperblock,
    plan: &ReplayPlan,
    resolved: &[(u64, u64)],
) -> Result<()> {
    let block_size = fs.sb.block_size() as u64;
    let seed = jsb.csum_seed();
    for (w, &(source, _)) in plan.writes.iter().zip(resolved) {
        let mut buf = vec![0u8; block_size as usize];
        fs.dev.read_at(source, &mut buf)?;
        if jbd2::tag_checksum(seed, w.transaction, &buf) != w.checksum {
            return Err(Error::BadChecksum {
                what: "journal payload changed during recovery",
            });
        }
        if w.flags & crate::journal::TAG_ESCAPED != 0 {
            buf[0..4].copy_from_slice(&crate::jbd2::JBD2_MAGIC_NUMBER.to_be_bytes());
        }
        fs.dev.populate_cache(w.fs_block, buf);
    }
    Ok(())
}

/// Each entry's journal source and filesystem destination as device byte
/// offsets, or the refusal for the first that has none.
fn resolve(fs: &Filesystem, plan: &ReplayPlan) -> Result<Vec<(u64, u64)>> {
    let raw = fs.read_inode_raw(fs.sb.journal_inode)?;
    let jinode = Inode::parse(&raw)?;
    let journal = crate::journal_writer::JournalWriter::open(fs)?
        .ok_or(Error::Corrupt("journal disappeared during replay"))?;
    plan.writes
        .iter()
        .map(|w| {
            if journal.blocks().contains(&w.fs_block) {
                return Err(Error::Corrupt("replay would overwrite its own journal"));
            }
            let phys = jbd2::journal_block_to_physical(fs, &jinode, w.journal_block)?
                .ok_or(Error::Corrupt("journal_apply: journal block unmapped"))?;
            Ok((byte_offset_of(fs, phys)?, byte_offset_of(fs, w.fs_block)?))
        })
        .collect()
}

/// Convenience: mount-time entry point. Reads the journal superblock and,
/// if the journal is dirty AND the device is writable, walks + applies in
/// one shot. Returns the number of blocks replayed (0 if clean or device
/// is read-only — the latter is not an error; mount proceeds read-only).
pub(crate) fn replay_if_dirty(fs: &Filesystem) -> Result<usize> {
    if !fs.dev.is_writable() {
        return Ok(0);
    }
    let Some(jsb) = jbd2::read_superblock(fs)? else {
        return Ok(0); // no journal inode → nothing to replay
    };
    if jsb.is_clean() {
        validate_checkpoint(fs)?;
        // A crash between the clean journal and the cleared flag leaves
        // the flag behind with nothing to recover, and the summary counts
        // as stale as after any other crash.
        if fs.sb.feature_incompat & crate::features::Incompat::RECOVER.bits() != 0 {
            finish_recovery(fs)?;
            fs.dev.flush()?;
        }
        return Ok(0);
    }
    // Replay writes to the volume, so it refuses what every other write
    // refuses. The mount checks these bits too, but a lazy mount checked
    // while it was read-only and calls this once it is writable (#117).
    let write_breaking = crate::features::write_breaking_incompat(fs.sb.feature_incompat);
    if write_breaking != 0 {
        return Err(crate::Error::UnsupportedIncompat(write_breaking));
    }
    let plan = crate::journal::walk(fs, &jsb)?;
    // Our writer publishes s_start only *after* flushing the commit.
    // A missing first commit can mean corrupted evidence of partially
    // checkpointed home blocks. Retain the log rather than declaring it clean.
    // A torn tail following a complete transaction is ignored by the walker.
    if plan.next_sequence.is_none() {
        return Err(Error::NeedsCheck(
            "published journal lacks a valid first commit",
        ));
    }
    let applied = apply(fs, &jsb, &plan)?;
    mark_journal_clean(fs, &jsb, &plan)?;
    finish_recovery(fs)?;
    fs.dev.flush()?;
    Ok(applied)
}

/// Describe the JBD2 superblock fields most relevant to replay decisions.
/// Useful for diagnostics and for tests that want to assert on the state
/// before and after replay.
#[derive(Debug, Clone)]
pub struct ReplaySummary {
    pub clean: bool,
    pub sequence: u32,
    pub start: u32,
    pub max_len: u32,
    pub has_revoke: bool,
    pub uses_64bit: bool,
    pub uses_csum_v2_or_v3: bool,
}

impl From<&JournalSuperblock> for ReplaySummary {
    fn from(jsb: &JournalSuperblock) -> Self {
        Self {
            clean: jsb.is_clean(),
            sequence: jsb.sequence,
            start: jsb.start,
            max_len: jsb.max_len,
            has_revoke: jsb.has_revoke(),
            uses_64bit: jsb.uses_64bit(),
            uses_csum_v2_or_v3: jsb.uses_csum_v2_or_v3(),
        }
    }
}
