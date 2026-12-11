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
use voryael_fs::vfs::{FileSystem, MountTable};

const FS_BASE_LBA: usize = 4096; // 2 MiB into the disk image
const FS_BLOCKS: usize = 32768; // 16 MiB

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
        Ok((self.start + block) as u32)
    }
}

type Native = VoryaelFs<Cached<VolumeDevice>>;
pub(crate) fn inspect_gpt() -> alloc::string::String {
    use core::fmt::Write;
    let mut result = alloc::string::String::new();
    if let Some(size) = crate::ata::capacity() {
        let mut disk = VolumeDevice::readonly(0, size);
        for n in 1..=5 {
            if let Ok((start,len)) = voryael_fs::partition::select(&mut disk,n) {
                let _ = writeln!(result, "GPT {n}: start {start}, length {len} sectors");
            }
        }
    }
    result
}
#[cfg(feature = "installed-system")]
pub(crate) fn mount_account(uid: u16) -> Result<(), FsError> {
    if !(1000..=1001).contains(&uid) || block::selected_nvme() { return Err(FsError::PermissionDenied); }
    let start = FS_BASE_LBA + usize::from(uid - 1000) * FS_BLOCKS;
    let mut disk = VolumeDevice::readonly(0, crate::ata::capacity().ok_or(FsError::IoError)?);
    if voryael_fs::partition::select(&mut disk, 3 + usize::from(uid-1000))? != (start, FS_BLOCKS)
        || voryael_fs::partition::select(&mut disk, 2)? != (2048, 2048) {
        return Err(FsError::InvalidBlockNumber);
    }
    let device = VolumeDevice { start, count: FS_BLOCKS, writable: true };
    let mut fs = VoryaelFs::mount(Cached::new(device))?;
    // The prepared image grants the user's desktop volume to this UID.
    fs.set_user(uid, uid);
    MOUNTS.lock().mount("/", true, Backend::Native(Box::new(fs)))
}
#[cfg(feature = "installer-media")]
pub(crate) fn prepare_profile(slot: usize) -> Result<(), FsError> {
    if slot > 1 { return Err(FsError::InvalidPath); }
    let device = VolumeDevice { start: FS_BASE_LBA + slot * FS_BLOCKS, count: FS_BLOCKS, writable: true };
    let mut fs = VoryaelFs::mount(Cached::new(device))?;
    fs.chmod("/", 0o700)?;
    fs.chown("/", 1000 + slot as u16, 1000 + slot as u16)?;
    fs.flush()
}
enum Backend {
    Native(Box<Native>),
    Foreign(Box<dyn FileSystem + Send>),
}
#[cfg(feature = "installed-system")]
pub(crate) fn mount_packages() -> Result<(), FsError> {
    // Keep an existing profile entry visible. The pkg command remains usable
    // even if the preferred mount name belongs to an older application.
    let mut mounts = MOUNTS.lock();
    let (root,path) = mounts.resolve("/packages", false)?;
    match root.fs().open(path) {
        Err(FsError::FileNotFound) => mounts.mount("/packages", false, Backend::Foreign(Box::new(crate::updater::PackageFs))),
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

#[cfg(feature="installed-system")]
pub(crate) enum Previous<'a>{Any,Missing,Snapshot(&'a [u8])}
/// Journaled foreground save, confined to the authenticated native mount.
/// A selected document cannot overwrite a change from another open tab.
#[cfg(feature="installed-system")]
pub(crate) fn save_document(path:&str,bytes:&[u8],previous:Previous)->Result<(),FsError>{
    let mut mounts=MOUNTS.lock();
    let (backend,name)=mounts.resolve(path,true)?;
    let Backend::Native(fs)=backend else{return Err(FsError::PermissionDenied)};
    match fs.resolve(name){
        Ok(id)=>{
            let (size,directory)=fs.stat(id)?;
            if directory || matches!(previous,Previous::Missing){return Err(FsError::InvalidPath)}
            if let Previous::Snapshot(old)=previous{
                if size!=old.len() as u64 || fs.read(id)?!=old{return Err(FsError::InvalidPath)}
            }
            fs.write(id,bytes)
        }
        Err(FsError::FileNotFound) if !matches!(previous,Previous::Snapshot(_)) => fs.create_with_data(name,bytes).map(|_|()),
        Err(e)=>Err(e)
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
    f: impl FnOnce(&mut VoryaelFs<Cached<VolumeDevice>>) -> Result<T, FsError>,
) -> Result<T, FsError> {
    let mut mounts = MOUNTS.lock();
    match mounts.resolve("/", true) {
        Ok((Backend::Native(fs), _)) => f(fs),
        _ => Err(FsError::InvalidMagicNumber),
    }
}

impl BlockDevice for VolumeDevice {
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
        _ => Err(FsError::InvalidPath),
    }
}

/// Mount the ext4 test partition and read a known file.
fn init_ext4() {
    let mut fs = match Ext4::mount(VolumeDevice::readonly(EXT4_BASE_LBA, EXT4_BLOCKS)) {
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
