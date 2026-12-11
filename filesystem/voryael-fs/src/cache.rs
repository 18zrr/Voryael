//! Small direct-mapped, write-through sector cache. A failed
//! write or flush invalidates cached data; no dirty state is hidden from the journal.
use crate::{disk::BlockDevice, FsError, BLOCK_SIZE};
use alloc::vec::Vec;

pub struct Cached<B> {
    device: B,
    lines: Vec<(usize, [u8; BLOCK_SIZE])>,
}

impl<B: BlockDevice> Cached<B> {
    pub fn new(device: B) -> Self {
        Self {
            device,
            lines: vec![(usize::MAX, [0; BLOCK_SIZE]); 16],
        }
    }
    fn invalidate(&mut self) {
        for line in &mut self.lines {
            line.0 = usize::MAX;
        }
    }
}

impl<B: BlockDevice> BlockDevice for Cached<B> {
    fn block_count(&self) -> usize {
        self.device.block_count()
    }
    fn read_block(&mut self, n: usize, out: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError> {
        if n >= self.block_count() {
            return Err(FsError::InvalidBlockNumber);
        }
        let slot = n % self.lines.len();
        if self.lines[slot].0 != n {
            self.device.read_block(n, out)?;
            self.lines[slot] = (n, *out);
        } else {
            *out = self.lines[slot].1;
        }
        Ok(())
    }
    fn write_block(&mut self, n: usize, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
        if n >= self.block_count() {
            return Err(FsError::InvalidBlockNumber);
        }
        if let Err(e) = self.device.write_block(n, data) {
            self.invalidate();
            return Err(e);
        }
        let slot = n % self.lines.len();
        self.lines[slot] = (n, *data);
        Ok(())
    }
    fn sync(&mut self) -> Result<(), FsError> {
        let result = self.device.sync();
        if result.is_err() {
            self.invalidate();
        }
        result
    }
}
