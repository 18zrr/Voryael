//! Privileged, offline deployment. The controller supplies an identity and
//! choices, never sector offsets, content, mount paths or filesystem handles.
use super::{account_layout, block, profile_uuid, publish, Record, Result, PENDING};
use crate::allocator::try_format;
use alloc::{string::String, vec::Vec};
use sha2::{Digest, Sha256};
use voryael_storage::partition::install::Payload;
use voryael_update::hash;

const RECEIPT: u32 = 4032;
const ROUTE: &[u8] = b"disk=ata                ";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Phase {
    Media,
    Retry,
    Scan,
    Areas,
    Copy,
    Verify,
    First,
    Second,
    Publish,
}
impl Phase {
    pub fn cancellable(self) -> bool {
        matches!(
            self,
            Self::Media | Self::Retry | Self::Scan | Self::Areas | Self::Copy | Self::Verify
        )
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
            (n, m, s, try_format(format_args!("ata")).ok()?)
        };
        Some(Self {
            sectors,
            model,
            serial,
            route,
        })
    }
    pub fn scan() -> Result<Vec<Self>> {
        let mut list = Vec::new();
        list.try_reserve_exact(3).map_err(|_| "Insufficient memory for disk list")?;
        list.extend(Self::identify("ata"));
        if crate::nvme::discover().is_ok() {
            list.extend(Self::identify("nvme@"));
        }
        if crate::ahci::attach(None).is_ok() {
            list.extend(Self::identify("ahci@"));
        }
        Ok(list)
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
        self.check()?;
        block::select(&self.route)?;
        super::Layout::new(self.sectors, false)
            .map_err(|_| "Supported capacity: 192 MiB to 2 TiB.")?;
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

// Hash in order on the BSP. Search the same immutable bytes for the two
// Limine arguments on an available AP. Each wave joins before servicing UI.
enum MediaWork<'a> {
    Hash(&'a mut Sha256, &'a [u8]),
    Locate(&'a mut Vec<usize>, usize, &'a [u8]),
}
impl MediaWork<'_> {
    fn run(&mut self) -> u64 {
        match self {
            Self::Hash(sha, data) => sha.update(data),
            Self::Locate(hits, base, data) => {
                for (n, sector) in data.as_chunks::<512>().0.iter().enumerate() {
                    if *sector == [0; 512] {
                        continue;
                    }
                    for (i, window) in sector.windows(ROUTE.len()).enumerate() {
                        if window == ROUTE {
                            hits.push(*base + n * 512 + i);
                            if hits.len() > 2 {
                                return 0;
                            }
                        }
                    }
                }
            }
        }
        0
    }
}

type Progress<'a> = dyn FnMut(Phase, usize, usize) -> Result<()> + 'a;

/// Never modify Limine's module. Keep only the changed sectors, shared by
/// the copy, the retry comparison and the independent post-flush readback.
fn media(
    source: &[u8],
    image: &Payload<'_>,
    route: &str,
    progress: &mut Progress<'_>,
) -> Result<([u8; 32], Vec<(usize, Record)>)> {
    const CHUNK: usize = 2 << 20;
    let mut sha = Sha256::new();
    let mut hits = Vec::new();
    // The third match rejects the template. The AP must never allocate
    // while operating on a borrowed search buffer.
    if route != "ata" {
        hits.try_reserve_exact(3).map_err(|_| "Insufficient memory for boot entries")?;
    }
    let mut cpus = 0;
    for (i, data) in source.chunks(CHUNK).enumerate() {
        let at = i * CHUNK;
        progress(Phase::Media, at / 512, source.len() / 512)?;
        let mut digest = MediaWork::Hash(&mut sha, data);
        let mut search = MediaWork::Locate(&mut hits, at, data);
        let (_, used) = crate::smp::scoped(
            [Some(&mut digest), (route != "ata").then_some(&mut search)],
            |_| (u32::MAX, 0),
            MediaWork::run,
        );
        cpus |= used;
        if hits.len() > 2 {
            return Err("Cannot bind boot entries to this disk");
        }
    }
    crate::diagnostics::record(format_args!("[install] media workers={}\n", cpus.count_ones()), false);
    let mut patches: Vec<(usize, Record)> = Vec::new();
    if route != "ata" {
        if route.len() > ROUTE.len() - 5 || hits.len() != 2 {
            return Err("Cannot bind boot entries to this disk");
        }
        let (start, esp) = image.runs()[2];
        patches.try_reserve_exact(2).map_err(|_| "Insufficient memory for boot entries")?;
        for offset in hits {
            let rel = image
                .esp_offset(offset)
                .ok_or("Cannot bind boot entries to this disk")?;
            let lba = start + rel / 512;
            if patches.last().is_none_or(|p| p.0 != lba) {
                patches.push((lba, esp[rel / 512]));
            }
            let i = rel % 512 + 5;
            patches.last_mut().unwrap().1[i..i + route.len()].copy_from_slice(route.as_bytes());
        }
    }
    Ok((sha.finalize().into(), patches))
}

/// A bounded window; even legacy PIO returns to the UI every 64 KiB.
struct Pass<'a> {
    phase: Phase,
    done: usize,
    total: usize,
    buffer: &'a mut [Record],
    patches: &'a [(usize, Record)],
    receipt: &'a Record,
    progress: &'a mut Progress<'a>,
}

impl Pass<'_> {
    fn blank(&mut self, start: usize, count: usize) -> Result<()> {
        let end = start + count;
        for first in (start..end).step_by(self.buffer.len()) {
            (self.progress)(self.phase, self.done, self.total)?;
            let n = (end - first).min(self.buffer.len());
            block::read_many(first as u32, &mut self.buffer[..n])?;
            if self.buffer[..n].iter().any(|s| *s != [0; 512]) {
                return Err(if self.phase == Phase::Retry {
                    "New data in profile space. Retry refused."
                } else {
                    "Disk contains data; nothing written"
                });
            }
            self.done += n;
        }
        Ok(())
    }

    fn run(&mut self, (mut start, source): (usize, &[Record])) -> Result<()> {
        if matches!(self.phase, Phase::Areas | Phase::Scan) {
            return self.blank(start, source.len());
        }
        for chunk in source.chunks(self.buffer.len()) {
            (self.progress)(self.phase, self.done, self.total)?;
            let buf = &mut self.buffer[..chunk.len()];
            if self.phase == Phase::Copy {
                buf.copy_from_slice(chunk);
                for (lba, bytes) in self.patches {
                    if (start..start + buf.len()).contains(lba) {
                        buf[*lba - start] = *bytes;
                    }
                }
                // Skip holes proved blank. No writes may span a gap,
                // the receipt sector, or a relocated partition boundary.
                let mut i = 0;
                while i < buf.len() {
                    if buf[i] == [0; 512] {
                        i += 1;
                        continue;
                    }
                    let first = i;
                    while i < buf.len() && buf[i] != [0; 512] {
                        i += 1;
                    }
                    block::write_many((start + first) as u32, &buf[first..i])?;
                }
            } else {
                block::read_many(start as u32, buf)?;
                for (i, (actual, original)) in buf.iter().zip(chunk).enumerate() {
                    let lba = start + i;
                    let expected = if lba == RECEIPT as usize {
                        self.receipt
                    } else {
                        self.patches
                            .iter()
                            .find(|p| p.0 == lba)
                            .map_or(original, |p| &p.1)
                    };
                    if actual != expected {
                        if self.phase == Phase::Retry {
                            if lba != RECEIPT as usize && *actual == [0; 512] {
                                continue;
                            }
                            return Err("Disk contains other data. Retry refused.");
                        }
                        return Err("GPT, bootloader or payload readback failed");
                    }
                }
            }
            start += chunk.len();
            self.done += chunk.len();
        }
        Ok(())
    }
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
    let fresh = authorization == b"FRESH";
    if (!fresh && authorization != b"ERASE")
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
    let source = crate::limine::module_bytes(0).ok_or("Missing disk image")?;
    progress(Phase::Media, 0, source.len() / 512)?;
    let image = Payload::new(source, layout).map_err(|_| "Invalid installation template")?;
    let (digest, patches) = media(source, &image, &target.route, &mut progress)?;
    let expected = option_env!("VORYAEL_INSTALL_SHA256").ok_or("No installation checksum")?;
    if expected.len() != 64
        || !digest
            .iter()
            .enumerate()
            .all(|(i, b)| u8::from_str_radix(&expected[2 * i..2 * i + 2], 16) == Ok(*b))
    {
        return Err("Installation media checksum mismatch");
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
    receipt[40..72].copy_from_slice(&hash(try_format(format_args!("{target:?}/{layout:?}"))?.as_bytes()));
    receipt[72] = u8::from(fresh);
    if resume {
        let mut sector = [0; 512];
        block::read_sector(RECEIPT, &mut sector)?;
        if sector != receipt {
            return Err("Retry needs the original disk, media and partition sizes. Use the same confirmation.");
        }
    }
    let first = layout
        .profile_plan(0, !fresh)
        .map_err(|_| "Invalid partition plan")?;
    let second = layout
        .profile_plan(1, !fresh)
        .map_err(|_| "Invalid partition plan")?;
    let runs = image.runs();
    let payload: usize = runs.iter().map(|(_, s)| s.len()).sum();
    let gap = runs[2].0 + runs[2].1.len();
    let tail = runs[3].0 - gap;
    // Reserve workspace and the final installation record before the
    // first write, including on an authorized retry.
    let check = if fresh { "installation areas" } else { "all sectors" };
    let log = try_format(format_args!(
        "{}\nMedia SHA256: {expected}\nTarget: {} ({} sectors)\nBlank check: {check}.\n\
         Verified GPT, Limine, ESP and offline image.\n\
         Prepared {} private ext4 volumes. First boot required.\n",
        env!("VORYAEL_RELEASE_ASCII"), target.route, target.sectors, pending[202]
    ))?;
    let mut scratch = Vec::new();
    scratch.try_reserve_exact(128).map_err(|_| "Insufficient memory for installation buffer")?;
    scratch.resize(128, [0; 512]);
    let mut pass = Pass {
        phase: if resume {
            Phase::Retry
        } else if fresh {
            Phase::Areas
        } else {
            Phase::Scan
        },
        done: 0,
        total: payload + first.work() + second.work() + tail,
        buffer: &mut scratch,
        patches: &patches,
        receipt: &receipt,
        progress: &mut progress,
    };
    pass.run(runs[0])?;
    pass.run(runs[1])?;
    let profiles = [
        first.check(|at, n| pass.blank(at, n))?,
        second.check(|at, n| pass.blank(at, n))?,
    ];
    pass.run(runs[2])?;
    pass.blank(gap, tail)?;
    pass.run(runs[3])?;
    (pass.progress)(pass.phase, pass.done, pass.total)?;
    target.check()?;
    // Refuse devices without a working barrier before writing even the retry record.
    block::flush_cache()?;
    write_verified(RECEIPT, &receipt)?;
    pass.total = payload;
    for phase in [Phase::Copy, Phase::Verify] {
        pass.phase = phase;
        pass.done = 0;
        let result = runs.into_iter().try_for_each(|run| pass.run(run));
        if phase == Phase::Copy {
            block::flush_cache()?;
        }
        result?;
        (pass.progress)(phase, pass.done, payload)?;
    }
    target.check()?;
    write_verified(RECEIPT, &[0; 512])?;
    for (slot, checked) in profiles.into_iter().take(pending[202] as usize).enumerate() {
        let phase = if slot == 0 {
            Phase::First
        } else {
            Phase::Second
        };
        crate::fs::prepare_profile(
            slot,
            profile_uuid(&pending, slot),
            &pending,
            checked,
            |done, total| {
                progress(phase, done, total).map_err(|_| voryael_storage::FsError::IoError)
            },
        )
        .map_err(|_| "Cannot prepare private volume. Publication stopped.")?;
    }
    progress(Phase::Publish, 0, 0)?;
    target.check()?;
    crate::fs::prepare_system(profile_uuid(&pending, 2), &pending, log.as_bytes(), || {
        progress(Phase::Publish, 0, 0).map_err(|_| voryael_storage::FsError::IoError)
    })
    .map_err(|_| "Cannot prepare system root")?;
    target.check()?;
    publish(&pending)
}
