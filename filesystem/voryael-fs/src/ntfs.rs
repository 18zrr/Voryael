//! Conservative read-only NTFS 3.1 reader. Admission requires a complete
//! scan of a small contiguous MFT, clean volume flags and an empty log.
use crate::{disk::BlockDevice, FsError};
use alloc::{string::String, vec::Vec};

type Result<T> = core::result::Result<T, FsError>;
const ROOT: usize = 5;
const MAX_RECORDS: usize = 512;
const LIMIT: usize = 8 << 20;

fn u16at(b: &[u8], n: usize) -> u16 {
    u16::from_le_bytes(b[n..n + 2].try_into().unwrap())
}
fn u32at(b: &[u8], n: usize) -> u32 {
    u32::from_le_bytes(b[n..n + 4].try_into().unwrap())
}
fn u64at(b: &[u8], n: usize) -> u64 {
    u64::from_le_bytes(b[n..n + 8].try_into().unwrap())
}

pub struct NtfsFile {
    pub reference: u64,
    pub name: String,
    pub size: u64,
    pub is_directory: bool,
}

struct Name {
    parent: u64,
    id: usize,
    text: String,
}

pub struct Ntfs<B: BlockDevice> {
    device: B,
    cluster: usize,
    sectors: usize,
    mft: usize,
    record_size: usize,
    names: Vec<Name>,
}

// Keep the attribute header separate from its resident payload. Attribute
// type and residence are never inferred from bytes in the file itself.
fn attributes(record: &[u8]) -> Result<Vec<&[u8]>> {
    let used = u32at(record, 24) as usize;
    let mut off = u16at(record, 20) as usize;
    if used > record.len() || off < 48 || off % 8 != 0 {
        return Err(FsError::IoError);
    }
    let mut attrs = Vec::new();
    while off + 4 <= used {
        let kind = u32at(record, off);
        if kind == u32::MAX {
            return Ok(attrs);
        }
        if off + 16 > used || kind == 0x20 {
            return Err(FsError::IoError);
        }
        let len = u32at(record, off + 4) as usize;
        if len < 24 || len % 8 != 0 || len > used - off {
            return Err(FsError::IoError);
        }
        let attr = &record[off..off + len];
        if attr[8] > 1 || (attr[8] == 1 && len < 64) {
            return Err(FsError::IoError);
        }
        attrs.push(attr);
        off += len;
    }
    Err(FsError::IoError)
}

fn resident(a: &[u8]) -> Result<&[u8]> {
    let off = u16at(a, 20) as usize;
    if a[8] != 0 || off < 24 || u16at(a, 12) != 0 {
        return Err(FsError::IoError);
    }
    a.get(off..off + u32at(a, 16) as usize)
        .ok_or(FsError::IoError)
}
fn unnamed<'a>(attrs: &[&'a [u8]], kind: u32) -> Result<&'a [u8]> {
    let mut found = attrs
        .iter()
        .copied()
        .filter(|a| u32at(a, 0) == kind && a[9] == 0);
    let first = found.next().ok_or(FsError::FileNotFound)?;
    if found.next().is_some() {
        return Err(FsError::IoError);
    }
    Ok(first)
}

impl<B: BlockDevice> Ntfs<B> {
    /// Admit only layouts whose MFT coverage and shutdown state can be checked.
    pub fn mount(mut device: B) -> Result<Self> {
        let mut b = [0; 512];
        device.read_block(0, &mut b)?;
        if &b[3..11] != b"NTFS    "
            || b[510..] != [0x55, 0xaa]
            || u16at(&b, 11) != 512
            || !b[13].is_power_of_two()
            || b[13] > 128
        {
            return Err(FsError::InvalidMagicNumber);
        }
        let sectors = u64at(&b, 40) as usize;
        let cluster = b[13] as usize;
        let record_size = match b[64] as i8 {
            n @ 1..=8 => n as usize * cluster * 512,
            n @ -12..=-9 => 1usize << (-n),
            _ => return Err(FsError::IoError),
        };
        let mft = (u64at(&b, 48) as usize)
            .checked_mul(cluster)
            .ok_or(FsError::IoError)?;
        if record_size > 4096 || sectors > device.block_count() || mft >= sectors {
            return Err(FsError::IoError);
        }
        let mut fs = Self {
            device,
            cluster,
            sectors,
            mft,
            record_size,
            names: Vec::new(),
        };
        let first = fs.record(0)?;
        let attrs = attributes(&first)?;
        let mft_data = unnamed(&attrs, 0x80)?;
        let (size, runs) = fs.runs(mft_data)?;
        if runs.len() != 1
            || runs[0].0 != mft
            || size % record_size != 0
            || !(16..=MAX_RECORDS).contains(&(size / record_size))
        {
            return Err(FsError::IoError);
        }
        let volume = fs.record(3)?;
        let info = resident(unnamed(&attributes(&volume)?, 0x70)?)?;
        if info.len() < 12 || info[8..12] != [3, 1, 0, 0] {
            return Err(FsError::IoError);
        }
        let log = fs.record(2)?;
        let data = unnamed(&attributes(&log)?, 0x80)?;
        let (log_size, runs) = fs.runs(data)?;
        if !(4096..=LIMIT).contains(&log_size) {
            return Err(FsError::IoError);
        }
        // No restart-page interpreter. Refuse even a populated clean journal.
        let mut remaining = log_size;
        for (start, count) in runs {
            for block in start..start + count {
                if remaining == 0 {
                    break;
                }
                fs.device.read_block(block, &mut b)?;
                let n = remaining.min(512);
                if b[..n].iter().any(|&v| v != 0xff) {
                    return Err(FsError::IoError);
                }
                remaining -= n;
            }
        }
        for id in 0..size / record_size {
            let record = fs.record(id)?;
            if u16at(&record, 22) & 1 == 0 {
                continue;
            }
            if u64at(&record, 32) != 0 {
                return Err(FsError::IoError);
            }
            for a in attributes(&record)? {
                if u32at(a, 0) != 0x30 {
                    continue;
                }
                let v = resident(a)?;
                if v.len() < 66 {
                    return Err(FsError::IoError);
                }
                let raw = v.get(66..66 + v[64] as usize * 2).ok_or(FsError::IoError)?;
                let chars: Vec<_> = raw.chunks_exact(2).map(|p| u16at(p, 0)).collect();
                let text = String::from_utf16(&chars).map_err(|_| FsError::IoError)?;
                let parent = u64at(v, 0);
                if parent & 0xffff_ffff_ffff == ROOT as u64
                    && text.eq_ignore_ascii_case("hiberfil.sys")
                {
                    return Err(FsError::PermissionDenied);
                }
                if id >= 16 && id != ROOT {
                    fs.names.push(Name { parent, id, text });
                }
            }
        }
        Ok(fs)
    }

    fn record(&mut self, id: usize) -> Result<Vec<u8>> {
        let count = self.record_size / 512;
        if id >= MAX_RECORDS || (id + 1) * count > self.sectors - self.mft {
            return Err(FsError::IoError);
        }
        let mut r = vec![0; self.record_size];
        for (i, p) in r.as_chunks_mut::<512>().0.iter_mut().enumerate() {
            self.device.read_block(self.mft + id * count + i, p)?;
        }
        if &r[..4] != b"FILE" || u16at(&r, 6) as usize != count + 1 {
            return Err(FsError::IoError);
        }
        let usa = u16at(&r, 4) as usize;
        if usa < 40 || usa + (count + 1) * 2 > u16at(&r, 20) as usize || usa + (count + 1) * 2 > 510
        {
            return Err(FsError::IoError);
        }
        for i in 1..=count {
            let off = i * 512 - 2;
            if u16at(&r, off) != u16at(&r, usa) {
                return Err(FsError::IoError);
            }
            r.copy_within(usa + i * 2..usa + i * 2 + 2, off);
        }
        Ok(r)
    }

    fn runs(&self, a: &[u8]) -> Result<(usize, Vec<(usize, usize)>)> {
        if a[8] != 1
            || a.len() < 64
            || u16at(a, 12) != 0
            || u64at(a, 16) != 0
            || u64at(a, 48) != u64at(a, 56)
            || u64at(a, 48) > u64at(a, 40)
        {
            return Err(FsError::IoError);
        }
        let off = u16at(a, 32) as usize;
        if off < 64 {
            return Err(FsError::IoError);
        }
        let mut tail = a.get(off..).ok_or(FsError::IoError)?;
        let mut runs = Vec::new();
        let mut lcn = 0i64;
        let mut total = 0usize;
        while let Some((&h, rest)) = tail.split_first() {
            if h == 0 {
                if total as u64 * 512 != u64at(a, 40)
                    || total / self.cluster == 0
                    || (total / self.cluster - 1) as u64 != u64at(a, 24)
                {
                    return Err(FsError::IoError);
                }
                return Ok((u64at(a, 48) as usize, runs));
            }
            let n = (h & 15) as usize;
            let d = (h >> 4) as usize;
            if !(1..=8).contains(&n) || !(1..=8).contains(&d) || n + d > rest.len() {
                return Err(FsError::IoError);
            }
            let mut len = [0; 8];
            len[..n].copy_from_slice(&rest[..n]);
            let mut delta = [if rest[n + d - 1] & 128 != 0 { 255 } else { 0 }; 8];
            delta[..d].copy_from_slice(&rest[n..n + d]);
            lcn = lcn
                .checked_add(i64::from_le_bytes(delta))
                .ok_or(FsError::IoError)?;
            let start = usize::try_from(lcn)
                .ok()
                .and_then(|v| v.checked_mul(self.cluster))
                .ok_or(FsError::IoError)?;
            let count = (u64::from_le_bytes(len) as usize)
                .checked_mul(self.cluster)
                .ok_or(FsError::IoError)?;
            if count == 0 || start.checked_add(count).is_none_or(|v| v > self.sectors) {
                return Err(FsError::IoError);
            }
            total = total
                .checked_add(count)
                .filter(|v| *v <= self.sectors)
                .ok_or(FsError::IoError)?;
            runs.push((start, count));
            tail = &rest[n + d..];
        }
        Err(FsError::IoError)
    }

    pub fn open(&mut self, path: &str) -> Result<NtfsFile> {
        let mut id = ROOT;
        for part in path.trim_matches('/').split('/').filter(|p| !p.is_empty()) {
            if matches!(part, "." | "..") {
                return Err(FsError::InvalidPath);
            }
            let parent = self.record(id)?;
            if u16at(&parent, 22) & 3 != 3 {
                return Err(FsError::InvalidPath);
            }
            let reference = (u64::from(u16at(&parent, 16)) << 48) | id as u64;
            id = self
                .names
                .iter()
                .find(|n| n.parent == reference && n.text.eq_ignore_ascii_case(part))
                .ok_or(FsError::FileNotFound)?
                .id;
        }
        let record = self.record(id)?;
        let is_directory = u16at(&record, 22) & 2 != 0;
        let attrs = attributes(&record)?;
        let size = if is_directory {
            0
        } else {
            let a = unnamed(&attrs, 0x80)?;
            if a[8] == 0 {
                resident(a)?.len()
            } else {
                self.runs(a)?.0
            }
        };
        Ok(NtfsFile {
            reference: id as u64,
            name: String::from(path.rsplit('/').next().unwrap_or("")),
            size: size as u64,
            is_directory,
        })
    }

    pub(crate) fn list_names(&mut self, path: &str) -> Result<Vec<(String, bool)>> {
        let dir = self.open(path)?;
        if !dir.is_directory {
            return Err(FsError::InvalidPath);
        }
        let r = self.record(dir.reference as usize)?;
        let reference = (u64::from(u16at(&r, 16)) << 48) | dir.reference;
        let children: Vec<_> = self
            .names
            .iter()
            .filter(|n| n.parent == reference)
            .map(|n| (n.text.clone(), n.id))
            .collect();
        children
            .into_iter()
            .map(|(name, id)| Ok((name, u16at(&self.record(id)?, 22) & 2 != 0)))
            .collect()
    }
    pub fn read_file(&mut self, file: &NtfsFile) -> Result<Vec<u8>> {
        if file.reference < 16 || file.is_directory {
            return Err(FsError::PermissionDenied);
        }
        let r = self.record(file.reference as usize)?;
        let attrs = attributes(&r)?;
        let a = unnamed(&attrs, 0x80)?;
        if a[8] == 0 {
            return Ok(resident(a)?.to_vec());
        }
        let (size, runs) = self.runs(a)?;
        if size > LIMIT {
            return Err(FsError::IoError);
        }
        let mut bytes = Vec::with_capacity(size);
        for (start, count) in runs {
            for block in start..start + count {
                if bytes.len() == size {
                    return Ok(bytes);
                }
                let mut b = [0; 512];
                self.device.read_block(block, &mut b)?;
                bytes.extend_from_slice(&b[..512.min(size - bytes.len())]);
            }
        }
        Ok(bytes)
    }
}
