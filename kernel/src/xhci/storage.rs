//! USB bulk-only transport. Only the selected Live profile and installer
//! preference record have bounded write paths. Optical media stay read-only.
mod live;
use super::{log_error, Host, Result, IOC};
pub(crate) use live::live_volume;
use voryael_storage::{BlockDevice, FsError, BLOCK_SIZE};

/// Expose one read-only BOT LUN to block readers regardless of optical vs
/// disk sector size. A borrow ends before another slot or transfer can run.
struct Media<'a> {
    host: &'a mut Host,
    slot: usize,
    ratio: usize,
    count: usize,
}
impl BlockDevice for Media<'_> {
    fn block_count(&self) -> usize {
        self.count
    }
    fn read_block(
        &mut self,
        block: usize,
        out: &mut [u8; BLOCK_SIZE],
    ) -> core::result::Result<(), FsError> {
        if block >= self.count {
            return Err(FsError::InvalidBlockNumber);
        }
        let data = self
            .host
            .media_sector(self.slot, (block / self.ratio) as u64)
            .map_err(|_| FsError::IoError)?;
        let off = (block % self.ratio) * BLOCK_SIZE;
        out.copy_from_slice(&data[off..off + BLOCK_SIZE]);
        Ok(())
    }
    fn write_block(&mut self, _: usize, _: &[u8; BLOCK_SIZE]) -> core::result::Result<(), FsError> {
        Err(FsError::PermissionDenied)
    }
}

impl Host {
    fn bulk(&mut self, s: usize, input: bool, offset: usize, len: usize) -> Result<usize> {
        let d = self.devices[s].as_mut().unwrap();
        let i = usize::from(!input);
        let ep = d.interface.eps[i].id;
        if offset.checked_add(len).is_none_or(|end| end > 4096) {
            return Err("bulk buffer bounds");
        }
        let trb = d.pipes[i].push(d.buf.addr() + offset as u64, len as u32, 1 << 10 | IOC | 4);
        self.b.put(self.db + s * 4, ep.into());
        let e = self.completion(32, trb, s, ep)?;
        len.checked_sub((e.status & 0xff_ffff) as usize)
            .ok_or("invalid bulk residual")
    }

    fn scsi_read(&mut self, s: usize, cdb: &[u8], len: usize) -> Result<()> {
        self.scsi(s, cdb, len, true)
    }

    fn scsi(&mut self, s: usize, cdb: &[u8], len: usize, input: bool) -> Result<()> {
        if !self.connected() {
            return Err("xHCI offline");
        }
        let port = self.devices[s].as_ref().ok_or("USB device removed")?.port;
        if !self.root_active(port) {
            return Err("USB storage port changed");
        }
        self.check_parent(s)?;
        const CB: usize = 4032;
        if cdb.len() > 16 || len > CB {
            return Err("SCSI request too large");
        }
        let d = self.devices[s].as_mut().unwrap();
        d.tag = d.tag.wrapping_add(1);
        let tag = d.tag;
        let mut cbw = [0u8; 31];
        cbw[..4].copy_from_slice(b"USBC");
        cbw[4..8].copy_from_slice(&tag.to_le_bytes());
        cbw[8..12].copy_from_slice(&(len as u32).to_le_bytes());
        cbw[12] = if input { 128 } else { 0 };
        cbw[14] = cdb.len() as u8;
        cbw[15..15 + cdb.len()].copy_from_slice(cdb);
        unsafe {
            d.buf
                .ptr()
                .add(CB)
                .copy_from_nonoverlapping(cbw.as_ptr(), 31);
        }
        if self.bulk(s, false, CB, 31)? != 31 {
            return Err("short command wrapper");
        }
        let actual = if len == 0 {
            0
        } else {
            self.bulk(s, input, 0, len)?
        };
        if self.bulk(s, true, CB, 13)? != 13 {
            return Err("short status wrapper");
        }
        let d = self.devices[s].as_ref().unwrap();
        if d.buf.get(CB / 4) != u32::from_le_bytes(*b"USBS") || d.buf.get(CB / 4 + 1) != tag {
            return Err("invalid mass-storage status");
        }
        match unsafe { *d.buf.ptr().add(CB + 12) } {
            0 => {}
            1 => return Err("SCSI check condition"),
            _ => return Err("bulk-only transport phase error"),
        }
        if actual != len || d.buf.get(CB / 4 + 2) != 0 {
            return Err("short SCSI read");
        }
        Ok(())
    }
    fn media_sector(&mut self, s: usize, lba: u64) -> Result<&[u8]> {
        let d = self.devices[s].as_ref().unwrap();
        let len = d.sector;
        if lba >= d.blocks || lba > u64::from(u32::MAX) {
            return Err("media sector out of range");
        }
        let mut cdb = [0; 10];
        cdb[0] = 0x28;
        cdb[2..6].copy_from_slice(&(lba as u32).to_be_bytes());
        cdb[8] = 1;
        self.scsi_read(s, &cdb, len)?;
        Ok(
            unsafe {
                core::slice::from_raw_parts(self.devices[s].as_ref().unwrap().buf.ptr(), len)
            },
        )
    }
    pub(super) fn probe_media(&mut self, s: usize) -> Result<()> {
        let mut cap = [0; 10];
        cap[0] = 0x25;
        // A newly inserted LUN can have unit attention. Consume sense and
        // retry only a successfully transported, failed READ CAPACITY.
        if let Err(e) = self.scsi_read(s, &cap, 8) {
            if e != "SCSI check condition" {
                return Err(e);
            }
            self.scsi_read(s, &[3, 0, 0, 0, 18, 0], 18)?;
            self.scsi_read(s, &cap, 8)?;
        }
        let d = self.devices[s].as_mut().unwrap();
        let last = d.buf.get(0).swap_bytes();
        let sector = d.buf.get(1).swap_bytes() as usize;
        if last == u32::MAX || !matches!(sector, 512 | 2048) {
            return Err("unsupported USB sector format");
        }
        d.blocks = u64::from(last) + 1;
        d.sector = sector;
        log_error("read-only USB storage ready");
        let ratio = sector / BLOCK_SIZE;
        let count = d.blocks as usize * ratio;
        let iso = installer_iso(&mut Media {
            host: self,
            slot: s,
            ratio,
            count,
        })?;
        self.devices[s].as_mut().unwrap().iso = iso;
        if iso {
            log_error("installer media: ISO9660 KERNEL.BIN ELF read");
        }
        Ok(())
    }
}

/// Only installer-issued preference records on a separately provisioned,
/// explicitly named LUN. No caller-supplied LBA or arbitrary log strings.
#[cfg(feature = "installer-media")]
pub(crate) fn preferences(id: &[u8], save: Option<(u8, u8)>) -> Result<(u8, u8)> {
    if id.len() != 16 || !id.iter().all(u8::is_ascii_hexdigit) {
        return Err("Invalid USB profile ID");
    }
    let mut guard = super::HOST.lock();
    let host = guard
        .as_mut()
        .filter(|h| h.engine.live())
        .ok_or("No xHCI controller")?;
    let mut selected = None;
    for slot in 1..host.devices.len() {
        if !host.devices[slot]
            .as_ref()
            .is_some_and(|d| d.sector == 512 && d.blocks == 2048 && !d.iso)
        {
            continue;
        }
        let header = host.media_sector(slot, 0)?;
        if &header[..8] == b"VSETUSB1"
            && &header[8..24] == id
            && header[24..].iter().all(|v| *v == 0)
        {
            if selected.replace(slot).is_some() {
                return Err("Duplicate USB profile ID");
            }
        }
    }
    let slot = selected.ok_or("Named USB profile not found")?;
    if let Some((layout, event)) = save {
        if layout > 3 || event > 2 {
            return Err("Unsupported preference");
        }
        // MODE SENSE(6): refuse an unknown or write-protected LUN.
        host.scsi_read(slot, &[0x1a, 0, 0x3f, 0, 4, 0], 4)?;
        let dev = host.devices[slot].as_ref().unwrap();
        if unsafe { *dev.buf.ptr().add(2) } & 0x80 != 0 {
            return Err("USB profile is read-only");
        }
        let mut record = [0; 512];
        record[..8].copy_from_slice(b"VPREF001");
        record[8..12].copy_from_slice(&[layout, event, !layout, !event]);
        unsafe {
            dev.buf.ptr().copy_from_nonoverlapping(record.as_ptr(), 512);
        }
        host.scsi(slot, &[0x2a, 0, 0, 0, 0, 1, 0, 0, 1, 0], 512, false)?;
        host.scsi(slot, &[0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0], 0, false)?;
        if host.media_sector(slot, 1)? != record {
            return Err("USB preference readback failed");
        }
    }
    let data = host.media_sector(slot, 1)?;
    if &data[..8] != b"VPREF001"
        || data[8] > 3
        || data[9] > 2
        || data[10] != !data[8]
        || data[11] != !data[9]
        || data[12..].iter().any(|v| *v != 0)
    {
        return Err("No valid preferences");
    }
    Ok((data[8], data[9]))
}

fn installer_iso(disk: &mut impl BlockDevice) -> Result<bool> {
    let mut pvd = [0; BLOCK_SIZE];
    disk.read_block(16 * 4, &mut pvd)
        .map_err(|_| "USB media read failed")?;
    if &pvd[..7] != b"\x01CD001\x01" || pvd[128..130] != 2048u16.to_le_bytes() {
        return Ok(false);
    }
    let root = u32::from_le_bytes(pvd[158..162].try_into().unwrap());
    let size = u32::from_le_bytes(pvd[166..170].try_into().unwrap());
    if size > 65536 {
        return Err("ISO root directory too large");
    }
    let mut directory = [0; 2048];
    for i in 0..size.div_ceil(2048) {
        for (j, chunk) in directory
            .as_chunks_mut::<BLOCK_SIZE>()
            .0
            .iter_mut()
            .enumerate()
        {
            let lba = (root as usize + i as usize) * 4 + j;
            disk.read_block(lba, chunk)
                .map_err(|_| "ISO directory read failed")?;
        }
        let mut data = &directory[..];
        while data.first().is_some_and(|len| *len != 0) {
            let n = usize::from(data[0]);
            let rec = data
                .get(..n)
                .filter(|r| r.len() >= 34)
                .ok_or("invalid ISO directory")?;
            let name = rec
                .get(33..33 + usize::from(rec[32]))
                .ok_or("invalid ISO name")?;
            if name.eq_ignore_ascii_case(b"KERNEL.BIN;1") && rec[25] & 2 == 0 {
                let lba = u32::from_le_bytes(rec[2..6].try_into().unwrap()) as usize * 4;
                disk.read_block(lba, &mut pvd)
                    .map_err(|_| "ISO kernel read failed")?;
                return Ok(pvd.starts_with(b"\x7fELF"));
            }
            data = &data[n..];
        }
    }
    Ok(false)
}

/// Read a single, explicitly selected type of update medium. No USB writes.
#[cfg(feature = "installed-system")]
pub(crate) fn update_bundle(system: bool) -> Result<alloc::vec::Vec<u8>> {
    let (blocks, magic, limit) = if system {
        (
            (voryael_update::MAX_SYSTEM / 512 + 1) as u64,
            b"VUPSYS01",
            voryael_update::MAX_SYSTEM,
        )
    } else {
        (1024, b"VUPKUSB1", voryael_update::MAX_PACK)
    };
    let mut guard = super::HOST.lock();
    let host = guard
        .as_mut()
        .filter(|h| h.engine.live())
        .ok_or("No xHCI controller")?;
    let mut found = None;
    for slot in 1..host.devices.len() {
        let Some(device) = host.devices[slot]
            .as_ref()
            .filter(|d| d.sector == 512 && (d.blocks == blocks || (system && d.blocks == 32768)))
        else {
            continue;
        };
        let available = (device.blocks as usize - 1) * 512;
        let header = host.media_sector(slot, 0)?;
        if &header[..8] != magic {
            continue;
        }
        let len = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
        if !(1..=limit.min(available)).contains(&len) {
            return Err("Invalid USB bundle size");
        }
        if found.replace((slot, len)).is_some() {
            return Err("Multiple update media");
        }
    }
    let (slot, len) = found.ok_or("No matching update USB media")?;
    let mut bytes = alloc::vec::Vec::new();
    bytes
        .try_reserve_exact(len)
        .map_err(|_| "Not enough memory to verify this bundle")?;
    for lba in 1..=len.div_ceil(512) {
        let n = (len - bytes.len()).min(512);
        bytes.extend_from_slice(&host.media_sector(slot, lba as u64)?[..n]);
    }
    Ok(bytes)
}
