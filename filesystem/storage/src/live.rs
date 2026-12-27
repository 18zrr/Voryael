//! Explicitly provisioned Live volumes. No partition auto-discovery.
//! The marker is outside ext4 and is written last, after clean unmount.
use crate::{
    crc_update,
    ext4::{DurableDevice, PrivateProfile},
    BlockDevice, FsError, BLOCK_SIZE,
};
use alloc::{boxed::Box, vec::Vec};

pub const START: usize = 4096;
pub const SECTORS: usize = 32768;
pub const MARKER: usize = START - 1;

// Zero pages stay sparse. Live, Try and the standalone program harnesses
// can use a real profile without any controller or physical write path.
struct Ram(Vec<Option<Box<[[u8; BLOCK_SIZE]; 8]>>>);

impl BlockDevice for Ram {
    fn block_count(&self) -> usize {
        SECTORS
    }
    fn read_block(&mut self, n: usize, out: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError> {
        let page = self.0.get(n / 8).ok_or(FsError::InvalidBlockNumber)?;
        *out = page.as_ref().map_or([0; BLOCK_SIZE], |page| page[n % 8]);
        Ok(())
    }
    fn write_block(&mut self, n: usize, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
        let page = self.0.get_mut(n / 8).ok_or(FsError::InvalidBlockNumber)?;
        if page.is_none() && *data != [0; BLOCK_SIZE] {
            let mut blocks = Vec::new();
            blocks.try_reserve_exact(8).map_err(|_| FsError::DiskFull)?;
            blocks.resize(8, [0; BLOCK_SIZE]);
            *page = Some(blocks.into_boxed_slice().try_into().map_err(|_| FsError::IoError)?);
        }
        if let Some(page) = page {
            page[n % 8] = *data;
        }
        Ok(())
    }
}
impl DurableDevice for Ram {
    fn barrier(&mut self) -> Result<(), FsError> {
        Ok(())
    }
}

/// A separate volatile ext4 account. Never probes or formats external media.
pub fn temporary(clock: fn() -> i64) -> Result<PrivateProfile, FsError> {
    let mut pages = Vec::new();
    pages.try_reserve_exact(SECTORS / 8).map_err(|_| FsError::DiskFull)?;
    pages.resize_with(SECTORS / 8, || None);
    let device = Ram(pages);
    PrivateProfile::fresh_live(device, *b"Voryael-Live-RAM", clock)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Medium {
    Developer,
    Usb,
}

impl Medium {
    pub fn marker(self, uuid: [u8; 16], capacity: usize) -> Result<[u8; BLOCK_SIZE], FsError> {
        if uuid == [0; 16]
            || !(START + SECTORS..=4096 * 2048).contains(&capacity)
            || capacity % 2048 != 0
        {
            return Err(FsError::InvalidBlockNumber);
        }
        let mut bytes = [0; BLOCK_SIZE];
        bytes[..8].copy_from_slice(match self {
            Self::Developer => b"VDEVEXT4",
            Self::Usb => b"VUSBEXT4",
        });
        bytes[8..24].copy_from_slice(&uuid);
        bytes[24..32].copy_from_slice(&(capacity as u64).to_le_bytes());
        let crc = !crc_update(u32::MAX, &bytes[..32]);
        bytes[32..36].copy_from_slice(&crc.to_le_bytes());
        Ok(bytes)
    }

    pub fn identify(self, bytes: &[u8], capacity: usize) -> Result<[u8; 16], FsError> {
        let uuid = bytes
            .get(8..24)
            .ok_or(FsError::InvalidMagicNumber)?
            .try_into()
            .unwrap();
        if bytes != self.marker(uuid, capacity)? {
            return Err(FsError::InvalidMagicNumber);
        }
        Ok(uuid)
    }
}

#[test]
fn marker_binds_medium_geometry_and_uuid() {
    let usb = Medium::Usb;
    let mut tag = usb.marker([7; 16], 65536).unwrap();
    assert_eq!(usb.identify(&tag, 65536).unwrap(), [7; 16]);
    assert!(Medium::Developer.identify(&tag, 65536).is_err());
    assert!(usb.identify(&tag, 32768).is_err());
    assert!(usb.identify(&tag, 131072).is_err());
    for i in 0..tag.len() {
        tag[i] ^= 1;
        assert!(usb.identify(&tag, 65536).is_err());
        tag[i] ^= 1;
    }
}
