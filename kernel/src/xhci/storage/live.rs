//! A single dedicated, preformatted USB LUN, selected at Live boot only.
use super::super::{Host, HOST};
use voryael_storage::{
    ext4::DurableDevice,
    live::{Medium, MARKER, SECTORS, START},
    BlockDevice, FsError,
};

pub(crate) struct Live(usize);

pub(crate) fn live_volume() -> Result<(Live, [u8; 16]), FsError> {
    let mut guard = HOST.lock();
    let host = guard
        .as_mut()
        .filter(|h| h.engine.live())
        .ok_or(FsError::IoError)?;
    host.settle_hubs().map_err(|_| FsError::IoError)?;
    let mut found = None;
    for slot in 1..host.devices.len() {
        let Some(d) = &host.devices[slot] else {
            continue;
        };
        let capacity = d.blocks as usize;
        if d.iso || d.sector != 512 || capacity < START + SECTORS {
            continue;
        }
        let marker = host
            .media_sector(slot, MARKER as u64)
            .map_err(|_| FsError::IoError)?;
        if !marker.starts_with(b"VUSBEXT4") {
            continue;
        }
        let uuid = Medium::Usb.identify(marker, capacity)?;
        if found.replace((slot, uuid)).is_some() {
            return Err(FsError::InvalidPath);
        }
    }
    let (slot, uuid) = found.ok_or(FsError::FileNotFound)?;
    host.scsi_read(slot, &[0x1a, 0, 0x3f, 0, 4, 0], 4)
        .map_err(|_| FsError::IoError)?;
    let dev = host.devices[slot].as_mut().ok_or(FsError::IoError)?;
    if dev.live_profile || unsafe { *dev.buf.ptr().add(2) } & 0x80 != 0 {
        return Err(FsError::PermissionDenied);
    }
    // Require a working stable-storage command before journal replay.
    flush(host, slot).map_err(|_| FsError::IoError)?;
    host.devices[slot].as_mut().unwrap().live_profile = true;
    Ok((Live(slot), uuid))
}

fn flush(host: &mut Host, slot: usize) -> super::Result<()> {
    host.scsi(slot, &[0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0, false)
}

impl Live {
    fn with(&self, op: impl FnOnce(&mut Host, usize) -> super::Result<()>) -> Result<(), FsError> {
        let mut guard = HOST.lock();
        let host = guard
            .as_mut()
            .filter(|h| h.engine.live())
            .ok_or(FsError::IoError)?;
        // Detach destroys the capability, even if a new device reuses the slot.
        if !host.devices[self.0]
            .as_ref()
            .is_some_and(|d| d.live_profile)
        {
            return Err(FsError::IoError);
        }
        op(host, self.0).map_err(|_| FsError::IoError)
    }
    fn lba(n: usize) -> Result<u32, FsError> {
        if n >= SECTORS {
            return Err(FsError::InvalidBlockNumber);
        }
        Ok((START + n) as u32)
    }
}

impl BlockDevice for Live {
    fn block_count(&self) -> usize {
        SECTORS
    }
    fn is_present(&self) -> bool {
        // Cache hits still need a live capability. A connection change
        // may be pending before the next periodic port scan.
        self.with(|h, slot| {
            let port = h.devices[slot].as_ref().unwrap().port;
            if !h.connected() || !h.root_active(port) {
                return Err("USB storage unavailable");
            }
            h.check_parent(slot)
        })
        .is_ok()
    }
    fn read_block(&mut self, n: usize, out: &mut [u8; 512]) -> Result<(), FsError> {
        let lba = Self::lba(n)?;
        self.with(|h, slot| {
            out.copy_from_slice(h.media_sector(slot, lba.into())?);
            Ok(())
        })
    }
    fn write_block(&mut self, n: usize, data: &[u8; 512]) -> Result<(), FsError> {
        let mut cdb = [0x2a, 0, 0, 0, 0, 0, 0, 0, 1, 0];
        cdb[2..6].copy_from_slice(&Self::lba(n)?.to_be_bytes());
        self.with(|h, slot| {
            let dev = h.devices[slot].as_ref().unwrap();
            unsafe {
                dev.buf.ptr().copy_from_nonoverlapping(data.as_ptr(), 512);
            }
            h.scsi(slot, &cdb, 512, false)
        })
    }
    fn sync(&mut self) -> Result<(), FsError> {
        self.with(flush)
    }
}

impl DurableDevice for Live {
    fn barrier(&mut self) -> Result<(), FsError> {
        self.sync()
    }
}
