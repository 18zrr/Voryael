//! Sector I/O, native ext4 volumes, VFS and external filesystem adapters.

#![no_std]

#[cfg(test)]
extern crate std;

#[macro_use]
extern crate alloc;

pub mod ext4;
pub mod fat32;
pub mod live;
pub mod ntfs;
pub mod partition;
pub mod vfs;

pub const BLOCK_SIZE: usize = 512;

/// Minimal block-device interface used by the filesystem.
pub trait BlockDevice {
    fn read_block(&mut self, block: usize, buffer: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError>;
    /// Exact contiguous read. Reject an invalid range before issuing I/O.
    /// Controllers with scatter/gather may complete several sectors at once.
    fn read_blocks(&mut self, first: usize, out: &mut [[u8; BLOCK_SIZE]]) -> Result<(), FsError> {
        if first
            .checked_add(out.len())
            .is_none_or(|end| end > self.block_count())
        {
            return Err(FsError::InvalidBlockNumber);
        }
        for (i, sector) in out.iter_mut().enumerate() {
            self.read_block(first + i, sector)?;
        }
        Ok(())
    }
    fn write_block(&mut self, block: usize, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError>;
    /// Ordered contiguous write, with the same durability boundary as
    /// write_block. A failed transfer must never be resubmitted implicitly.
    fn write_blocks(&mut self, first: usize, data: &[[u8; BLOCK_SIZE]]) -> Result<(), FsError> {
        if first
            .checked_add(data.len())
            .is_none_or(|end| end > self.block_count())
        {
            return Err(FsError::InvalidBlockNumber);
        }
        for (i, sector) in data.iter().enumerate() {
            self.write_block(first + i, sector)?;
        }
        Ok(())
    }
    fn block_count(&self) -> usize;
    /// Removable media must report loss of this specific attachment, even
    /// when a replacement is already online at the same port.
    fn is_present(&self) -> bool {
        true
    }
    /// Make preceding writes durable. Write-through devices need no barrier.
    fn sync(&mut self) -> Result<(), FsError> {
        Ok(())
    }
}

/// IEEE CRC-32 for GPT and the provisioned FAT32 redo area.
pub(crate) fn crc_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    crc
}

/// Filesystem error types
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FsError {
    InvalidPath,
    FileNotFound,
    DirectoryNotEmpty,
    DiskFull,
    PermissionDenied,
    InvalidBlockNumber,
    IoError,
    InvalidMagicNumber,
}

impl core::error::Error for FsError {}

impl core::fmt::Display for FsError {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        match self {
            FsError::InvalidPath => write!(f, "Invalid path"),
            FsError::FileNotFound => write!(f, "File not found"),
            FsError::DirectoryNotEmpty => write!(f, "Directory not empty"),
            FsError::DiskFull => write!(f, "Disk full"),
            FsError::PermissionDenied => write!(f, "Permission denied"),
            FsError::InvalidBlockNumber => write!(f, "Invalid block number"),
            FsError::IoError => write!(f, "I/O error"),
            FsError::InvalidMagicNumber => write!(f, "Invalid filesystem magic number"),
        }
    }
}
