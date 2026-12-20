//! Kernel filesystem integration over the selected block device.

use voryael_fs::cache::Cached;
use voryael_fs::disk::{BlockDevice, VoryaelFs};
use voryael_fs::ext4::Ext4;
use voryael_fs::fat32::Fat32;
use voryael_fs::ntfs::Ntfs;
use voryael_fs::{FsError, BLOCK_SIZE};

use crate::block;
use crate::diagnostics;
use alloc::boxed::Box;
use voryael_fs::vfs::{AccountVolume, FileSystem, MountTable};

const FS_BASE_LBA: usize = 4096; // 2 MiB into the disk image
const FS_BLOCKS: usize = 32768; // 16 MiB

/// Try Voryael has no physical backing device, including on logout.
#[cfg(feature="installer-media")]
pub(crate) fn live() -> Result<(), FsError> {
    struct Ram(alloc::vec::Vec<[u8; BLOCK_SIZE]>);
    impl BlockDevice for Ram {
        fn block_count(&self) -> usize { self.0.len() }
        fn read_block(&mut self, n:usize, out:&mut [u8;BLOCK_SIZE])->Result<(),FsError>{
            *out=*self.0.get(n).ok_or(FsError::InvalidBlockNumber)?;
            Ok(())
        }
        fn write_block(&mut self,n:usize,data:&[u8;BLOCK_SIZE])->Result<(),FsError>{
            *self.0.get_mut(n).ok_or(FsError::InvalidBlockNumber)?=*data;
            Ok(())
        }
    }
    let mut ram=Ram(alloc::vec![[0;BLOCK_SIZE];FS_BLOCKS]);
    VoryaelFs::format(&mut ram)?;
    let volume=VoryaelFs::mount(Cached::new(ram))?;
    MOUNTS.lock().mount("/",true,Backend::Native(Box::new(volume)))
}

const FAT32_BASE_LBA: usize = 40960;
const FAT32_BLOCKS: usize = 1024;
const NTFS_BASE_LBA: usize = 49152;
const NTFS_BLOCKS: usize = 8192; // bounded by the ext4 fixture
const EXT4_BASE_LBA: usize = 57344;
const EXT4_BLOCKS: usize = 65536;

pub(crate) struct VolumeDevice {
    start: usize,
    count: usize,
    writable: bool,
}

impl VolumeDevice {
    fn readonly(start: usize, count: usize) -> Self {
        Self {
            start,
            count,
            writable: false,
        }
    }
    fn lba(&self, block: usize) -> Result<u32, FsError> {
        if block >= self.count {
            return Err(FsError::InvalidBlockNumber);
        }
        let lba = self
            .start
            .checked_add(block)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or(FsError::InvalidBlockNumber)?;
        if !block::selected_nvme() && lba >= 1 << 28 {
            return Err(FsError::InvalidBlockNumber);
        }
        Ok(lba)
    }
}

pub(crate) fn inspect_gpt() -> alloc::string::String {
    gpt_report().0
}

pub(crate) fn gpt_report() -> (alloc::string::String,usize,alloc::vec::Vec<(usize,usize)>) {
    use core::fmt::Write;
    let mut result = alloc::string::String::new();
    let mut entries=alloc::vec::Vec::new();
    let size=block::capacity().unwrap_or(0);
    if size!=0 {
        let mut disk = VolumeDevice::readonly(0, size);
        for n in 1..=6 {
            if let Ok((start, len)) = voryael_fs::partition::select(&mut disk, n) {
                entries.push((start,len));
                let _ = writeln!(result, "GPT {n}: start {start}, length {len} sectors");
            }
        }
    }
    if let Ok(info) = at("/", false, |fs, _| fs.info()) {
        let _ = writeln!(result, "Mounted account: {info}");
    }
    #[cfg(all(feature = "installed-system", feature = "ext4-qualification"))]
    if let Ok(info) = system(|root| root.info()) {
        let _ = writeln!(result, "System: {info}");
    }
    (result,size,entries)
}
#[cfg(feature = "accounts")]
fn account_device(uid: u16, record: &[u8;512]) -> Result<VolumeDevice, FsError> {
    if !(1000..=1001).contains(&uid) || (block::selected_nvme() && !cfg!(feature="ext4-qualification")) {
        return Err(FsError::PermissionDenied);
    }
    let mut disk = VolumeDevice::readonly(0, block::capacity().ok_or(FsError::IoError)?);
    let slot = usize::from(uid - 1000);
    #[cfg(feature = "ext4-qualification")]
    let (start, count) = {
        use voryael_fs::partition::install::Layout;
        let layout = crate::setup::account_layout(disk.count, record)?;
        Layout::validate_plan(&mut disk, Some(layout))?.profile(slot)?
    };
    #[cfg(not(feature = "ext4-qualification"))]
    let (start, count) = {
        let start = FS_BASE_LBA + slot * FS_BLOCKS;
        if voryael_fs::partition::select(&mut disk, 3 + slot)? != (start, FS_BLOCKS)
            || voryael_fs::partition::select(&mut disk, 2)? != (2048, 2048)
        {
            return Err(FsError::InvalidBlockNumber);
        }
        (start, FS_BLOCKS)
    };
    Ok(VolumeDevice {
        start,
        count,
        writable: true,
    })
}

#[cfg(all(feature = "ext4-qualification", feature = "accounts"))]
fn clock() -> i64 {
    crate::rtc::unix_seconds().unwrap_or(0) as i64
}

#[cfg(all(feature = "accounts", feature = "ext4-qualification"))]
fn root_device() -> Result<VolumeDevice, FsError> {
    let mut disk = VolumeDevice::readonly(0, block::capacity().ok_or(FsError::IoError)?);
    let (start, count) = voryael_fs::partition::install::Layout::validate(&mut disk, None)?.root();
    Ok(VolumeDevice {
        start,
        count,
        writable: true,
    })
}

#[cfg(all(feature = "installer-media", feature = "ext4-qualification"))]
pub(crate) fn prepare_system(uuid: [u8; 16], accounts: &[u8; 512], log: &[u8]) -> Result<(), FsError> {
    use voryael_fs::ext4::SystemRoot;
    SystemRoot::provision(root_device()?, uuid, accounts, clock)?;
    let mut root = SystemRoot::mount(root_device()?, uuid, clock)?;
    root.install_log(log)?;
    root.finish()
}

#[cfg(all(feature="installed-system",feature="ext4-qualification"))]
pub(crate) fn enroll(uuid:[u8;16],pending:&[u8;512],ready:&[u8;512]) -> Result<(),FsError> {
    let mut root = voryael_fs::ext4::SystemRoot::mount(root_device()?,uuid,clock)?;
    let result = root.enroll(pending,ready);
    root.finish()?;
    result
}

#[cfg(all(feature = "installed-system", feature = "ext4-qualification"))]
static SYSTEM: crate::sync::SpinLock<Option<voryael_fs::ext4::SystemRoot>> =
    crate::sync::SpinLock::new(None);

#[cfg(all(feature = "installed-system", feature = "ext4-qualification"))]
pub(crate) fn system<T>(
    op: impl FnOnce(&mut voryael_fs::ext4::SystemRoot) -> Result<T, FsError>,
) -> Result<T, FsError> {
    op(SYSTEM.lock().as_mut().ok_or(FsError::PermissionDenied)?)
}

#[cfg(all(feature = "installed-system", feature = "ext4-qualification"))]
pub(crate) fn load_accounts(uuid: [u8; 16], locked: bool) -> Result<[u8; 512], FsError> {
    if locked {
        return system(|root| root.accounts());
    }
    // Login may be left idle indefinitely. Release cleanly before prompting.
    let mut root = voryael_fs::ext4::SystemRoot::mount(root_device()?, uuid, clock)?;
    let accounts = root.accounts()?;
    root.finish()?;
    Ok(accounts)
}

#[cfg(feature = "installed-system")]
pub(crate) fn mount_account(uid: u16, _uuid: [u8; 16], _record: &[u8; 512]) -> Result<(), FsError> {
    let device = account_device(uid, _record)?;
    #[cfg(feature = "ext4-qualification")]
    let fs = {
        let uuid = _record[240..256].try_into().unwrap();
        let mut root = voryael_fs::ext4::SystemRoot::mount(root_device()?, uuid, clock)?;
        if root.accounts()? != *_record {
            root.finish()?;
            return Err(FsError::PermissionDenied);
        }
        let profile =
            match voryael_fs::ext4::PrivateProfile::mount(device, _uuid, uid.into(), clock) {
                Ok(profile) => profile,
                Err(error) => {
                    root.finish()?;
                    return Err(error);
                }
            };
        *SYSTEM.lock() = Some(root);
        profile
    };
    #[cfg(not(feature = "ext4-qualification"))]
    let fs = {
        let mut fs = VoryaelFs::mount(Cached::new(device))?;
        // The prepared image grants the user's desktop volume to this UID.
        fs.set_user(uid, uid);
        fs
    };
    MOUNTS
        .lock()
        .mount("/", true, Backend::Native(Box::new(fs)))
}
#[cfg(feature = "installer-media")]
pub(crate) fn prepare_profile(
    slot: usize,
    _uuid: [u8; 16],
    record: &[u8;512],
    _progress: impl FnMut(usize, usize) -> Result<(), FsError>,
) -> Result<(), FsError> {
    if slot > 1 {
        return Err(FsError::InvalidPath);
    }
    let device = account_device(1000 + slot as u16, record)?;
    #[cfg(feature = "ext4-qualification")]
    return voryael_fs::ext4::PrivateProfile::provision_with_progress(
        device,
        _uuid,
        1000 + slot as u32,
        clock,
        _progress,
    );
    #[cfg(not(feature = "ext4-qualification"))]
    {
        let mut fs = VoryaelFs::mount(Cached::new(device))?;
        fs.chmod("/", 0o700)?;
        fs.chown("/", 1000 + slot as u16, 1000 + slot as u16)?;
        fs.flush()
    }
}
enum Backend {
    Native(Box<dyn AccountVolume>),
    Foreign(Box<dyn FileSystem + Send>),
}
#[cfg(feature = "installed-system")]
pub(crate) fn mount_packages() -> Result<(), FsError> {
    // Keep an existing profile entry visible. The pkg command remains usable
    // even if the preferred mount name belongs to an older application.
    let mut mounts = MOUNTS.lock();
    let (root, path) = mounts.resolve("/packages", false)?;
    match root.fs().open(path) {
        Err(FsError::FileNotFound) => mounts.mount(
            "/packages",
            false,
            Backend::Foreign(Box::new(crate::updater::PackageFs)),
        ),
        Ok(_) => Err(FsError::InvalidPath),
        Err(e) => Err(e),
    }
}
impl Backend {
    fn fs(&mut self) -> &mut dyn FileSystem {
        match self {
            Self::Native(fs) => fs.as_mut(),
            Self::Foreign(fs) => fs.as_mut(),
        }
    }
}
static MOUNTS: crate::sync::SpinLock<MountTable<Backend>> =
    crate::sync::SpinLock::new(MountTable::new());

#[cfg(feature="installer-media")]
pub(crate) fn has_mounts()->bool {
    MOUNTS.lock().entries().next().is_some()
}

pub(crate) fn at<T>(
    path: &str,
    write: bool,
    op: impl FnOnce(&mut dyn FileSystem, &str) -> Result<T, FsError>,
) -> Result<T, FsError> {
    let mut mounts = MOUNTS.lock();
    let (backend, local) = mounts.resolve(path, write)?;
    op(backend.fs(), local)
}
pub(crate) fn show_mounts() {
    for (name, rw, _) in MOUNTS.lock().entries() {
        diagnostics::puts(name);
        diagnostics::println(if rw { " rw" } else { " ro" });
    }
}

#[cfg(feature = "installed-system")]
pub(crate) enum Previous<'a> {
    Any,
    Missing,
    Snapshot(&'a [u8]),
}
/// Grant creation only on the same account backend used by save_document.
/// A filesystem name is not evidence that a mount is writable or private.
#[cfg(feature = "installed-system")]
pub(crate) fn select_document(
    path: &str,
    writable: bool,
) -> Result<Option<alloc::vec::Vec<u8>>, FsError> {
    let mut mounts = MOUNTS.lock();
    let (backend, name) = mounts.resolve(path, writable)?;
    if writable && !matches!(backend, Backend::Native(_)) {
        return Err(FsError::PermissionDenied);
    }
    let fs = backend.fs();
    match fs.open(name) {
        Ok(file) if !file.is_directory && file.size <= 65536 => fs.read(&file).map(Some),
        Ok(_) => Err(FsError::InvalidPath),
        Err(FsError::FileNotFound) if writable => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn account_label() -> &'static str {
    volume(|fs| {
        Ok(match fs.name() {
            "voryael-fs" => "Voryael FS",
            other => other,
        })
    })
    .unwrap_or("Account storage")
}

/// Journaled foreground save, confined to the authenticated native mount.
/// A selected document cannot overwrite a change from another open tab.
#[cfg(feature = "installed-system")]
pub(crate) fn save_document(path: &str, bytes: &[u8], previous: Previous) -> Result<(), FsError> {
    let mut mounts = MOUNTS.lock();
    let (backend, name) = mounts.resolve(path, true)?;
    let Backend::Native(fs) = backend else {
        return Err(FsError::PermissionDenied);
    };
    match fs.resolve(name) {
        Ok(id) => {
            let (size, directory) = fs.stat(id)?;
            if directory || matches!(previous, Previous::Missing) {
                return Err(FsError::InvalidPath);
            }
            if let Previous::Snapshot(old) = previous {
                if size != old.len() as u64 || fs.contents(id)? != old {
                    return Err(FsError::InvalidPath);
                }
            }
            fs.write(id, bytes)
        }
        Err(FsError::FileNotFound) if !matches!(previous, Previous::Snapshot(_)) => {
            fs.create_with_data(name, bytes).map(|_| ())
        }
        Err(e) => Err(e),
    }
}

pub(crate) fn list(path: &str) -> Result<alloc::vec::Vec<(alloc::string::String, bool)>, FsError> {
    let mut mounts = MOUNTS.lock();
    let root = path.is_empty() || path == "/";
    let mut files = match mounts.resolve(path, false) {
        Ok((volume, local)) => volume.fs().list(local)?,
        Err(FsError::FileNotFound) if root => alloc::vec::Vec::new(),
        Err(e) => return Err(e),
    };
    if root {
        for (prefix, _, _) in mounts.entries().filter(|(p, _, _)| *p != "/") {
            let name = &prefix[1..];
            if !files.iter().any(|(s, _)| s == name) {
                files.push((name.into(), true));
            }
        }
    }
    Ok(files)
}

pub(crate) fn volume<T>(
    f: impl FnOnce(&mut dyn AccountVolume) -> Result<T, FsError>,
) -> Result<T, FsError> {
    let mut mounts = MOUNTS.lock();
    #[cfg(all(feature = "ext4-qualification", not(feature = "accounts")))]
    let path = if crate::limine::cmdline()
        .split_ascii_whitespace()
        .any(|a| a == "volume=ext4-qa")
    {
        "/ext4"
    } else {
        "/"
    };
    #[cfg(any(not(feature = "ext4-qualification"), feature = "accounts"))]
    let path = "/";
    match mounts.resolve(path, true) {
        Ok((Backend::Native(fs), "")) => f(fs.as_mut()),
        _ => Err(FsError::InvalidMagicNumber),
    }
}

impl BlockDevice for VolumeDevice {
    fn read_blocks(&mut self, first: usize, out: &mut [[u8; BLOCK_SIZE]]) -> Result<(), FsError> {
        let end = first.checked_add(out.len()).filter(|&n| n <= self.count)
            .ok_or(FsError::InvalidBlockNumber)?;
        if out.is_empty() { return Ok(()); }
        self.lba(end - 1)?;
        if block::selected_nvme() {
            return crate::nvme::read_many(self.lba(first)?, out).map_err(|_| FsError::IoError);
        }
        for (n, dst) in out.iter_mut().enumerate() { self.read_block(first + n, dst)?; }
        Ok(())
    }

    fn read_block(&mut self, block: usize, buffer: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError> {
        block::read_sector(self.lba(block)?, buffer).map_err(|_| FsError::IoError)
    }

    fn write_block(&mut self, block: usize, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
        if !self.writable {
            return Err(FsError::PermissionDenied);
        }
        block::write_sector(self.lba(block)?, data).map_err(|_| FsError::IoError)
    }

    fn block_count(&self) -> usize {
        self.count
    }

    fn sync(&mut self) -> Result<(), FsError> {
        if self.writable {
            block::flush_cache().map_err(|_| FsError::IoError)
        } else {
            Ok(())
        }
    }
}

impl voryael_fs::ext4::DurableDevice for VolumeDevice {
    #[cfg(feature = "installer-media")]
    fn is_blank(&mut self, range: core::ops::Range<usize>) -> Result<bool, FsError> {
        if !self.writable {
            return Err(FsError::PermissionDenied);
        }
        if range.is_empty() || range.end > self.count {
            return Err(FsError::InvalidBlockNumber);
        }
        block::blank(self.lba(range.start)? as usize, range.len())
            .map_err(|_| FsError::IoError)
    }

    fn barrier(&mut self) -> Result<(), FsError> {
        if !self.writable {
            return Err(FsError::PermissionDenied);
        }
        self.sync()
    }
}

#[cfg(all(feature = "ext4-qualification", not(feature = "accounts")))]
fn qualification_mount(mut dev: VolumeDevice) -> Result<(), FsError> {
    // This non-distribution kernel accepts only a disposable 32 MiB export
    // with an explicit volume UUID. Never redirect a request to the root.
    let mut ids = crate::limine::cmdline()
        .split_ascii_whitespace()
        .filter_map(|s| s.strip_prefix("ext4-uuid="));
    let id = ids.next().ok_or(FsError::InvalidPath)?;
    if ids.next().is_some()
        || id.len() != 32
        || !id.is_ascii()
        || dev.start != 0
        || dev.count != 65536
    {
        return Err(FsError::InvalidPath);
    }
    let mut uuid = [0; 16];
    for (i, b) in uuid.iter_mut().enumerate() {
        *b = u8::from_str_radix(&id[i * 2..i * 2 + 2], 16).map_err(|_| FsError::InvalidPath)?;
    }
    dev.writable = true;
    let profile = voryael_fs::ext4::PrivateProfile::mount(dev, uuid, 1000, || {
        crate::rtc::unix_seconds().unwrap_or(0) as i64
    })?;
    MOUNTS
        .lock()
        .mount("/ext4", true, Backend::Native(Box::new(profile)))?;
    diagnostics::println("[fs] mounted /ext4 rw");
    Ok(())
}

pub(crate) fn unmount_external(path: &str) -> Result<(), FsError> {
    if !matches!(path, "/ext4" | "/fat32" | "/ntfs") {
        return Err(FsError::PermissionDenied);
    }
    let volume = MOUNTS.lock().detach(path)?;
    match volume {
        Backend::Foreign(fs) => fs.unmount(),
        Backend::Native(fs) => fs.unmount(),
    }
}

/// Retire the mounted namespaces while the controllers can still flush.
pub(crate) fn shutdown() {
    let volumes = core::mem::replace(&mut *MOUNTS.lock(), MountTable::new());
    for (name, volume) in volumes.into_mounts().rev() {
        let result = match volume {
            Backend::Native(fs) => fs.unmount(),
            Backend::Foreign(fs) => fs.unmount(),
        };
        if let Err(e) = result {
            diagnostics::println(&alloc::format!("[fs] unmount {name} failed: {e}"));
        }
    }
    #[cfg(all(feature = "installed-system", feature = "ext4-qualification"))]
    if let Some(root) = SYSTEM.lock().take() {
        if let Err(e) = root.finish() {
            diagnostics::println(&alloc::format!("[fs] system unmount failed: {e}"));
        }
    }
}

/// Mount an existing Voryael FS. A counter file proves that data
/// survives a reboot by incrementing on every boot.
pub fn init() {
    let args = crate::limine::cmdline();
    let mut requested = args
        .split_ascii_whitespace()
        .filter_map(|s| s.strip_prefix("volume="));
    if let Some(kind) = requested.next() {
        let explicit = args
            .split_ascii_whitespace()
            .any(|s| s.starts_with("disk="));
        if !explicit || requested.next().is_some() || mount_selected(kind).is_err() {
            diagnostics::debug("[fs] selected foreign volume refused");
        }
        return;
    }
    if args
        .split_ascii_whitespace()
        .any(|s| s.starts_with("part="))
    {
        diagnostics::debug("[fs] partition selection requires a volume type");
        return;
    }
    let device = VolumeDevice {
        start: FS_BASE_LBA,
        count: FS_BLOCKS,
        writable: true,
    };

    let mut probe = [0u8; BLOCK_SIZE];
    let unknown = match block::read_sector(FS_BASE_LBA as u32, &mut probe) {
        Ok(()) => u32::from_le_bytes([probe[0], probe[1], probe[2], probe[3]]) != 0x5A45_4E49,
        Err(_) => {
            diagnostics::debug("[fs] no readable data disk");
            return;
        }
    };

    if unknown {
        diagnostics::debug("[fs] unrecognized data disk; leaving it untouched");
        return;
    }

    let mut fs = match VoryaelFs::mount(Cached::new(device)) {
        Ok(fs) => fs,
        Err(_) => {
            diagnostics::debug("[fs] Voryael FS mount failed");
            return;
        }
    };

    // This diagnostic is not a prerequisite for mounting a valid volume.
    // Do not truncate an unrelated, oversized, or unreadable user file.
    let counter = (|| match fs.resolve("counter.txt") {
        Ok(id) => {
            if fs.stat(id)? != (4, false) {
                return Err(FsError::InvalidPath);
            }
            let bytes = fs.read_range(id, 0, 4)?;
            let count = u32::from_le_bytes(bytes.try_into().map_err(|_| FsError::IoError)?)
                .saturating_add(1);
            fs.write(id, &count.to_le_bytes())?;
            Ok(count)
        }
        Err(FsError::FileNotFound) => fs
            .create_with_data("counter.txt", &1u32.to_le_bytes())
            .map(|_| 1),
        Err(e) => Err(e),
    })();
    if let Ok(count) = counter {
        diagnostics::puts("[fs] Voryael FS mounted; boot count = ");
        diagnostics::put_hex(count as u64);
        diagnostics::puts("\n");
    } else {
        diagnostics::debug("[fs] Voryael FS mounted; boot counter unavailable");
        crate::notifications::post("Storage", "Mounted Voryael FS; boot counter unavailable");
    }
    if MOUNTS
        .lock()
        .mount("/", true, Backend::Native(Box::new(fs)))
        .is_err()
    {
        return;
    }

    init_fat32();
    init_ntfs();
    init_ext4();
}

fn register(
    path: &'static str,
    rw: bool,
    fs: impl FileSystem + Send + 'static,
) -> Result<(), FsError> {
    let mut mounts = MOUNTS.lock();
    if let Ok((Backend::Native(root), local)) = mounts.resolve(path, false) {
        if root.resolve(local) != Err(FsError::FileNotFound) {
            return Err(FsError::InvalidPath);
        }
    }
    mounts.mount(path, rw, Backend::Foreign(Box::new(fs)))?;
    diagnostics::puts("[fs] mounted ");
    diagnostics::puts(path);
    diagnostics::println(if rw { " rw" } else { " ro" });
    Ok(())
}
fn mount_selected(kind: &str) -> Result<(), FsError> {
    let count = if block::selected_nvme() {
        crate::nvme::capacity()
    } else {
        crate::ata::capacity()
    }
    .filter(|n| *n <= u32::MAX as usize)
    .ok_or(FsError::InvalidBlockNumber)?;
    let mut dev = VolumeDevice::readonly(0, count);
    let mut parts = crate::limine::cmdline()
        .split_ascii_whitespace()
        .filter_map(|s| s.strip_prefix("part="));
    if let Some(index) = parts.next() {
        if parts.next().is_some() {
            return Err(FsError::InvalidPath);
        }
        let (start, len) = voryael_fs::partition::select(
            &mut dev,
            index.parse().map_err(|_| FsError::InvalidPath)?,
        )?;
        dev = VolumeDevice::readonly(start, len);
    }
    match kind {
        "fat32-ro" => register("/fat32", false, Fat32::mount_readonly(dev)?),
        "fat32-rw" => {
            dev.writable = true;
            register("/fat32", true, Fat32::mount_writable(dev)?)
        }
        "ntfs-ro" => register("/ntfs", false, Ntfs::mount(dev)?),
        "ext4-ro" => register("/ext4", false, Ext4::mount(dev)?),
        #[cfg(all(feature = "ext4-qualification", not(feature = "accounts")))]
        "ext4-qa" => qualification_mount(dev),
        _ => Err(FsError::InvalidPath),
    }
}

/// Mount the ext4 test partition and read a known file.
fn init_ext4() {
    let fs = match Ext4::mount(VolumeDevice::readonly(EXT4_BASE_LBA, EXT4_BLOCKS)) {
        Ok(fs) => fs,
        Err(_) => {
            diagnostics::debug("[fs] no ext4 partition detected");
            return;
        }
    };

    match fs.open("/HELLO.TXT") {
        Ok(file) => match fs.read_file(&file) {
            Ok(data) => {
                diagnostics::puts("[fs] ext4 HELLO.TXT: ");
                diagnostics::puts(core::str::from_utf8(&data).unwrap_or("<invalid utf8>"));
                diagnostics::puts("\n");
            }
            Err(_) => diagnostics::debug("[fs] ext4 read failed"),
        },
        Err(_) => diagnostics::debug("[fs] ext4 HELLO.TXT not found"),
    }
    let _ = register("/ext4", false, fs);
}

/// Mount the NTFS test partition and read a known file.
fn init_ntfs() {
    let mut fs = match Ntfs::mount(VolumeDevice::readonly(NTFS_BASE_LBA, NTFS_BLOCKS)) {
        Ok(fs) => fs,
        Err(_) => {
            diagnostics::debug("[fs] no NTFS partition detected");
            return;
        }
    };

    match fs.open("/HELLO.TXT") {
        Ok(file) => match fs.read_file(&file) {
            Ok(data) => {
                diagnostics::puts("[fs] NTFS HELLO.TXT: ");
                diagnostics::puts(core::str::from_utf8(&data).unwrap_or("<invalid utf8>"));
                diagnostics::puts("\n");
            }
            Err(_) => diagnostics::debug("[fs] NTFS read failed"),
        },
        Err(_) => diagnostics::debug("[fs] NTFS HELLO.TXT not found"),
    }
    let _ = register("/ntfs", false, fs);
}

/// Mount the FAT32 partition and read a known file from it.
fn init_fat32() {
    let mut fs = match Fat32::mount(VolumeDevice::readonly(FAT32_BASE_LBA, FAT32_BLOCKS)) {
        Ok(fs) => fs,
        Err(_) => {
            diagnostics::debug("[fs] no FAT32 partition detected");
            return;
        }
    };

    match fs.open("HELLO.TXT") {
        Ok(file) => match fs.read_file(&file) {
            Ok(data) => {
                diagnostics::puts("[fs] FAT32 HELLO.TXT: ");
                diagnostics::puts(core::str::from_utf8(&data).unwrap_or("<invalid utf8>"));
                diagnostics::puts("\n");
            }
            Err(_) => diagnostics::debug("[fs] FAT32 read failed"),
        },
        Err(_) => diagnostics::debug("[fs] FAT32 HELLO.TXT not found"),
    }
    let _ = register("/fat32", false, fs);
}
