//! GPT selection. Validate the matching backup and the complete
//! allocation map before exposing any writable partition-relative addresses.
use crate::{disk::BlockDevice, journal::crc_update, FsError};
use alloc::{collections::BTreeSet, vec::Vec};

pub mod install;

fn word(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn quad(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}

fn header(dev: &mut impl BlockDevice, lba: usize, peer: usize) -> Result<[u8; 512], FsError> {
    let mut h = [0; 512];
    dev.read_block(lba, &mut h)?;
    if &h[..8] != b"EFI PART"
        || word(&h, 8) != 0x10000
        || word(&h, 12) != 92
        || word(&h, 20) != 0
        || quad(&h, 24) != lba as u64
        || quad(&h, 32) != peer as u64
    {
        return Err(FsError::InvalidMagicNumber);
    }
    let crc = word(&h, 16);
    h[16..20].fill(0);
    if !crc_update(u32::MAX, &h[..92]) != crc {
        return Err(FsError::IoError);
    }
    Ok(h)
}

/// Return (first LBA, sector count) for a one-based primary GPT entry.
pub fn select(dev: &mut impl BlockDevice, index: usize) -> Result<(usize, usize), FsError> {
    let mut chosen = None;
    scan(dev, index, |number, e, range| {
        if number == index {
            if quad(e, 48) != 0 {
                return Err(FsError::PermissionDenied);
            }
            chosen = Some(range);
        }
        Ok(())
    })?;
    chosen.ok_or(FsError::FileNotFound)
}

// Keep all selections private until the complete pair of tables passes CRC,
// bounds, overlap and identity checks.
fn scan(
    dev: &mut impl BlockDevice,
    index: usize,
    mut entry: impl FnMut(usize, &[u8], (usize, usize)) -> Result<(), FsError>,
) -> Result<(), FsError> {
    let last = dev
        .block_count()
        .checked_sub(1)
        .filter(|n| *n >= 5)
        .ok_or(FsError::IoError)?;
    let mut mbr = [0; 512];
    dev.read_block(0, &mut mbr)?;
    if mbr[510..] != [85, 170]
        || mbr[450] != 0xee
        || word(&mbr, 454) != 1
        || (1..4).any(|n| mbr[450 + n * 16] != 0)
    {
        return Err(FsError::InvalidMagicNumber);
    }
    let a = header(dev, 1, last)?;
    let b = header(dev, last, 1)?;
    if a[40..72] != b[40..72] || a[80..92] != b[80..92] || word(&a, 84) != 128 {
        return Err(FsError::IoError);
    }
    let n = word(&a, 80) as usize;
    if n == 0 || n > 1024 || index == 0 || index > n {
        return Err(FsError::InvalidPath);
    }
    let blocks = n.div_ceil(4);
    let begin = quad(&a, 40);
    let end = quad(&a, 48);
    let primary = quad(&a, 72);
    let backup = quad(&b, 72);
    if primary < 2
        || primary.checked_add(blocks as u64).is_none_or(|v| v > begin)
        || begin > end
        || end >= backup
        || backup
            .checked_add(blocks as u64)
            .is_none_or(|v| v > last as u64)
    {
        return Err(FsError::IoError);
    }
    let mut ranges = Vec::new();
    let mut ids = BTreeSet::new();
    let mut crc = u32::MAX;
    for i in 0..blocks {
        let mut p = [0; 512];
        let mut q = [0; 512];
        dev.read_block(primary as usize + i, &mut p)?;
        dev.read_block(backup as usize + i, &mut q)?;
        let len = 128 * (n - i * 4).min(4);
        if p[..len] != q[..len] {
            return Err(FsError::IoError);
        }
        crc = crc_update(crc, &p[..len]);
        for (j, e) in p[..len].chunks_exact(128).enumerate() {
            if e[..16] == [0; 16] {
                continue;
            }
            let id: [u8; 16] = e[16..32].try_into().unwrap();
            let first = quad(e, 32);
            let final_lba = quad(e, 40);
            if id == [0; 16]
                || !ids.insert(id)
                || first < begin
                || first > final_lba
                || final_lba > end
            {
                return Err(FsError::IoError);
            }
            ranges.push((first, final_lba));
            entry(
                i * 4 + j + 1,
                e,
                (first as usize, (final_lba - first + 1) as usize),
            )?;
        }
    }
    ranges.sort_unstable();
    if !crc != word(&a, 88) || ranges.windows(2).any(|r| r[0].1 >= r[1].0) {
        return Err(FsError::IoError);
    }
    Ok(())
}
