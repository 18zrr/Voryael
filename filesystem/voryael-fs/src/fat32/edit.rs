//! Bounded, journalled edits to a flat short-name FAT32 volume. Data, both
//! FAT copies, directory entries and FSInfo change in the same transaction.
use super::{Fat32, END_OF_CHAIN};
use crate::{
    disk::BlockDevice,
    journal::{Journal, JOURNAL_BLOCKS},
    FsError,
};
use alloc::{collections::BTreeSet, vec::Vec};

type Sector = [u8; 512];
type Result<T> = core::result::Result<T, FsError>;
const EOC: u32 = 0x0fff_ffff;

pub enum Change<'a> {
    Create,
    Replace(&'a [u8]),
    Rename(&'a str),
    Delete,
}

fn short_name(name: &str) -> Result<[u8; 11]> {
    let name = name.strip_prefix('/').unwrap_or(name);
    let (base, ext) = name.split_once('.').unwrap_or((name, ""));
    if base.is_empty()
        || base.len() > 8
        || ext.len() > 3
        || name.ends_with('.')
        || !base
            .bytes()
            .chain(ext.bytes())
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(FsError::InvalidPath);
    }
    let mut result = [b' '; 11];
    for (out, b) in result.iter_mut().zip(base.bytes()) {
        *out = b.to_ascii_uppercase();
    }
    for (out, b) in result[8..].iter_mut().zip(ext.bytes()) {
        *out = b.to_ascii_uppercase();
    }
    Ok(result)
}

fn first(entry: &[u8]) -> u32 {
    u32::from(u16::from_le_bytes([entry[20], entry[21]])) << 16
        | u32::from(u16::from_le_bytes([entry[26], entry[27]]))
}

struct Layout {
    fat: Vec<u32>,
    root: Vec<u8>,
    info: Sector,
    info_sector: usize,
    backup: usize,
}

impl<B: BlockDevice> Fat32<B> {
    /// Do not expose a possibly half-applied generation on a read-only mount.
    pub fn mount_readonly(device: B) -> Result<Self> {
        let mut fs = Self::geometry(device)?;
        if fs.clusters >= 65525 {
            let mut first = [0; 512];
            fs.device.read_block(fs.fat_start, &mut first)?;
            if u32::from_le_bytes(first[4..8].try_into().unwrap()) & EOC < END_OF_CHAIN {
                return Err(FsError::IoError);
            }
        }
        let end = fs.boot.total_sectors_32 as usize;
        if fs.device.block_count() == end + JOURNAL_BLOCKS + 1 {
            let mut b = [0; 512];
            fs.device.read_block(end + JOURNAL_BLOCKS, &mut b)?;
            if &b[..8] == b"VFATWAL1" {
                fs.device.read_block(end, &mut b)?;
                if b.iter().any(|&v| v != 0) {
                    return Err(FsError::IoError);
                }
            }
        }
        Ok(fs)
    }
    /// Require a volume-specific marker outside the BPB volume, followed by
    /// no other data. Never claim unused partition padding automatically.
    pub fn mount_writable(device: B) -> Result<Self> {
        let mut fs = Self::geometry(device)?;
        let end = fs.boot.total_sectors_32 as usize;
        if fs.device.block_count() != end + JOURNAL_BLOCKS + 1
            || !(65525..=262144).contains(&fs.clusters)
            || fs.boot.number_of_fats != 2
        {
            return Err(FsError::PermissionDenied);
        }
        let mut marker = [0; 512];
        let mut boot = [0; 512];
        fs.device.read_block(0, &mut boot)?;
        fs.device.read_block(end + JOURNAL_BLOCKS, &mut marker)?;
        if &marker[..8] != b"VFATWAL1"
            || marker[8..12] != boot[67..71]
            || marker[12..16] != boot[32..36]
            || marker[16..].iter().any(|&v| v != 0)
        {
            return Err(FsError::PermissionDenied);
        }
        fs.device.read_block(end, &mut marker)?;
        if marker.iter().any(|&v| v != 0) && &marker[28..32] != b"CRC1" {
            return Err(FsError::IoError);
        }
        Journal::replay(&mut fs.device, end)?;
        fs.layout()?;
        fs.writable = true;
        Ok(fs)
    }

    fn layout(&mut self) -> Result<Layout> {
        let mut b = [0; 512];
        let mut mirror = [0; 512];
        self.device.read_block(0, &mut b)?;
        let info_sector = u16::from_le_bytes([b[48], b[49]]) as usize;
        let backup = u16::from_le_bytes([b[50], b[51]]) as usize;
        if info_sector == 0
            || backup <= info_sector
            || backup + info_sector >= self.fat_start
            || b[65] & 3 != 0
        {
            return Err(FsError::IoError);
        }
        self.device.read_block(backup, &mut mirror)?;
        if mirror != b {
            return Err(FsError::IoError);
        }
        let mut info = [0; 512];
        self.device.read_block(info_sector, &mut info)?;
        self.device.read_block(backup + info_sector, &mut mirror)?;
        for sec in [&info, &mirror] {
            if &sec[..4] != b"RRaA" || &sec[484..488] != b"rrAa" || sec[508..] != [0, 0, 85, 170] {
                return Err(FsError::IoError);
            }
        }
        let n = self.clusters as usize + 2;
        let mut fat = Vec::with_capacity(n);
        for i in 0..n.div_ceil(128) {
            self.device.read_block(self.fat_start + i, &mut b)?;
            self.device.read_block(
                self.fat_start + self.boot.fat_size_32 as usize + i,
                &mut mirror,
            )?;
            if b != mirror {
                return Err(FsError::IoError);
            }
            for p in b.chunks_exact(4).take(n - fat.len()) {
                fat.push(u32::from_le_bytes(p.try_into().unwrap()));
            }
        }
        if fat[0] & 0x0fff_fff8 != 0x0fff_fff8
            || fat[1] & EOC < END_OF_CHAIN
            || fat[self.boot.root_cluster as usize] & EOC < END_OF_CHAIN
        {
            return Err(FsError::IoError);
        }
        // Restrict writes to one root cluster and regular short-name files.
        // Validate every owner before treating a zero FAT entry as free.
        let cluster_bytes = self.boot.sectors_per_cluster as usize * 512;
        let mut root = vec![0; cluster_bytes];
        for (i, p) in root.as_chunks_mut::<512>().0.iter_mut().enumerate() {
            self.device
                .read_block(self.cluster_sector(self.boot.root_cluster) + i, p)?;
        }
        let mut used = vec![false; n];
        used[self.boot.root_cluster as usize] = true;
        let mut names = BTreeSet::new();
        for item in root.chunks_exact(32).take_while(|p| p[0] != 0) {
            if item[0] == 0xe5 {
                continue;
            }
            if item[11] == 8 {
                if first(item) != 0 || item[28..32] != [0; 4] {
                    return Err(FsError::IoError);
                }
                continue;
            }
            // Only admit canonical on-disk SFNs for editing. A lowercase
            // or OEM alias must not compare differently in lookup and create.
            for field in [&item[..8], &item[8..11]] {
                let end = super::trim_spaces(field);
                if end.iter().any(|b| {
                    !(b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
                }) {
                    return Err(FsError::InvalidPath);
                }
            }
            if item[0] == b' ' {
                return Err(FsError::InvalidPath);
            }
            if item[11] & !0x27 != 0 || !names.insert(<[u8; 11]>::try_from(&item[..11]).unwrap()) {
                return Err(FsError::IoError);
            }
            let size = u32::from_le_bytes(item[28..32].try_into().unwrap()) as usize;
            let mut c = first(item) as usize;
            for _ in 0..size.div_ceil(cluster_bytes) {
                if !(2..n).contains(&c) || used[c] {
                    return Err(FsError::IoError);
                }
                used[c] = true;
                c = (fat[c] & EOC) as usize;
            }
            if (size == 0 && c != 0) || (size != 0 && c < (END_OF_CHAIN as usize)) {
                return Err(FsError::IoError);
            }
        }
        if fat
            .iter()
            .zip(&used)
            .skip(2)
            .any(|(v, owned)| (v & EOC != 0) != *owned)
        {
            return Err(FsError::IoError);
        }
        Ok(Layout {
            fat,
            root,
            info,
            info_sector,
            backup,
        })
    }

    /// Apply one root-level operation, or leave the previous generation
    /// intact. A failed commit requires remount and replay before reuse.
    pub fn change(&mut self, path: &str, change: Change<'_>) -> Result<()> {
        if !self.writable || self.failed {
            return Err(FsError::PermissionDenied);
        }
        let name = short_name(path)?;
        let mut layout = self.layout()?;
        let find = |name: &[u8; 11]| {
            layout
                .root
                .chunks_exact(32)
                .take_while(|p| p[0] != 0)
                .position(|p| &p[..11] == name)
        };
        let existing = find(&name);
        let slot = if matches!(change, Change::Create) {
            if existing.is_some() {
                return Err(FsError::InvalidPath);
            }
            layout
                .root
                .chunks_exact(32)
                .position(|p| matches!(p[0], 0 | 0xe5))
                .ok_or(FsError::DiskFull)?
        } else {
            existing.ok_or(FsError::FileNotFound)?
        };
        let new_name = if let Change::Rename(to) = change {
            if to.contains('/') {
                return Err(FsError::InvalidPath);
            }
            let new = short_name(to)?;
            if find(&new).is_some() {
                return Err(FsError::InvalidPath);
            }
            new
        } else {
            name
        };
        let original = layout.fat.clone();
        let append = layout.root[slot * 32] == 0;
        let entry = &mut layout.root[slot * 32..slot * 32 + 32];
        if existing.is_some() && entry[11] & 0x1f != 0 {
            return Err(FsError::PermissionDenied);
        }
        let mut journal = Journal::new();
        if matches!(change, Change::Replace(_) | Change::Delete) {
            let mut c = first(entry) as usize;
            while (2..layout.fat.len()).contains(&c) {
                let next = layout.fat[c] & EOC;
                layout.fat[c] &= !EOC;
                c = next as usize;
            }
        }
        match change {
            Change::Delete => entry[0] = 0xe5,
            Change::Rename(_) => entry[..11].copy_from_slice(&new_name),
            Change::Create => {
                entry.fill(0);
                entry[..11].copy_from_slice(&name);
                entry[11] = 0x20;
            }
            Change::Replace(data) => {
                if data.len() > 8192 {
                    return Err(FsError::DiskFull);
                }
                let per = self.boot.sectors_per_cluster as usize;
                let mut head = 0u32;
                let mut prev = None;
                let mut candidate = 2;
                for chunk in data.chunks(512 * per) {
                    while candidate < layout.fat.len() && layout.fat[candidate] & EOC != 0 {
                        candidate += 1;
                    }
                    if candidate == layout.fat.len() {
                        return Err(FsError::DiskFull);
                    }
                    let c = candidate as u32;
                    if let Some(last) = prev {
                        layout.fat[last] = (layout.fat[last] & !EOC) | c;
                    } else {
                        head = c;
                    }
                    layout.fat[candidate] |= EOC;
                    prev = Some(candidate);
                    for (i, part) in chunk.chunks(512).enumerate() {
                        let mut b = [0; 512];
                        b[..part.len()].copy_from_slice(part);
                        journal.stage((self.cluster_sector(c) + i) as u32, &b)?;
                    }
                }
                entry[20..22].copy_from_slice(&((head >> 16) as u16).to_le_bytes());
                entry[26..28].copy_from_slice(&(head as u16).to_le_bytes());
                entry[28..32].copy_from_slice(&(data.len() as u32).to_le_bytes());
            }
        }
        // Entries after a FAT end marker need not be zero. If appending,
        // move the marker even when it falls in the next directory sector.
        let mut last_slot = slot;
        if append && (slot + 1) * 32 < layout.root.len() {
            last_slot += 1;
            layout.root[last_slot * 32] = 0;
        }
        for sector in slot / 16..=last_slot / 16 {
            journal.stage(
                (self.cluster_sector(self.boot.root_cluster) + sector) as u32,
                layout.root[sector * 512..sector * 512 + 512]
                    .try_into()
                    .unwrap(),
            )?;
        }
        for (i, (old, new)) in original.chunks(128).zip(layout.fat.chunks(128)).enumerate() {
            if old == new {
                continue;
            }
            let mut b = [0; 512];
            self.device.read_block(self.fat_start + i, &mut b)?;
            for (p, v) in b.chunks_exact_mut(4).zip(new) {
                p.copy_from_slice(&v.to_le_bytes());
            }
            for start in [
                self.fat_start,
                self.fat_start + self.boot.fat_size_32 as usize,
            ] {
                journal.stage((start + i) as u32, &b)?;
            }
        }
        let free = layout.fat[2..].iter().filter(|v| *v & EOC == 0).count() as u32;
        layout.info[488..492].copy_from_slice(&free.to_le_bytes());
        layout.info[492..496].fill(0xff);
        for i in [layout.info_sector, layout.backup + layout.info_sector] {
            journal.stage(i as u32, &layout.info)?;
        }
        let result = journal.commit(&mut self.device, self.boot.total_sectors_32 as usize, 1);
        self.failed = result.is_err();
        result
    }

    pub fn sync(&mut self) -> Result<()> {
        if self.failed {
            return Err(FsError::IoError);
        }
        self.device.sync()
    }
}
