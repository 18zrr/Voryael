//! Simple write-ahead journal for Voryael FS.
//!
//! A transaction records the full contents of every block it will modify,
//! writes them to a reserved journal area, marks the transaction committed,
//! then applies them. If a crash occurs before commit the transaction is
//! ignored; if it occurs after commit, `replay()` finishes it on mount.

use alloc::vec::Vec;

use crate::disk::BlockDevice;
use crate::{FsError, BLOCK_SIZE};

pub const JOURNAL_BLOCKS: usize = 32;

const JOURNAL_MAGIC: u32 = 0x5A4A_524E; // "ZJRN"
const HEADER_BLOCK: usize = 0;
const CRC_TAG: &[u8; 4] = b"CRC1";

// IEEE CRC-32 over the header (checksum slot zeroed) and all payloads in
// order. Keep the old additive field for legacy v5 readers and rollback.
pub(crate) fn crc_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    crc
}

fn checksum(header: &[u8; BLOCK_SIZE], records: &[(u32, [u8; BLOCK_SIZE])]) -> u32 {
    let crc = crc_update(u32::MAX, header);
    !records.iter().fold(crc, |value, (_, data)| crc_update(value, data))
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct JournalHeader {
    magic: u32,
    transaction_id: u64,
    committed: u64,
    record_count: u32,
    checksum: u32,
}

/// Pending block writes for one transaction.
pub struct Journal {
    records: Vec<(u32, [u8; BLOCK_SIZE])>,
}

impl Journal {
    pub fn new() -> Self {
        Journal { records: Vec::new() }
    }

    pub(crate) fn discard(&mut self) {
        self.records.clear();
    }

    /// Stage a block's new contents.
    pub fn stage(&mut self, block: u32, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
        if let Some(record) = self.records.iter_mut().find(|(number, _)| *number == block) {
            record.1.copy_from_slice(data);
        } else {
            if self.records.len() >= JOURNAL_BLOCKS - 1 { return Err(FsError::DiskFull); }
            self.records.push((block, *data));
        }
        Ok(())
    }

    /// Write the journal, mark it committed, apply the changes, then clear it.
    pub fn commit<B: BlockDevice>(
        &mut self,
        device: &mut B,
        start: usize,
        transaction_id: u64,
    ) -> Result<(), FsError> {
        if self.records.is_empty() {
            return Ok(());
        }

        if start.checked_add(JOURNAL_BLOCKS).is_none_or(|end| end > device.block_count())
            || self.records.iter().any(|(n, _)| *n as usize >= start) {
            return Err(FsError::InvalidBlockNumber);
        }
        let legacy_sum = self.records.iter().fold(0u32, |sum, (number, data)| {
            sum.wrapping_add(*number).wrapping_add(data[0] as u32)
        });

        // Phase 1: write record data and the block-number table in the header.
        let mut header_block = [0u8; BLOCK_SIZE];
        for (index, (number, data)) in self.records.iter().enumerate() {
            device.write_block(start + 1 + index, data)?;
            let offset = 64 + index * 4;
            header_block[offset..offset + 4].copy_from_slice(&number.to_le_bytes());
        }

        // Phase 2: commit marker.
        let header = JournalHeader {
            magic: JOURNAL_MAGIC,
            transaction_id,
            committed: 1,
            record_count: self.records.len() as u32,
            checksum: legacy_sum,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &header as *const _ as *const u8,
                core::mem::size_of::<JournalHeader>(),
            )
        };
        header_block[..bytes.len()].copy_from_slice(bytes);
        header_block[28..32].copy_from_slice(CRC_TAG);
        let crc = checksum(&header_block, &self.records);
        header_block[32..36].copy_from_slice(&crc.to_le_bytes());
        device.sync()?; // file data, tree nodes and journal records before marker
        device.write_block(start + HEADER_BLOCK, &header_block)?;
        device.sync()?;

        // Phase 3: apply to real blocks.
        for (number, data) in &self.records {
            device.write_block(*number as usize, data)?;
        }

        // Phase 4: clear the journal header.
        device.sync()?;
        device.write_block(start + HEADER_BLOCK, &[0u8; BLOCK_SIZE])?;
        device.sync()?;
        self.records.clear();
        Ok(())
    }

    /// Replay a committed transaction left behind by a crash.
    pub fn replay<B: BlockDevice>(device: &mut B, start: usize) -> Result<bool, FsError> {
        let mut header_block = [0u8; BLOCK_SIZE];
        device.read_block(start + HEADER_BLOCK, &mut header_block)?;
        let header: JournalHeader = unsafe {
            core::ptr::read_unaligned(header_block.as_ptr() as *const JournalHeader)
        };
        if header_block.iter().all(|&b| b == 0) {
            return Ok(false);
        }
        if header.magic != JOURNAL_MAGIC || header.committed != 1
            || start.checked_add(JOURNAL_BLOCKS).is_none_or(|end| end > device.block_count()) {
            return Err(FsError::IoError);
        }
        let count = header.record_count as usize;
        if count == 0 || count >= JOURNAL_BLOCKS { return Err(FsError::IoError); }

        let numbers_offset = 64;
        let mut records = Vec::with_capacity(count);
        let mut legacy_sum = 0u32;
        for index in 0..count {
            let offset = numbers_offset + index * 4;
            let number = u32::from_le_bytes([
                header_block[offset], header_block[offset + 1],
                header_block[offset + 2], header_block[offset + 3],
            ]);
            let mut data = [0u8; BLOCK_SIZE];
            if number as usize >= start || records.iter().any(|(n, _)| *n == number) { return Err(FsError::IoError); }
            device.read_block(start + 1 + index, &mut data)?;
            legacy_sum = legacy_sum.wrapping_add(number).wrapping_add(data[0] as u32);
            records.push((number, data));
        }
        if legacy_sum != header.checksum { return Err(FsError::IoError); }
        if &header_block[28..32] == CRC_TAG {
            let expected = u32::from_le_bytes(header_block[32..36].try_into().unwrap());
            header_block[32..36].fill(0);
            if checksum(&header_block, &records) != expected { return Err(FsError::IoError); }
        } else if header_block[28..64].iter().any(|&b| b != 0) {
            return Err(FsError::IoError);
        }
        for (number, data) in records {
            device.write_block(number as usize, &data)?;
        }
        device.sync()?;
        device.write_block(start + HEADER_BLOCK, &[0u8; BLOCK_SIZE])?;
        device.sync()?;
        Ok(true)
    }
}
