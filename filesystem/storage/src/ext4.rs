//! Native ext4 sector adapter. Inspection never grants write authority;
//! mutation additionally requires an explicit stable-storage barrier.
use crate::{BlockDevice, FsError, BLOCK_SIZE};
use alloc::{string::String, sync::Arc, vec::Vec};
use spinning_top::Spinlock;
use voryael_ext4::{
    block_io::BlockDevice as ByteDevice,
    features::{Compat, Incompat, RoCompat},
    Error, Filesystem, Superblock,
};

mod profile;
pub use profile::{PrivateProfile, SystemRoot};

pub(crate) fn describe(sb: &Superblock) -> String {
    use core::fmt::Write;
    let mut uuid = String::new();
    for (n, b) in sb.uuid.iter().enumerate() {
        if matches!(n, 4 | 6 | 8 | 10) {
            uuid.push('-');
        }
        let _ = write!(uuid, "{b:02x}");
    }
    format!(
        "ext4 {:?} UUID {uuid}\n{} blocks x {} bytes, journal inode {}, metadata_csum {}",
        sb.volume_name,
        sb.blocks_count,
        sb.block_size(),
        sb.journal_inode,
        sb.feature_ro_compat & RoCompat::METADATA_CSUM.bits() != 0
    )
}

/// Unlike the `BlockDevice::sync` default, a successful barrier
/// must mean all prior sectors have reached stable storage.
pub trait DurableDevice: BlockDevice + Send {
    fn barrier(&mut self) -> Result<(), FsError>;
    /// True only after checking every byte of the specified sector range.
    fn is_blank(&mut self, range: core::ops::Range<usize>) -> Result<bool, FsError> {
        if range.is_empty() || range.end > self.block_count() {
            return Err(FsError::InvalidBlockNumber);
        }
        let mut sector = [0; 512];
        for n in range {
            self.read_block(n, &mut sector)?;
            if sector != [0; 512] {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

pub struct Sectors<B> {
    disk: Spinlock<B>,
    bytes: u64,
    barrier: Option<fn(&mut B) -> Result<(), FsError>>,
    failed: core::sync::atomic::AtomicBool,
    installation: Option<crate::partition::install::CheckedProfile>,
}

impl<B: BlockDevice> Sectors<B> {
    fn readonly(device: B) -> Result<Self, Error> {
        let bytes = device
            .block_count()
            .checked_mul(BLOCK_SIZE)
            .ok_or(Error::OutOfBounds)?;
        Ok(Self {
            disk: Spinlock::new(device),
            bytes: bytes as u64,
            barrier: None,
            failed: core::sync::atomic::AtomicBool::new(false),
            installation: None,
        })
    }

    fn check(&self, at: u64, len: usize) -> Result<(), Error> {
        if self.failed.load(core::sync::atomic::Ordering::Acquire) {
            return Err(Error::Io("retired sector device"));
        }
        if at
            .checked_add(len as u64)
            .is_none_or(|end| end > self.bytes)
        {
            return Err(Error::OutOfBounds);
        }
        Ok(())
    }
}

impl<B: DurableDevice> Sectors<B> {
    pub fn exclusive(device: B) -> Result<Self, Error> {
        let mut dev = Self::readonly(device)?;
        dev.barrier = Some(B::barrier);
        Ok(dev)
    }
}

impl<B: BlockDevice + Send> ByteDevice for Sectors<B> {
    fn size_bytes(&self) -> u64 {
        self.bytes
    }

    fn read_at(&self, offset: u64, mut out: &mut [u8]) -> Result<(), Error> {
        let mut disk = self.disk.lock();
        self.check(offset, out.len())?;
        let mut pos = usize::try_from(offset).map_err(|_| Error::OutOfBounds)?;
        let mut sector = [0; BLOCK_SIZE];
        while !out.is_empty() {
            if pos % BLOCK_SIZE == 0 && out.len() >= BLOCK_SIZE {
                let (whole, tail) = out.as_chunks_mut::<BLOCK_SIZE>();
                disk.read_blocks(pos / BLOCK_SIZE, whole).map_err(|_| {
                    self.failed
                        .store(true, core::sync::atomic::Ordering::Release);
                    Error::Io("sector read")
                })?;
                pos += whole.len() * BLOCK_SIZE;
                out = tail;
                continue;
            }
            disk.read_block(pos / BLOCK_SIZE, &mut sector)
                .map_err(|_| {
                    self.failed
                        .store(true, core::sync::atomic::Ordering::Release);
                    Error::Io("sector read")
                })?;
            let start = pos % BLOCK_SIZE;
            let count = (BLOCK_SIZE - start).min(out.len());
            out[..count].copy_from_slice(&sector[start..start + count]);
            out = &mut out[count..];
            pos += count;
        }
        Ok(())
    }

    fn is_writable(&self) -> bool {
        self.barrier.is_some()
            && !self.failed.load(core::sync::atomic::Ordering::Acquire)
            && self.disk.lock().is_present()
    }

    fn write_at(&self, offset: u64, bytes: &[u8]) -> Result<(), Error> {
        if self.barrier.is_none() {
            return Err(Error::ReadOnly);
        }
        let mut disk = self.disk.lock();
        self.check(offset, bytes.len())?;
        if offset % BLOCK_SIZE as u64 != 0 || bytes.len() % BLOCK_SIZE != 0 {
            return Err(Error::InvalidArgument("unaligned sector write"));
        }
        let first = offset as usize / BLOCK_SIZE;
        if self
            .installation
            .as_ref()
            .is_some_and(|p| !p.permits(first, first + bytes.len() / BLOCK_SIZE))
        {
            self.failed
                .store(true, core::sync::atomic::Ordering::Release);
            return Err(Error::OutOfBounds);
        }
        disk.write_blocks(first, bytes.as_chunks::<BLOCK_SIZE>().0)
            .map_err(|_| {
                self.failed
                    .store(true, core::sync::atomic::Ordering::Release);
                Error::Io("sector write")
            })
    }

    fn flush(&self) -> Result<(), Error> {
        let Some(barrier) = self.barrier else {
            return Ok(());
        };
        let mut disk = self.disk.lock();
        self.check(0, 0)?;
        barrier(&mut disk).map_err(|_| {
            self.failed
                .store(true, core::sync::atomic::Ordering::Release);
            Error::Io("sector flush")
        })
    }
}

impl From<Error> for FsError {
    fn from(e: Error) -> Self {
        match e {
            Error::BadMagic { .. } => Self::InvalidMagicNumber,
            Error::NotFound => Self::FileNotFound,
            Error::ReadOnly => Self::PermissionDenied,
            Error::DirectoryNotEmpty => Self::DirectoryNotEmpty,
            Error::NoSpaceLeftOnDevice => Self::DiskFull,
            Error::InvalidBlock(_) | Error::OutOfBounds => Self::InvalidBlockNumber,
            Error::InvalidArgument(_)
            | Error::NotADirectory
            | Error::IsADirectory
            | Error::NameTooLong
            | Error::SymlinkLoop
            | Error::AlreadyExists => Self::InvalidPath,
            _ => Self::IoError,
        }
    }
}

pub struct Ext4File {
    pub inode: u32,
    pub name: String,
    pub is_directory: bool,
    pub size: u64,
}

pub struct Ext4<B> {
    fs: Filesystem,
    device: core::marker::PhantomData<B>,
}

impl<B: BlockDevice + Send + 'static> Ext4<B> {
    pub fn mount(device: B) -> Result<Self, FsError> {
        Self::inspect(device).map_err(Into::into)
    }

    /// Retain the detailed refusal reason for storage diagnostics.
    pub fn inspect(device: B) -> Result<Self, Error> {
        let dev = Arc::new(Sectors::readonly(device)?);
        let fs = Filesystem::mount(dev)?;
        let sb = &fs.sb;
        let compat = Compat::HAS_JOURNAL
            | Compat::EXT_ATTR
            | Compat::RESIZE_INODE
            | Compat::DIR_INDEX
            | Compat::SPARSE_SUPER2
            | Compat::ORPHAN_FILE;
        let incompat = Incompat::FILETYPE
            | Incompat::EXTENTS
            | Incompat::BIT64
            | Incompat::FLEX_BG
            | Incompat::CSUM_SEED;
        let ro = RoCompat::SPARSE_SUPER
            | RoCompat::LARGE_FILE
            | RoCompat::HUGE_FILE
            | RoCompat::GDT_CSUM
            | RoCompat::DIR_NLINK
            | RoCompat::EXTRA_ISIZE
            | RoCompat::METADATA_CSUM;
        if sb.feature_compat & !compat.bits() != 0
            || sb.feature_incompat & !incompat.bits() != 0
            || sb.feature_ro_compat & !ro.bits() != 0
            || sb.feature_incompat & Incompat::EXTENTS.bits() == 0
            || !matches!(sb.journal_inode, 0 | 8)
            || (sb.feature_compat & Compat::HAS_JOURNAL.bits() != 0) != (sb.journal_inode == 8)
            || sb.raw[0xe4..0xe8] != [0; 4]
            || (fs.csum.enabled && sb.raw[0x175] != 1)
        {
            return Err(Error::Unsupported(
                "ext4 features outside inspection profile",
            ));
        }
        if !fs.stat_ino(2u32)?.is_dir() {
            return Err(Error::Corrupt("invalid ext4 root"));
        }
        Ok(Self {
            fs,
            device: core::marker::PhantomData,
        })
    }

    pub fn superblock(&self) -> &Superblock {
        &self.fs.sb
    }

    pub(crate) fn reclaim_clean(&self) -> usize {
        self.fs.reclaim_clean()
    }

    /// Keep diagnostic heap use bounded on untrusted external media.
    pub(crate) fn check(&self) -> Result<String, FsError> {
        if self.fs.sb.blocks_count > 32768 || self.fs.sb.inodes_count > 8192 {
            return Err(FsError::InvalidBlockNumber);
        }
        let report = voryael_ext4::verify::verify(&self.fs)?;
        let audit = self.fs.audit(8192, 8192)?;
        Ok(format!(
            "ext4 read-only: {}; {} namespace anomalies",
            report.summary(),
            audit.anomalies_count
        ))
    }

    pub fn metadata(&self, id: u32) -> Result<voryael_ext4::inode::Inode, FsError> {
        Ok(self.fs.stat_ino(id)?)
    }

    fn entry(&self, inode: u32, name: String) -> Result<Ext4File, FsError> {
        let attr = self.fs.stat_ino(inode)?;
        Ok(Ext4File {
            inode,
            name,
            size: attr.size,
            is_directory: attr.is_dir(),
        })
    }

    pub(crate) fn read_dir(&self, inode: u32) -> Result<Vec<Ext4File>, FsError> {
        if self.fs.stat_ino(inode)?.size > 1024 * 1024 {
            return Err(FsError::IoError);
        }
        self.fs
            .read_dir_ino(inode)?
            .into_iter()
            .filter(|e| !matches!(e.name.as_slice(), b"." | b".."))
            .map(|e| {
                let name = String::from_utf8(e.name).map_err(|_| FsError::InvalidPath)?;
                if name.is_empty() || name.contains(['/', '\0']) {
                    return Err(FsError::InvalidPath);
                }
                self.entry(e.inode, name)
            })
            .collect()
    }

    pub fn resolve(&self, path: &str) -> Result<u32, FsError> {
        if path.len() > 1024 || path.contains('\0') || path.contains("//") {
            return Err(FsError::InvalidPath);
        }
        let mut id = 2u32;
        for component in path.split('/').filter(|p| !p.is_empty()) {
            if matches!(component, "." | "..") || component.len() > 255 {
                return Err(FsError::InvalidPath);
            }
            // External paths never follow symlinks across a mount boundary.
            if self.fs.stat_ino(id)?.size > 1024 * 1024 {
                return Err(FsError::IoError);
            }
            id = self.fs.lookup_at(id, component.as_bytes())?;
        }
        Ok(id)
    }

    pub fn open(&self, path: &str) -> Result<Ext4File, FsError> {
        self.entry(
            self.resolve(path)?,
            String::from(path.trim_matches('/').rsplit('/').next().unwrap_or("")),
        )
    }

    pub fn read_range(&self, inode: u32, offset: u64, length: usize) -> Result<Vec<u8>, FsError> {
        let attr = self.fs.stat_ino(inode)?;
        if !attr.is_file() || length > 8 * 1024 * 1024 {
            return Err(FsError::InvalidPath);
        }
        let mut bytes = vec![0; attr.size.saturating_sub(offset).min(length as u64) as usize];
        let count = self.fs.read_ino(inode, offset, &mut bytes)?;
        bytes.truncate(count);
        Ok(bytes)
    }

    pub fn read_file(&self, file: &Ext4File) -> Result<Vec<u8>, FsError> {
        let size =
            usize::try_from(self.fs.stat_ino(file.inode)?.size).map_err(|_| FsError::IoError)?;
        self.read_range(file.inode, 0, size)
    }
}

#[cfg(test)]
mod tests;
