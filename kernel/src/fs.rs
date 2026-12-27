//! Kernel filesystem integration over the selected block device.

use voryael_storage::BlockDevice;
use voryael_storage::ext4::Ext4;
use voryael_storage::fat32::Fat32;
use voryael_storage::ntfs::Ntfs;
use voryael_storage::{FsError, BLOCK_SIZE};

use crate::block;
use crate::diagnostics;
use alloc::boxed::Box;
use triomphe::Arc;
use crate::sync::SpinLock;
use voryael_storage::vfs::{AccountVolume, FileSystem, MountTable};

mod live;
mod lease;
mod document;
pub(crate) use document::Destination;
#[cfg(feature = "native-run")]
pub(crate) use document::Download;
#[cfg(feature = "installer-media")]
pub(crate) use live::ram as live;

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
            if let Ok((start, len)) = voryael_storage::partition::select(&mut disk, n) {
                entries.push((start,len));
                let _ = writeln!(result, "GPT {n}: start {start}, length {len} sectors");
            }
        }
    }
    if let Ok(info) = at("/", false, |fs, _| fs.info()) {
        let _ = writeln!(result, "Mounted account: {info}");
    }
    #[cfg(feature = "installed-system")]
    if let Ok(info) = system(|root| root.info()) {
        let _ = writeln!(result, "System: {info}");
    }
    (result,size,entries)
}
#[cfg(feature = "accounts")]
fn account_device(uid: u16, record: &[u8;512]) -> Result<VolumeDevice, FsError> {
    if !(1000..=1001).contains(&uid) {
        return Err(FsError::PermissionDenied);
    }
    let mut disk = VolumeDevice::readonly(0, block::capacity().ok_or(FsError::IoError)?);
    let slot = usize::from(uid - 1000);
    let (start, count) = {
        use voryael_storage::partition::install::Layout;
        let layout = crate::setup::account_layout(disk.count, record)?;
        Layout::validate_plan(&mut disk, Some(layout))?.profile(slot)?
    };
    Ok(VolumeDevice {
        start,
        count,
        writable: true,
    })
}

fn clock() -> i64 {
    crate::rtc::unix_seconds().unwrap_or(0) as i64
}

#[cfg(feature = "accounts")]
fn root_device() -> Result<VolumeDevice, FsError> {
    let mut disk = VolumeDevice::readonly(0, block::capacity().ok_or(FsError::IoError)?);
    let (start, count) = voryael_storage::partition::install::Layout::validate(&mut disk, None)?.root();
    Ok(VolumeDevice {
        start,
        count,
        writable: true,
    })
}

#[cfg(feature = "installer-media")]
pub(crate) fn prepare_system(
    uuid: [u8; 16], accounts: &[u8; 512], log: &[u8],
    service: impl FnMut() -> Result<(), FsError>,
) -> Result<(), FsError> {
    use voryael_storage::ext4::SystemRoot;
    SystemRoot::provision_with_log(root_device()?, uuid, accounts, clock, Some(log), service)
}

#[cfg(feature="installed-system")]
pub(crate) fn enroll(uuid:[u8;16],pending:&[u8;512],ready:&[u8;512]) -> Result<(),FsError> {
    let mut root = voryael_storage::ext4::SystemRoot::mount(root_device()?,uuid,clock)?;
    let result = root.enroll(pending,ready);
    root.finish()?;
    result
}

#[cfg(feature = "installed-system")]
static SYSTEM: crate::sync::SpinLock<Option<voryael_storage::ext4::SystemRoot>> =
    crate::sync::SpinLock::new(None);

#[cfg(feature = "installed-system")]
pub(crate) fn system<T>(
    op: impl FnOnce(&mut voryael_storage::ext4::SystemRoot) -> Result<T, FsError>,
) -> Result<T, FsError> {
    op(SYSTEM.lock().as_mut().ok_or(FsError::PermissionDenied)?)
}

#[cfg(feature = "installed-system")]
pub(crate) fn load_accounts(uuid: [u8; 16], locked: bool) -> Result<[u8; 512], FsError> {
    if locked {
        return system(|root| root.accounts());
    }
    // Login may be left idle indefinitely. Release cleanly before prompting.
    let mut root = voryael_storage::ext4::SystemRoot::mount(root_device()?, uuid, clock)?;
    let accounts = root.accounts()?;
    root.finish()?;
    Ok(accounts)
}

#[cfg(feature = "installed-system")]
pub(crate) fn mount_account(uid: u16, profile_uuid: [u8; 16], record: &[u8; 512]) -> Result<(), FsError> {
    let device = account_device(uid, record)?;
    let root = {
        let uuid = record[240..256].try_into().unwrap();
        let mut root = voryael_storage::ext4::SystemRoot::mount(root_device()?, uuid, clock)?;
        if root.accounts()? != *record {
            root.finish()?;
            return Err(FsError::PermissionDenied);
        }
        let profile =
            match voryael_storage::ext4::PrivateProfile::mount(device, profile_uuid, uid.into(), clock) {
                Ok(profile) => profile,
                Err(error) => {
                    root.finish()?;
                    return Err(error);
                }
            };
        if let Err(e) = attach("/", profile, Medium::Installed) {
            root.finish()?;
            return Err(e);
        }
        root
    };
    *SYSTEM.lock() = Some(root);
    Ok(())
}
#[cfg(feature = "installer-media")]
pub(crate) fn prepare_profile(
    slot: usize,
    uuid: [u8; 16],
    record: &[u8;512],
    checked: voryael_storage::partition::install::CheckedProfile,
    progress: impl FnMut(usize, usize) -> Result<(), FsError>,
) -> Result<(), FsError> {
    if slot > 1 {
        return Err(FsError::InvalidPath);
    }
    let device = account_device(1000 + slot as u16, record)?;
    if checked.partition() != (device.start, device.count) {
        return Err(FsError::InvalidBlockNumber);
    }
    voryael_storage::ext4::PrivateProfile::provision_checked(
        device,
        uuid,
        1000 + slot as u32,
        clock,
        checked,
        progress,
    )
}
#[derive(Clone, Copy)]
enum Medium {
    #[cfg(feature = "installed-system")]
    Installed,
    Developer,
    Ram,
    Usb,
    #[cfg(all(feature = "ext4-probe", not(feature = "accounts")))]
    Probe,
}

impl Medium {
    fn label(self) -> &'static str {
        match self {
            #[cfg(feature = "installed-system")]
            Self::Installed => "Installed disk",
            Self::Developer => "Developer disk",
            Self::Ram => "RAM (temporary)",
            Self::Usb => "USB (persistent)",
            #[cfg(all(feature = "ext4-probe", not(feature = "accounts")))]
            Self::Probe => "Test disk",
        }
    }

    #[cfg(feature = "native-run")]
    fn allows_paging(self) -> bool {
        match self {
            #[cfg(feature = "installed-system")]
            Self::Installed => true,
            Self::Developer => true,
            _ => false,
        }
    }
}

enum Backend {
    // Store the actual backing medium with its mount. A failed request for
    // persistence may have fallen back to RAM before Settings opens.
    Native(Box<dyn AccountVolume>, Medium),
    Foreign(Box<dyn FileSystem + Send>),
}
#[cfg(feature = "installed-system")]
pub(crate) fn mount_packages() -> Result<(), FsError> {
    // Keep an existing profile entry visible. The pkg command remains usable
    // even if the preferred mount name belongs to an older application.
    register("/packages", false, crate::updater::PackageFs)
}
impl Backend {
    fn fs(&mut self) -> &mut dyn FileSystem {
        match self {
            Self::Native(fs, _) => fs.as_mut(),
            Self::Foreign(fs) => fs.as_mut(),
        }
    }

    fn finish(self) -> Result<(), FsError> {
        match self {
            Self::Native(fs, _) => fs.unmount(),
            Self::Foreign(fs) => fs.unmount(),
        }
    }
}

// The registry lock protects names and flags only. A lookup clones a lease
// and releases the registry before waiting for this mount's transaction.
// Unmount first removes the name, then takes the backend under its own
// lock. Previously resolved requests either complete first or see revocation.
type Mount = lease::Lease<Backend>;
static MOUNTS: SpinLock<MountTable<Mount>> = SpinLock::new(MountTable::new());

static RECLAIMED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Payload retired, not necessarily whole physical frames: a partially
/// occupied allocator arena can still contain unrelated live objects.
pub(crate) fn reclaimed_bytes() -> usize {
    RECLAIMED.load(core::sync::atomic::Ordering::Relaxed)
}

/// Best-effort clean eviction. Never enter this from the allocator or
/// a fault stack. No allocation, disk I/O or wait for an active mount.
/// Clone just one lease at a time; a concurrent detach can defer a mount
/// to the next pass but cannot redirect a pending operation.
pub(crate) fn reclaim_clean() -> usize {
    if crate::cpu::pinned() || !crate::interrupt::interrupts_enabled() { return 0; }
    let mut bytes = 0;
    #[cfg(feature = "installed-system")]
    if let Some(guard) = SYSTEM.try_lock() {
        if let Some(root) = guard.as_ref() { bytes += root.reclaim_clean(); }
    }
    let count = MOUNTS.try_lock().map_or(0, |m| m.entries().count());
    for i in 0..count {
        let mount = MOUNTS.try_lock().and_then(|m| m.entries().nth(i).map(|(_, _, v)| v.clone()));
        let Some(mount) = mount else { break };
        let Some(mut slot) = mount.try_lock() else { continue };
        if let Some(backend) = slot.as_mut() { bytes += backend.fs().reclaim_clean(); }
    }
    RECLAIMED.fetch_add(bytes, core::sync::atomic::Ordering::Relaxed);
    bytes
}

fn attach(path: &'static str, profile: voryael_storage::ext4::PrivateProfile, medium: Medium)
    -> Result<(), FsError>
{
    let profile = crate::allocator::try_box(profile).map_err(|p| {
        p.finish().err().unwrap_or(FsError::IoError)
    })?;
    lease::register(Backend::Native(profile, medium),
        |mount| MOUNTS.lock().mount(path, true, mount), Backend::finish)
}

fn resolve(path: &str, write: bool) -> Result<(Mount, &str), FsError> {
    let mut mounts = MOUNTS.lock();
    let (mount, local) = mounts.resolve(path, write)?;
    Ok((Arc::clone(mount), local))
}

fn finish(mount: Mount) -> Result<(), FsError> {
    let backend = mount.lock().take().ok_or(FsError::FileNotFound)?;
    backend.finish()
}

#[cfg(feature="installer-media")]
pub(crate) fn has_mounts()->bool {
    MOUNTS.lock().entries().next().is_some()
}

pub(crate) fn at<T>(
    path: &str,
    write: bool,
    op: impl FnOnce(&mut dyn FileSystem, &str) -> Result<T, FsError>,
) -> Result<T, FsError> {
    let (mount, local) = resolve(path, write)?;
    let mut backend = mount.lock();
    op(backend.as_mut().ok_or(FsError::FileNotFound)?.fs(), local)
}
pub(crate) fn show_mounts() {
    let count = MOUNTS.lock().entries().count();
    for i in 0..count {
        let next = MOUNTS.lock().entries().nth(i).map(|(p, rw, _)| (p, rw));
        let Some((name, rw)) = next else { break };
        diagnostics::puts(name);
        diagnostics::println(if rw { " rw" } else { " ro" });
    }
}

pub(crate) fn account_label() -> &'static str {
    volume(|fs| Ok(fs.name()))
    .unwrap_or("Account storage")
}

pub(crate) fn list(path: &str) -> Result<alloc::vec::Vec<(alloc::string::String, bool)>, FsError> {
    let root = path.is_empty() || path == "/";
    let (volume, prefixes) = {
        let mut mounts = MOUNTS.lock();
        let volume = match mounts.resolve(path, false) {
            Ok((mount, local)) => Some((Arc::clone(mount), local)),
            Err(FsError::FileNotFound) if root => None,
            Err(e) => return Err(e),
        };
        let mut prefixes = alloc::vec::Vec::new();
        if root {
            prefixes.try_reserve_exact(mounts.entries().count()).map_err(|_| FsError::IoError)?;
            prefixes.extend(mounts.entries().filter_map(|(p, _, _)| (p != "/").then_some(&p[1..])));
        }
        (volume, prefixes)
    };
    let mut files = match volume {
        Some((mount, local)) => mount.lock().as_mut().ok_or(FsError::FileNotFound)?.fs().list(local)?,
        None => alloc::vec::Vec::new(),
    };
    for name in prefixes {
        if !files.iter().any(|(s, _)| s == name) {
            files.try_reserve(1).map_err(|_| FsError::IoError)?;
            let mut s = alloc::string::String::new();
            s.try_reserve_exact(name.len()).map_err(|_| FsError::IoError)?;
            s.push_str(name);
            files.push((s, true));
        }
    }
    Ok(files)
}

pub(crate) fn volume<T>(
    f: impl FnOnce(&mut dyn AccountVolume) -> Result<T, FsError>,
) -> Result<T, FsError> {
    account_mount(|fs, _| f(fs))
}

pub(crate) fn account_mount<T>(
    f: impl FnOnce(&mut dyn AccountVolume, &'static str) -> Result<T, FsError>,
) -> Result<T, FsError> {
    account_lease()?.apply(f)
}

/// Pin the identity of a particular account mount across deferred work.
/// Removing and reusing its path cannot redirect an existing grant.
#[derive(Clone)]
pub(crate) struct AccountLease(Mount);

pub(crate) fn account_lease() -> Result<AccountLease, FsError> {
    #[cfg(all(feature = "ext4-probe", not(feature = "accounts")))]
    let path = if crate::limine::cmdline()
        .split_ascii_whitespace()
        .any(|a| a == "volume=ext4-qa")
    {
        "/ext4"
    } else {
        "/"
    };
    #[cfg(any(not(feature = "ext4-probe"), feature = "accounts"))]
    let path = "/";
    let Ok((mount, "")) = resolve(path, true) else { return Err(FsError::InvalidMagicNumber) };
    Ok(AccountLease(mount))
}

impl AccountLease {
    /// A fallback to RAM, a removable profile or an inspection mount
    /// must never silently become a paging device.
    #[cfg(feature = "native-run")]
    pub(crate) fn allows_paging(&self) -> bool {
        matches!(&*self.0.lock(), Some(Backend::Native(_, medium)) if medium.allows_paging())
    }

    pub(crate) fn apply<T>(
        &self,
        f: impl FnOnce(&mut dyn AccountVolume, &'static str) -> Result<T, FsError>,
    ) -> Result<T, FsError> {
        let mut guard = self.0.lock();
        match guard.as_mut() {
            Some(Backend::Native(fs, medium)) => f(fs.as_mut(), medium.label()),
            None => Err(FsError::FileNotFound),
            _ => Err(FsError::InvalidMagicNumber),
        }
    }
}

/// Boot-only test: a sparse RAM volume must own the bytes that survive the
/// writing process. Retire that volume too before measuring physical leaks.
/// The real namespace is preserved throughout, including its original lease.
#[cfg(all(feature = "native-run", not(feature = "installed-system")))]
pub(crate) fn test_account<T>(run: impl FnOnce() -> T) -> T {
    use core::sync::atomic::{AtomicU8, AtomicU32, Ordering::*};
    use crate::{smp, timer};
    let original = account_lease().unwrap();
    let saved = core::mem::replace(&mut *MOUNTS.lock(), MountTable::new());
    live::ram().unwrap();
    let ephemeral = account_lease().unwrap();
    let before = smp::completions();
    let result = run();
    smp::drain();
    let completed = smp::completions() - before;
    let (stale, download) = document::exercise();
    // Keep an outstanding paging handle through detach. Only this test
    // accesses the storage API directly on RAM; the real pager rejects it.
    let paging = ephemeral.apply(|vol, _| {
        let file = vol.create_swap()?;
        vol.write_swap(&file, 0, &[0x35; 4096])?;
        Ok(file)
    }).unwrap();
    if smp::online_mask() & 2 != 0 {
        // Keep the second workload off the saved account. Even a root
        // lookup there could publish a grant backed by a worker's arena.
        let scratch = voryael_storage::live::temporary(clock).unwrap();
        let backend = Backend::Native(crate::allocator::try_box(scratch).ok().unwrap(), Medium::Ram);
        let scratch = AccountLease(Arc::try_new(SpinLock::new(Some(backend))).ok().unwrap());
        let held = ephemeral.clone();
        let phase = Arc::try_new(AtomicU8::new(0)).expect("test phase");
        let peer = phase.clone();
        let start = timer::ticks();
        assert!(smp::defer(move || {
            held.apply(|_, _| {
                peer.store(1, Release);
                while peer.load(Acquire) == 1 {
                    assert!(timer::ticks().wrapping_sub(start) < 300);
                    core::hint::spin_loop();
                }
                Ok(())
            }).unwrap();
        }));
        while phase.load(Acquire) == 0 {
            assert!(timer::ticks().wrapping_sub(start) < 300);
            core::hint::spin_loop();
        }
        // The registry and the original backend must both remain usable
        // while the AP owns the test volume's transaction lock.
        let current = account_lease().unwrap();
        assert!(Arc::ptr_eq(&current.0, &ephemeral.0));
        original.apply(|vol, _| Ok(vol.name())).unwrap();
        // The first worker is still inside the private mount. Exercise
        // every other deep stack with a journaled file on the second RAM
        // volume. Hold workers outside that mount lock until all arrived.
        let workers = smp::io_cpus();
        let seen = Arc::try_new(AtomicU32::new(0)).expect("test mask");
        let other = workers & smp::available_mask();
        assert_eq!((workers ^ other).count_ones(), 1);
        for _ in 0..other.count_ones() {
            let (lease, peer, arrivals) = (scratch.clone(), phase.clone(), seen.clone());
            assert!(smp::defer(move || {
                let slot = crate::cpu::slot();
                let name = alloc::format!("writer{slot}");
                lease.apply(|vol, _| {
                    let id = vol.create_with_data(&name, &[slot as u8; 4096])?;
                    assert_eq!(vol.stat(id)?, (4096, false));
                    Ok(())
                }).unwrap();
                let bit = 1 << slot;
                assert_eq!(arrivals.fetch_or(bit, Release) & bit, 0);
                while peer.load(Acquire) == 1 {
                    assert!(timer::ticks().wrapping_sub(start) < 300);
                    core::hint::spin_loop();
                }
            }));
        }
        while seen.load(Acquire) != other {
            assert!(timer::ticks().wrapping_sub(start) < 300);
            core::hint::spin_loop();
        }
        assert_eq!(workers & smp::available_mask(), 0);
        assert!(!smp::defer(|| panic!("occupied worker reused")));
        // Pressure on the BSP must skip the active transaction.
        assert_eq!(reclaim_clean(), 0);
        phase.store(2, Release);
        smp::drain();
        assert_eq!(smp::available_mask(), smp::online_mask());
        scratch.apply(|vol, _| {
            vol.reclaim_clean();
            for slot in 1..crate::cpu::LIMIT {
                if other & (1 << slot) == 0 { continue; }
                let id = vol.resolve_unique(&alloc::format!("writer{slot}"))?;
                assert_eq!(vol.contents(id)?, [slot as u8; 4096]);
            }
            Ok(())
        }).unwrap();
        finish(scratch.0).unwrap();
        diagnostics::record(format_args!("[io] concurrent workers={} drained\n", workers.count_ones()), false);
    }
    let bytes = reclaim_clean();
    assert!(bytes > 0 && reclaim_clean() == 0);
    ephemeral.apply(|vol, _| vol.resolve("").map(|_| ())).unwrap();
    diagnostics::println(&alloc::format!("[memory] released {bytes} clean ext4 bytes; remapped root"));
    let retired = core::mem::replace(&mut *MOUNTS.lock(), saved);
    for (name, mount) in retired.into_mounts() {
        assert_eq!(name, "/");
        finish(mount).unwrap();
    }
    assert!(matches!(ephemeral.apply(|_, _| Ok(())), Err(FsError::FileNotFound)));
    assert!(Arc::ptr_eq(&account_lease().unwrap().0, &original.0));
    // Never attempt a test write on the saved mount. Use a second private
    // RAM mount, with the same pathname and contents, to check revocation.
    let saved = core::mem::replace(&mut *MOUNTS.lock(), MountTable::new());
    live::ram().unwrap();
    let mut stale = stale;
    volume(|vol| {
        let id = vol.create_with_data("selected", b"bytes")?;
        assert!(vol.read_swap(&paging, 0, &mut [0; 4096]).is_err());
        assert!(vol.write_swap(&paging, 0, &[0; 4096]).is_err());
        assert_eq!(vol.contents(id)?, b"bytes");
        Ok(())
    }).unwrap();
    assert!(stale.save(Some(b"bytes"), b"invalid").is_err());
    assert!(download.save("unexpected", b"remounted").is_err());
    volume(|vol| {
        assert!(matches!(vol.resolve("Downloads"), Err(FsError::FileNotFound)));
        let id = vol.resolve("selected")?;
        assert_eq!(vol.contents(id)?, b"bytes");
        Ok(())
    }).unwrap();
    let retired = core::mem::replace(&mut *MOUNTS.lock(), saved);
    for (name, mount) in retired.into_mounts() {
        assert_eq!(name, "/");
        finish(mount).unwrap();
    }
    assert!(Arc::ptr_eq(&account_lease().unwrap().0, &original.0));
    diagnostics::println("[io] stale documents and detached paging leases refused");
    diagnostics::println(&alloc::format!("[io] mount revocation passed; AP requests={completed}"));
    result
}

impl BlockDevice for VolumeDevice {
    fn read_blocks(&mut self, first: usize, out: &mut [[u8; BLOCK_SIZE]]) -> Result<(), FsError> {
        let end = first.checked_add(out.len()).filter(|&n| n <= self.count)
            .ok_or(FsError::InvalidBlockNumber)?;
        if out.is_empty() { return Ok(()); }
        self.lba(end - 1)?;
        block::read_many(self.lba(first)?, out).map_err(|_| FsError::IoError)
    }

    fn write_blocks(&mut self, first: usize, data: &[[u8; BLOCK_SIZE]]) -> Result<(), FsError> {
        if !self.writable { return Err(FsError::PermissionDenied); }
        let end = first.checked_add(data.len()).filter(|&n| n <= self.count)
            .ok_or(FsError::InvalidBlockNumber)?;
        if data.is_empty() { return Ok(()); }
        self.lba(end - 1)?;
        block::write_many(self.lba(first)?, data).map_err(|_| FsError::IoError)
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

impl voryael_storage::ext4::DurableDevice for VolumeDevice {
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

#[cfg(all(feature = "ext4-probe", not(feature = "accounts")))]
fn qualification_mount(mut dev: VolumeDevice) -> Result<(), FsError> {
    // Test kernels require an exact UUID and a whole, size-bound QA export.
    // Keep old 32 MiB fixtures usable without an explicit sector count.
    let mut ids = crate::limine::cmdline()
        .split_ascii_whitespace()
        .filter_map(|s| s.strip_prefix("ext4-uuid="));
    let id = ids.next().ok_or(FsError::InvalidPath)?;
    if ids.next().is_some()
        || id.len() != 32
        || !id.is_ascii()
        || dev.start != 0
        || !qualification_size(dev.count)
    {
        return Err(FsError::InvalidPath);
    }
    let mut uuid = [0; 16];
    for (i, b) in uuid.iter_mut().enumerate() {
        *b = u8::from_str_radix(&id[i * 2..i * 2 + 2], 16).map_err(|_| FsError::InvalidPath)?;
    }
    dev.writable = true;
    let profile = voryael_storage::ext4::PrivateProfile::mount(dev, uuid, 1000, || {
        crate::rtc::unix_seconds().unwrap_or(0) as i64
    })?;
    attach("/ext4", profile, Medium::Probe)?;
    diagnostics::println("[fs] mounted /ext4 rw");
    Ok(())
}

pub(crate) fn unmount_external(path: &str) -> Result<(), FsError> {
    if !matches!(path, "/ext4" | "/fat32" | "/ntfs") {
        return Err(FsError::PermissionDenied);
    }
    let volume = MOUNTS.lock().detach(path)?;
    finish(volume)
}

/// At the desktop suspend boundary no new mount or request can be
/// published. Keep leases valid and drop the registry before each flush.
pub(crate) fn sync_writable() -> Result<usize, FsError> {
    let count = MOUNTS.lock().entries().count();
    let mut synced = 0;
    for i in 0..count {
        let mount = MOUNTS.lock().entries().nth(i)
            .map(|(_, rw, v)| rw.then(|| v.clone())).ok_or(FsError::FileNotFound)?;
        if let Some(mount) = mount {
            let mut slot = mount.lock();
            slot.as_mut().ok_or(FsError::FileNotFound)?.fs().sync()?;
            synced += 1;
        }
    }
    #[cfg(feature = "installed-system")]
    {
        system(|root| root.sync())?;
        synced += 1;
    }
    Ok(synced)
}

/// Retire the mounted namespaces while the controllers can still flush.
pub(crate) fn shutdown() {
    let volumes = core::mem::replace(&mut *MOUNTS.lock(), MountTable::new());
    for (name, volume) in volumes.into_mounts().rev() {
        if let Err(e) = finish(volume) {
            diagnostics::record(format_args!("[fs] unmount {name} failed: {e}\n"), true);
        }
    }
    #[cfg(feature = "installed-system")]
    let system = SYSTEM.lock().take();
    #[cfg(feature = "installed-system")]
    if let Some(root) = system {
        if let Err(e) = root.finish() {
            diagnostics::record(format_args!("[fs] system unmount failed: {e}\n"), true);
        }
    }
}

/// Foreign mounts require explicit routing. Otherwise use the Live profile.
pub fn init() {
    let args = crate::limine::cmdline();
    let mut requested = args
        .split_ascii_whitespace()
        .filter_map(|s| s.strip_prefix("volume="));
    if let Some(kind) = requested.next() {
        let explicit = args
            .split_ascii_whitespace()
            .any(|s| s.starts_with("disk="));
        if !explicit || requested.next().is_some()
            || args.split_ascii_whitespace().any(|s| s.starts_with("persist="))
            || mount_selected(kind).is_err() {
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
    live::start(args);
}

fn register(
    path: &'static str,
    rw: bool,
    fs: impl FileSystem + Send + 'static,
) -> Result<(), FsError> {
    let fs = crate::allocator::try_box(fs).map_err(|mut fs| {
        fs.sync().err().unwrap_or(FsError::IoError)
    })?;
    lease::register(Backend::Foreign(fs), |mount| publish_foreign(path, rw, mount), Backend::finish)
}

fn publish_foreign(path: &'static str, rw: bool, foreign: Mount) -> Result<(), FsError> {
    match resolve(path, false) {
        Ok((mount, local)) => {
            let mut lease = mount.lock();
            let Some(Backend::Native(root, _)) = lease.as_mut() else { return Err(FsError::InvalidPath) };
            match root.resolve(local) {
                Err(FsError::FileNotFound) => {}
                Ok(_) => return Err(FsError::InvalidPath),
                Err(e) => return Err(e),
            }
            // Hold the parent transaction through publication. Never
            // acquire a mount lock while owning the registry lock.
            let mut mounts = MOUNTS.lock();
            let (current, name) = mounts.resolve(path, false)?;
            if !Arc::ptr_eq(current, &mount) || name != local { return Err(FsError::InvalidPath); }
            mounts.mount(path, rw, foreign)?;
        }
        Err(FsError::FileNotFound) => {
            #[cfg(feature = "installed-system")]
            if path == "/packages" { return Err(FsError::FileNotFound); }
            let mut mounts = MOUNTS.lock();
            if mounts.resolve(path, false).is_ok() { return Err(FsError::InvalidPath); }
            mounts.mount(path, rw, foreign)?;
        }
        Err(e) => return Err(e),
    }
    diagnostics::puts("[fs] mounted ");
    diagnostics::puts(path);
    diagnostics::println(if rw { " rw" } else { " ro" });
    Ok(())
}
fn mount_selected(kind: &str) -> Result<(), FsError> {
    let count = block::capacity()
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
        let (start, len) = voryael_storage::partition::select(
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
        #[cfg(all(feature = "ext4-probe", not(feature = "accounts")))]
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

#[cfg(all(feature = "ext4-probe", not(feature = "accounts")))]
fn qualification_size(sectors: usize) -> bool {
    let mut sizes = crate::limine::cmdline().split_ascii_whitespace()
        .filter_map(|s| s.strip_prefix("ext4-qa-sectors="));
    let expected = match sizes.next() {
        Some("32768") => 32_768,
        None | Some("65536") => 65_536,
        Some("131072") => 131_072,
        _ => return false,
    };
    sizes.next().is_none() && sectors == expected
}
