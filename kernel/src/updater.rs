//! Owner-only desired-set transactions. The two independent receipt sectors
//! select a signed bank on the system root (legacy images use raw banks).
use crate::{block as ata, rtc, setup, sync::SpinLock};
use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use voryael_fs::{
    vfs::{FileSystem, VfsFile},
    FsError,
};
use voryael_update::{hash, verify, Bundle, Result, MAX_PACK, PACKAGES};

/// Read-only package contents. IDs are local to the current snapshot; VFS
/// callers open/read synchronously while holding the mount lock.
pub(crate) struct PackageFs;
type FileList = Vec<(String, Vec<u8>)>;
static VIEW: SpinLock<Vec<(String, FileList)>> = SpinLock::new(Vec::new());

fn publish_files(b: &Bundle<'_>, selected: u32) {
    *VIEW.lock() = b
        .packages
        .iter()
        .enumerate()
        .filter(|(i, _)| selected & (1 << i) != 0)
        .map(|(_, p)| {
            (
                p.name.into(),
                p.files
                    .iter()
                    .map(|(name, data)| ((*name).into(), data.to_vec()))
                    .collect(),
            )
        })
        .collect();
}

impl FileSystem for PackageFs {
    fn name(&self) -> &'static str {
        "signed-packages"
    }
    fn list(&mut self, path: &str) -> core::result::Result<Vec<(String, bool)>, FsError> {
        let view = VIEW.lock();
        if path.is_empty() {
            return Ok(view.iter().map(|(p, _)| (p.clone(), true)).collect());
        }
        let (_, files) = view
            .iter()
            .find(|(p, _)| p == path)
            .ok_or(FsError::FileNotFound)?;
        Ok(files
            .iter()
            .map(|(name, _)| (name.clone(), false))
            .collect())
    }
    fn open(&mut self, path: &str) -> core::result::Result<VfsFile, FsError> {
        if path.is_empty() {
            return Ok(VfsFile {
                name: "packages".into(),
                handle: 0,
                size: 0,
                is_directory: true,
            });
        }
        let view = VIEW.lock();
        let (p, leaf) = path.split_once('/').unwrap_or((path, ""));
        let (i, (_, files)) = view
            .iter()
            .enumerate()
            .find(|(_, (n, _))| n == p)
            .ok_or(FsError::FileNotFound)?;
        if leaf.is_empty() {
            return Ok(VfsFile {
                name: p.into(),
                handle: i as u32,
                size: 0,
                is_directory: true,
            });
        }
        let (j, (_, data)) = files
            .iter()
            .enumerate()
            .find(|(_, (n, _))| n == leaf)
            .ok_or(FsError::FileNotFound)?;
        Ok(VfsFile {
            name: leaf.into(),
            handle: (i as u32) << 16 | j as u32,
            size: data.len() as u64,
            is_directory: false,
        })
    }
    fn read(&mut self, file: &VfsFile) -> core::result::Result<Vec<u8>, FsError> {
        if file.is_directory {
            return Err(FsError::InvalidPath);
        }
        VIEW.lock()
            .get((file.handle >> 16) as usize)
            .and_then(|(_, files)| files.get((file.handle & 65535) as usize))
            .filter(|(name, data)| name == &file.name && data.len() as u64 == file.size)
            .map(|(_, data)| data.clone())
            .ok_or(FsError::FileNotFound)
    }
}

const ROOT: Option<[u8; 32]> = include!(concat!(env!("OUT_DIR"), "/update-root.rs"));
pub(crate) const REPOSITORY: Option<&str> = include!(concat!(env!("OUT_DIR"), "/package-url.rs"));
const HEADER: u32 = 2049;
const BANK: u32 = 960;
const OTHER_HEADER: u32 = HEADER + 1 + 2 * BANK;
const MAGIC: &[u8; 8] = b"VPKGST01";

struct Review {
    base: [u8; 512],
    next: [u8; 512],
    expires: u64,
}
struct Job {
    review: Review,
    data: Vec<u8>,
    written: usize,
}
struct Ui {
    system: String,
    trial: Option<[u8; 512]>,
    verified_until: Option<u64>,
    job: Option<Job>,
    review: Option<Review>,
    message: String,
    notes: String,
}
static UI: SpinLock<Ui> = SpinLock::new(Ui {
    system: String::new(),
    trial: None,
    verified_until: None,
    job: None,
    review: None,
    message: String::new(),
    notes: String::new(),
});

fn commits() -> Result<[(u32, Option<[u8; 512]>); 2]> {
    let mut records = [(HEADER, None), (OTHER_HEADER, None)];
    for (lba, record) in &mut records {
        let mut h = [0; 512];
        ata::read_sector(*lba, &mut h)?;
        if &h[..8] == MAGIC && h[8] <= 1 && hash(&h[..480]) == h[480..] {
            *record = Some(h);
        }
    }
    Ok(records)
}
fn current() -> Result<(u32, [u8; 512])> {
    commits()?
        .into_iter()
        .filter_map(|(lba, h)| Some((lba, h?)))
        .max_by_key(|(_, h)| (seq(h), generation(h)))
        .ok_or("Package store missing or damaged")
}
fn header() -> Result<[u8; 512]> {
    Ok(current()?.1)
}
fn seq(h: &[u8; 512]) -> u64 {
    u64::from_le_bytes(h[16..24].try_into().unwrap())
}
fn epoch(h: &[u8; 512]) -> u64 {
    u64::from_le_bytes(h[24..32].try_into().unwrap())
}
fn generation(h: &[u8; 512]) -> u64 {
    u64::from_le_bytes(h[80..88].try_into().unwrap())
}
fn selection(h: &[u8; 512]) -> u32 {
    if &h[76..80] == b"VSEL" {
        u32::from_le_bytes(h[88..92].try_into().unwrap())
    } else {
        u32::MAX
    }
}
fn select(h: &mut [u8; 512], mask: u32) {
    h[76..80].copy_from_slice(b"VSEL");
    h[88..92].copy_from_slice(&mask.to_le_bytes());
}
// System package bytes travel with the installed kernel. These four bytes
// were reserved (zero) in v1 receipts. Zero means all base apps enabled.
fn system_disabled(h:&[u8;512])->u32{
    u32::from_le_bytes(h[92..96].try_into().unwrap())
}
pub(crate) fn system_enabled(index:usize)->Result<bool>{
    Ok(system_disabled(&header()?) & (1<<index)==0)
}
#[cfg(not(feature="ext4-qualification"))]
fn bank(h: &[u8; 512]) -> u32 {
    HEADER + 1 + u32::from(h[8]) * BANK
}
fn contents(h: &[u8; 512]) -> Result<Vec<u8>> {
    let size = u32::from_le_bytes(h[32..36].try_into().unwrap()) as usize;
    if size == 0 || size > MAX_PACK {
        return Err("Invalid bank length");
    }
    #[cfg(feature="ext4-qualification")]
    let bytes=crate::fs::system(|root|root.package(h[8],size))
        .map_err(|_|"Cannot read ext4 package bank")?;
    #[cfg(not(feature="ext4-qualification"))]
    let bytes = {
        let mut bytes = Vec::with_capacity(size);
        for i in 0..size.div_ceil(512) {
            let mut sector = [0; 512];
            ata::read_sector(bank(h) + i as u32, &mut sector)?;
            bytes.extend_from_slice(&sector[..(size - bytes.len()).min(512)]);
        }
        bytes
    };
    if hash(&bytes) != h[36..68] {
        return Err("Bank readback failed");
    }
    Ok(bytes)
}

fn decode<'a>(data: &'a [u8], now: Option<u64>) -> Result<Bundle<'a>> {
    verify(data, &ROOT.ok_or("No pinned package root")?, PACKAGES, now)
}
fn clock(h: &[u8; 512]) -> Result<u64> {
    let t = rtc::unix_seconds().ok_or("RTC unavailable")?;
    if t < u64::from_le_bytes(h[68..76].try_into().unwrap()) {
        return Err("RTC moved backwards");
    }
    Ok(t)
}
fn stage(data: Vec<u8>, ui: &mut Ui) -> Result<String> {
    let base = header()?;
    let now = clock(&base)?;
    let b = decode(&data, Some(now))?;
    b.newer(seq(&base), epoch(&base))?;
    let mut enabled = u32::MAX;
    if seq(&base) > 0 {
        let old = contents(&base)?;
        for (i, p) in decode(&old, None)?.packages.into_iter().enumerate() {
            if let Some((j, q)) = b
                .packages
                .iter()
                .enumerate()
                .find(|(_, q)| q.name == p.name)
            {
                if q.version < p.version || (q.version == p.version && q != &p) {
                    return Err("Package version regression or reuse");
                }
                if selection(&base) & (1 << i) == 0 {
                    enabled &= !(1 << j);
                }
            }
        }
    }
    b.check_selection(enabled)?;
    let mut next = base;
    select(&mut next, enabled);
    next[8] ^= 1;
    next[16..24].copy_from_slice(&b.sequence.to_le_bytes());
    next[24..32].copy_from_slice(&b.epoch.to_le_bytes());
    next[32..36].copy_from_slice(&(data.len() as u32).to_le_bytes());
    next[36..68].copy_from_slice(&hash(&data));
    ui.notes = b.notes.to_string();
    let message = format!(
        "Verified set {} ({} packages)",
        b.sequence,
        b.packages.len()
    );
    ui.job = Some(Job {
        review: Review {
            base,
            next,
            expires: b.expires,
        },
        data,
        written: 0,
    });
    Ok(message)
}

/// Bound each write slice so Settings can repaint and accept cancellation.
pub(crate) fn poll() {
    let mut ui = UI.lock();
    let Some(mut job) = ui.job.take() else { return };
    let mut step = || -> Result<()> {
        let end = (job.written + 8192).min(job.data.len());
        #[cfg(feature="ext4-qualification")]
        {
            if header()?!=job.review.base {return Err("Active set changed");}
            crate::fs::system(|root|root.stage(job.review.next[8],job.written,&job.data[job.written..end]))
                .map_err(|_|"Cannot stage ext4 package bank")?;
            job.written=end;
        }
        #[cfg(not(feature="ext4-qualification"))]
        for chunk in job.data[job.written..end].chunks(512) {
            let mut sector = [0; 512];
            sector[..chunk.len()].copy_from_slice(chunk);
            ata::write_sector(bank(&job.review.next) + (job.written / 512) as u32, &sector)?;
            job.written += chunk.len();
        }
        Ok(())
    };
    ui.message = match step() {
        Err(e) => e.into(),
        Ok(()) if job.written == job.data.len() => {
            match ata::flush_cache().and_then(|_| contents(&job.review.next)) {
                Ok(_) => {
                    ui.review = Some(job.review);
                    crate::diagnostics::serial_puts("[update] staged readback verified\n");
                    format!("Staged {} bytes; ready to apply", job.written)
                }
                Err(e) => e.into(),
            }
        }
        Ok(()) => {
            if job.written == 8192 {
                crate::diagnostics::serial_puts("[update] inactive bank write in progress\n");
            }
            let message = format!("Writing {}/{} bytes", job.written, job.data.len());
            ui.job = Some(job);
            message
        }
    };
    drop(ui);
    crate::wm::invalidate();
}
fn command(op: &str, ui: &mut Ui) -> Result<String> {
    use crate::native::ipc::foreground::TOOLS;
    if op=="system" {
        let disabled=system_disabled(&header()?);
        return Ok(TOOLS.iter().enumerate().map(|(i,name)|format!("system:{name} {}\n",
            if disabled & (1<<i)==0{"installed"}else{"removed"})).collect());
    }
    if matches!(op, "release" | "approve" | "reject") {
        return release_review(op, ui);
    }
    if op == "status" {
        let h = header()?;
        return Ok(format!(
            "Active package set {}; {}; {}",
            seq(&h),
            if ROOT.is_some() {
                "offline channel"
            } else {
                "no pinned root"
            },
            crate::net::label()
        ));
    }
    if op == "history" {
        let mut text = String::new();
        for (_, h) in commits()? {
            if let Some(h) = h {
                let at = u64::from_le_bytes(h[68..76].try_into().unwrap());
                text.push_str(&format!(
                    "Transaction {}: set {} (epoch {}, UTC {})\n",
                    generation(&h),
                    seq(&h),
                    epoch(&h),
                    at
                ));
            }
        }
        return Ok(text);
    }
    if op == "list" || op == "available" || op.starts_with("read ") {
        let h = header()?;
        if seq(&h) == 0 {
            return Ok("No packages installed".into());
        }
        let data = contents(&h)?;
        let b = decode(&data, None)?;
        let mut output = String::new();
        for (i, p) in b.packages.into_iter().enumerate() {
            if op != "available" && selection(&h) & (1 << i) == 0 {
                continue;
            }
            if op == "list" || op == "available" {
                output.push_str(&format!("{} v{}\n", p.name, p.version));
            } else if let Some((owner, file)) = op[5..].split_once('/') {
                if p.name == owner {
                    if let Some((_, bytes)) = p.files.iter().find(|(n, _)| *n == file) {
                        return Ok(bytes
                            .iter()
                            .take(4096)
                            .map(|&v| {
                                if v == 10 || (32..127).contains(&v) {
                                    v as char
                                } else {
                                    '.'
                                }
                            })
                            .collect());
                    }
                }
            }
        }
        return if op == "list" || op == "available" {
            Ok(if output.is_empty() {
                "No packages installed".into()
            } else {
                output
            })
        } else {
            Err("Package file not found")
        };
    }
    if !setup::session_owner() {
        return Err("First installed account required");
    }
    if let Some((action @ ("install"|"remove"),name))=op.split_once(" system:"){
        if ui.job.is_some() || ui.review.is_some(){return Err("Commit or cancel the pending transaction")}
        let index=TOOLS.iter().position(|&n|n==name).ok_or("Unknown system package")?;
        let base=header()?;
        let mask=system_disabled(&base);
        let next_mask=if action=="install"{mask & !(1<<index)}else{mask | (1<<index)};
        if mask==next_mask{return Err("Package already in requested state")}
        let mut next=base;
        next[92..96].copy_from_slice(&next_mask.to_le_bytes());
        ui.review=Some(Review{base,next,expires:u64::MAX});
        ui.notes=format!("{action} system:{name}");
        return Ok(format!("Staged {action} system:{name}; commit or cancel"))
    }
    if ROOT.is_none() && !matches!(op,"commit"|"cancel") {
        return Err("No pinned package root");
    }
    if let Some((action @ ("install" | "remove"), name)) = op.split_once(' ') {
        if ui.job.is_some() || ui.review.is_some() {
            return Err("Commit or cancel the pending transaction");
        }
        let base = header()?;
        if seq(&base) == 0 {
            return Err("Check and commit a signed set first");
        }
        let bytes = contents(&base)?;
        let catalog = decode(&bytes, None)?;
        let index = catalog
            .packages
            .iter()
            .position(|p| p.name == name)
            .ok_or("Unknown package")?;
        let enabled = selection(&base);
        let mask = if action == "install" {
            enabled | (1 << index)
        } else {
            enabled & !(1 << index)
        };
        if enabled == mask {
            return Err("Package already in requested state");
        }
        catalog.check_selection(mask)?;
        let now = clock(&base)?;
        if action == "install" && now >= catalog.expires {
            return Err("Package metadata expired");
        }
        let mut next = base;
        select(&mut next, mask);
        ui.review = Some(Review {
            base,
            next,
            expires: if action == "install" {
                catalog.expires
            } else {
                u64::MAX
            },
        });
        ui.notes = format!("{action} {name}");
        return Ok(format!("Staged {action} {name}; commit or cancel"));
    }
    match op {
        "repository"=>Err("No provisioned HTTPS repository"),
        "auto" => {
            let enabled = auto_enabled();
            crate::fs::volume(|volume| {
                if enabled {
                    volume.unlink("/.update-auto")?;
                } else {
                    volume.create_with_data("/.update-auto", b"VUP-CHECK-1")?;
                }
                volume.sync()
            })
            .map_err(|_| "Cannot change login checks")?;
            Ok(if enabled {
                "Login checks off"
            } else {
                "Login checks on"
            }
            .into())
        }
        "cancel" => {
            ui.job = None;
            ui.review = None;
            ui.notes.clear();
            Ok("Cancelled".into())
        }
        "commit" => {
            let mut r = ui.review.take().ok_or("No verified staged set")?;
            let (active_lba,active)=current()?;
            if active != r.base {
                return Err("Active set changed");
            }
            let t = clock(&r.base)?;
            if t >= r.expires {
                return Err("Staged metadata expired");
            }
            let bytes;
            let candidate=if system_disabled(&r.base)==system_disabled(&r.next){
                bytes=contents(&r.next)?;
                Some(decode(&bytes,if seq(&r.base)==seq(&r.next){None}else{Some(t)})?)
            }else{None};
            r.next[68..76].copy_from_slice(&t.to_le_bytes());
            let serial=generation(&r.base).checked_add(1).ok_or("Transaction number exhausted")?;
            r.next[80..88].copy_from_slice(&serial.to_le_bytes());
            let sum = hash(&r.next[..480]);
            r.next[480..].copy_from_slice(&sum);
            // The previous commit stays readable even if this sector tears.
            let target=if active_lba==HEADER { OTHER_HEADER } else { HEADER };
            ata::write_sector(target, &r.next)?;
            ata::flush_cache()?;
            if header()? != r.next {
                return Err("Commit readback failed");
            }
            if let Some(b)=candidate{publish_files(&b,selection(&r.next));}
            Ok(format!("Committed package set {}", seq(&r.next)))
        }
        op if op=="check" || op=="usb" || op=="downloads" || op.starts_with("check /") => {
            ui.job = None;
            ui.review = None;
            ui.notes.clear();
            let data = if op == "usb" {
                crate::xhci::update_bundle(false)?
            } else {
                let path=if op=="downloads" { "/Downloads/update.vup" } else {op.strip_prefix("check ").unwrap_or("/update.vup")};
                profile_bundle(path)?
            };
            stage(data, ui)
        }
        _ => Err("pkg status|history|check|usb|downloads|commit|cancel|list|available|install NAME|remove NAME|read OWNER/FILE|auto"),
    }
}
fn profile_bundle(path: &str) -> Result<Vec<u8>> {
    crate::fs::at(path, false, |fs, path| {
        let f = fs.open(path)?;
        if f.is_directory || f.size > MAX_PACK as u64 {
            return Err(voryael_fs::FsError::InvalidPath);
        }
        fs.read(&f)
    })
    .map_err(|_| "Cannot read selected update.vup")
}
fn auto_enabled() -> bool {
    crate::fs::at("/.update-auto", false, |fs, path| {
        let f = fs.open(path)?;
        Ok(f.size == 11 && !f.is_directory && fs.read(&f)? == b"VUP-CHECK-1")
    })
    .unwrap_or(false)
}
pub(crate) fn login() {
    run("status");
    let mut system = [0; 512];
    if ata::read_sector(4029, &mut system).is_ok()
        && &system[..8] == b"VUPSYST1"
        && hash(&system[..480]) == system[480..]
        && system[64] <= 96
    {
        let build = u64::from_le_bytes(system[24..32].try_into().unwrap());
        let mut ui = UI.lock();
        ui.system = format!("System build {build}");
        ui.notes = String::from_utf8_lossy(&system[65..65 + usize::from(system[64])]).into_owned();
    }
    let mut trial = [0; 512];
    if ata::read_sector(4030, &mut trial).is_ok()
        && &trial[..8] == b"VUPTRIAL"
        && trial[8] == 0
        && hash(&trial[..480]) == trial[480..]
        && header().is_ok()
    {
        UI.lock().trial = Some(trial);
    }
    if ROOT.is_some() {
        let restore = || -> Result<()> {
            let h = header()?;
            if seq(&h) > 0 {
                let bytes = contents(&h)?;
                publish_files(&decode(&bytes, None)?, selection(&h));
            }
            crate::fs::mount_packages().map_err(|_| "Package mount unavailable; use pkg read")
        };
        if let Err(e) = restore() {
            UI.lock().message = e.into();
        }
    }
    if ROOT.is_some() && setup::session_owner() && auto_enabled() {
        let check = || -> Result<String> {
            let h = header()?;
            let data = profile_bundle("/update.vup")?;
            let b = decode(&data, Some(clock(&h)?))?;
            b.newer(seq(&h), epoch(&h))?;
            Ok(format!("Available set {}: {}", b.sequence, b.notes))
        };
        UI.lock().message = check().unwrap_or_else(String::from);
    }
}
pub(crate) fn in_trial() -> bool {
    UI.lock().trial.is_some()
}
pub(crate) fn version() -> String {
    let ui = UI.lock();
    if ui.system.is_empty() {
        env!("VORYAEL_RELEASE_ASCII").into()
    } else {
        format!("{} | {}", env!("CARGO_PKG_VERSION"), ui.system)
    }
}

/// This sector exists only in the host's disposable interactive trial copy.
/// The immutable candidate is re-hashed by the manager before publication.
fn release_review(op: &str, ui: &mut Ui) -> Result<String> {
    if !setup::session_owner() {
        return Err("First installed account required");
    }
    let mut ticket = ui.trial.ok_or("Not a system review boot")?;
    let mut current = [0; 512];
    ata::read_sector(4030, &mut current)?;
    if current != ticket {
        return Err("Review ticket changed");
    }
    if op == "release" {
        ui.verified_until = None;
        let data = crate::xhci::update_bundle(true)?;
        if hash(&data) != ticket[32..64] {
            return Err("Unexpected system bundle");
        }
        let b = verify(
            &data,
            &ROOT.ok_or("No pinned system root")?,
            voryael_update::SYSTEM,
            Some(rtc::unix_seconds().ok_or("RTC unavailable")?),
        )?;
        b.newer(
            u64::from_le_bytes(ticket[64..72].try_into().unwrap()),
            u64::from_le_bytes(ticket[72..80].try_into().unwrap()),
        )?;
        ui.notes = b.notes.into();
        ui.verified_until = Some(b.expires);
        crate::diagnostics::serial_puts("[update] system bundle verified\n");
        return Ok(format!(
            "Build {}: {} verified bytes",
            b.sequence,
            data.len()
        ));
    }
    if op == "approve"
        && rtc::unix_seconds().ok_or("RTC unavailable")?
            >= ui.verified_until.ok_or("Verify the release first")?
    {
        return Err("System metadata expired");
    }
    ticket[8] = if op == "approve" { 1 } else { 2 };
    let digest = hash(&ticket[..480]);
    ticket[480..].copy_from_slice(&digest);
    ata::write_sector(4030, &ticket)?;
    ata::flush_cache()?;
    Ok("Trial decision recorded".into())
}
pub(crate) fn run(op: &str) -> String {
    let mut ui = UI.lock();
    let msg = command(op, &mut ui).unwrap_or_else(String::from);
    if !op.starts_with("read ") && op != "list" {
        ui.message = msg.clone();
    }
    msg
}
pub(crate) fn summary() -> (String, String) {
    let ui = UI.lock();
    (
        if ui.message.is_empty() {
            if ROOT.is_some() {
                "Ready for offline check"
            } else {
                "No pinned package root"
            }
            .into()
        } else {
            ui.message.clone()
        },
        ui.notes.clone(),
    )
}
