//! Privileged, offline deployment. The controller supplies an identity and
//! choices, never sector offsets, content, mount paths or filesystem handles.
use super::{account_layout, block, profile_uuid, publish, Record, Result, PENDING};
use alloc::{format, string::String, vec::Vec};
use voryael_fs::partition::install::{Payload, TEMPLATE};
use voryael_update::hash;

const RECEIPT: u32 = 4032;
const ROUTE: &[u8] = b"disk=ata                ";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Phase {
    Media,
    Retry,
    Scan,
    Copy,
    Verify,
    First,
    Second,
    Publish,
}
impl Phase {
    pub fn cancellable(self) -> bool {
        matches!(self, Self::Retry | Self::Scan | Self::Copy | Self::Verify)
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct Target {
    pub sectors: usize,
    pub model: String,
    pub serial: String,
    pub route: String,
}

impl Target {
    fn identify(route: &str) -> Option<Self> {
        let (sectors, model, serial, route) = if route.starts_with("ahci@") {
            crate::ahci::identity()?
        } else if route.starts_with("nvme@") {
            crate::nvme::identity()?
        } else {
            let (n, m, s) = crate::ata::identify()?;
            (n, m, s, "ata".into())
        };
        Some(Self {
            sectors,
            model,
            serial,
            route,
        })
    }
    pub fn scan() -> Vec<Self> {
        let mut list = Vec::new();
        list.extend(Self::identify("ata"));
        if crate::nvme::discover().is_ok() {
            list.extend(Self::identify("nvme@"));
        }
        if crate::ahci::attach(None).is_ok() {
            list.extend(Self::identify("ahci@"));
        }
        list
    }
    fn check(&self) -> Result<()> {
        if self.serial.is_empty()
            || self.model.is_empty()
            || !self
                .serial
                .bytes()
                .chain(self.model.bytes())
                .all(|b| (32..=126).contains(&b))
            || Self::identify(&self.route).as_ref() != Some(self)
        {
            return Err("Missing or changed disk identity. Rescan the target.");
        }
        Ok(())
    }
    pub fn inspect(&self) -> Result<bool> {
        block::select(&self.route);
        self.check()?;
        super::Layout::new(self.sectors, false)
            .map_err(|_| "Supported capacity: 192 MiB to 50 GiB.")?;
        let mut sector = [0; 512];
        block::read_sector(RECEIPT, &mut sector)?;
        if &sector[..8] == b"VCOPY001" {
            return Ok(true);
        }
        if !block::blank(0, 2048)? || !block::blank(self.sectors - 33, 33)? {
            return Err("Existing data or partition table detected. Nothing will be erased.");
        }
        Ok(false)
    }
}

/// Substitution is permitted only at the two fixed-width Limine arguments
/// inside the hash-bound FAT32 image. Never edit the resident boot module.
fn routed(mut bytes: Record, route: &str) -> Record {
    if route != "ata" {
        // Normal and safe-graphics arguments can share one FAT sector.
        while let Some(i) = bytes.windows(ROUTE.len()).position(|v| v == ROUTE) {
            bytes[i + 5..i + 5 + route.len()].copy_from_slice(route.as_bytes());
        }
    }
    bytes
}

pub(super) fn write_verified(lba: u32, data: &Record) -> Result<()> {
    block::write_sector(lba, data)?;
    block::flush_cache()?;
    let mut read = [0; 512];
    block::read_sector(lba, &mut read)?;
    if read != *data {
        return Err("Disk metadata readback failed");
    }
    Ok(())
}

pub(super) fn install(
    target: &Target,
    mut pending: Record,
    authorization: &[u8],
    mut progress: impl FnMut(Phase, usize, usize) -> Result<()>,
) -> Result<()> {
    if authorization != b"ERASE"
        || crate::fs::has_mounts()
        || crate::limine::cmdline().contains("diagnostics")
        || &pending[..8] != PENDING
        || &pending[256..260] != b"SET1"
        || pending[8..200] != [0; 192]
        || pending[200] > 1
        || pending[201] > 1
        || pending[203] > 26
        || pending[204] > 2
        || pending[205] > 1
        || pending[206] > 7
        || pending[207] > 1
        || pending[208..256] != [0; 48]
        || pending[260..304] != [0; 44]
        || !super::profiles::valid_transfer(&pending)
    {
        return Err("Invalid installation request");
    }
    let layout = account_layout(target.sectors, &pending).map_err(|_| "Invalid partition plan")?;
    let resume = target.inspect()?;
    progress(Phase::Media, 0, 0)?;
    let source = crate::limine::module_bytes(0).ok_or("Missing disk image")?;
    let image = Payload::new(source, layout).map_err(|_| "Invalid installation template")?;
    let digest = hash(source);
    let expected = option_env!("VORYAEL_INSTALL_SHA256").ok_or("No installation checksum")?;
    if expected.len() != 64
        || !digest
            .iter()
            .enumerate()
            .all(|(i, b)| u8::from_str_radix(&expected[2 * i..2 * i + 2], 16) == Ok(*b))
    {
        return Err("Installation media checksum mismatch");
    }
    if target.route.len() > ROUTE.len() - 5
        || (target.route != "ata"
            && image
                .sectors()
                .filter(|(_, s)| **s != [0; 512])
                .map(|(_, s)| s.windows(ROUTE.len()).filter(|v| *v == ROUTE).count())
                .sum::<usize>()
                != 2)
    {
        return Err("Cannot bind boot entries to this disk");
    }
    for slot in [0, 1, 2] {
        if slot == 1 && pending[202] == 1 {
            continue;
        }
        let at = 208 + 16 * slot;
        let id = &mut pending[at..at + 16];
        crate::native::fill_random(id)?;
        id[6] = (id[6] & 15) | 0x40;
        id[8] = (id[8] & 63) | 0x80;
        if (0..slot).any(|s| profile_uuid(&pending, s) == profile_uuid(&pending, slot)) {
            return Err("Duplicate volume UUID");
        }
    }
    // Resume authority is strictly limited to an exact partial copy of this
    // template and plan on the same device. Never overwrite an ext4 tree.
    let mut receipt = [0; 512];
    receipt[..8].copy_from_slice(b"VCOPY001");
    receipt[8..40].copy_from_slice(&digest);
    receipt[40..72].copy_from_slice(&hash(format!("{target:?}/{layout:?}").as_bytes()));
    let mut sector = [0; 512];
    if resume {
        block::read_sector(RECEIPT, &mut sector)?;
        if sector != receipt {
            return Err("Retry needs the original disk, media and partition sizes.");
        }
        let mut after = 0;
        for (lba, bytes) in image.sectors() {
            for gap in (after..lba).step_by(2048) {
                progress(Phase::Retry, gap, target.sectors)?;
                if !block::blank(gap, (lba - gap).min(2048))? {
                    return Err("New data in profile space. Retry refused.");
                }
            }
            if lba % 1024 == 0 {
                progress(Phase::Retry, lba, target.sectors)?;
            }
            after = lba + 1;
            if lba == RECEIPT as usize {
                continue;
            }
            block::read_sector(lba as u32, &mut sector)?;
            if sector != [0; 512] && sector != routed(*bytes, &target.route) {
                return Err("Disk contains other data. Retry refused.");
            }
        }
    } else {
        for lba in (0..target.sectors).step_by(2048) {
            progress(Phase::Scan, lba, target.sectors)?;
            if !block::blank(lba, (target.sectors - lba).min(2048))? {
                return Err("Disk contains data; nothing written");
            }
        }
    }
    target.check()?;
    // Refuse devices without a working barrier before writing even the retry record.
    block::flush_cache()?;
    write_verified(RECEIPT, &receipt)?;
    for (i, (lba, bytes)) in image.sectors().enumerate() {
        if i % 1024 == 0 {
            if let Err(e) = progress(Phase::Copy, i, TEMPLATE) {
                block::flush_cache()?;
                return Err(e);
            }
        }
        if *bytes != [0; 512] {
            block::write_sector(lba as u32, &routed(*bytes, &target.route))?;
        }
    }
    block::flush_cache()?;
    for (i, (lba, bytes)) in image.sectors().enumerate() {
        if i % 1024 == 0 {
            progress(Phase::Verify, i, TEMPLATE)?;
        }
        block::read_sector(lba as u32, &mut sector)?;
        let expected = if lba == RECEIPT as usize {
            receipt
        } else if *bytes == [0; 512] {
            [0; 512]
        } else {
            routed(*bytes, &target.route)
        };
        if sector != expected {
            return Err("GPT, bootloader or payload readback failed");
        }
    }
    target.check()?;
    write_verified(RECEIPT, &[0; 512])?;
    for slot in 0..pending[202] as usize {
        let phase = if slot == 0 {
            Phase::First
        } else {
            Phase::Second
        };
        crate::fs::prepare_profile(
            slot,
            profile_uuid(&pending, slot),
            &pending,
            |done, total| progress(phase, done, total).map_err(|_| voryael_fs::FsError::IoError),
        )
        .map_err(|_| "Cannot prepare private volume. Publication stopped.")?;
    }
    progress(Phase::Publish, 0, 0)?;
    let log=format!("{}\nMedia SHA256: {expected}\nTarget: {} ({} sectors)\nVerified GPT, Limine, ESP and offline image.\nPrepared {} private ext4 volumes. First boot required.\n",
        env!("VORYAEL_RELEASE_ASCII"),target.route,target.sectors,pending[202]);
    crate::fs::prepare_system(profile_uuid(&pending, 2), &pending, log.as_bytes())
        .map_err(|_| "Cannot prepare system root")?;
    publish(&pending)
}
