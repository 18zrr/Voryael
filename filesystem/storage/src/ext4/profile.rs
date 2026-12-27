//! A private account tree. This type owns the mount: only its trusted
//! creator chooses the UID, volume UUID and clock. No UID comes from a path.
use super::{DurableDevice, Sectors};
use crate::{
    vfs::{AccountVolume, Edit, FileIdentity, FileSystem, SelectedFile, Space, SwapFile, VfsFile},
    FsError,
};
use alloc::{boxed::Box, collections::VecDeque, string::String, sync::Arc, vec::Vec};
use core::{fmt::Write, sync::atomic::{AtomicU32, Ordering}};
use triomphe::Arc as Lease;
use voryael_ext4::{
    inode::{Inode, InodeFlags},
    runtime::Runtime,
    Filesystem, InodeRef, Superblock,
};

struct Session {
    uid: u32,
    clock: fn() -> i64,
    generation: AtomicU32,
}
impl Runtime for Session {
    fn new_owner(&self) -> (u32, u32) {
        (self.uid, self.uid)
    }
    fn now_unix_seconds(&self) -> i64 {
        (self.clock)()
    }
    fn next_inode_generation(&self) -> u32 {
        self.generation.fetch_add(1, Ordering::Relaxed)
    }
}

const READ: u16 = 0o400;
const WRITE: u16 = 0o200;
const SEARCH: u16 = 0o100;
// Never reuse a grant across two profiles or across a detach/remount.
static NEXT_GRANT: AtomicU32 = AtomicU32::new(1);
type Result<T> = core::result::Result<T, FsError>;
fn next_grant() -> Result<u32> {
    NEXT_GRANT
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| FsError::IoError)
}

struct Grant {
    token: u32,
    path: String,
    file: InodeRef,
}
const MAX_GRANTS: usize = 128;

fn copy_text(text: &str) -> Result<String> {
    let mut owned = String::new();
    owned.try_reserve_exact(text.len()).map_err(|_| FsError::IoError)?;
    owned.push_str(text);
    Ok(owned)
}

fn buffer(len: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    data.try_reserve_exact(len).map_err(|_| FsError::IoError)?;
    data.resize(len, 0);
    Ok(data)
}
struct Paging {
    name: String,
    file: InodeRef,
    owner: Lease<()>,
}

// Only this reserved, versioned format is eligible for crash cleanup. The
// remainder of the first block must be zero. Encryption keys, nonces and
// tags never enter the header. Generation zero is valid on clockless mounts.
const PAGING_PREFIX: &str = ".voryael-swap-v1-";
const PAGE: usize = 4096;
const SLOTS: usize = 32768;

fn paging_header(uuid: [u8; 16], uid: u32, file: InodeRef, id: u32) -> [u8; 40] {
    let mut tag = [0; 40];
    tag[..8].copy_from_slice(b"VORSWAP1");
    tag[8..24].copy_from_slice(&uuid);
    tag[24..28].copy_from_slice(&uid.to_le_bytes());
    tag[28..32].copy_from_slice(&file.ino.to_le_bytes());
    tag[32..36].copy_from_slice(&file.generation.unwrap().to_le_bytes());
    tag[36..].copy_from_slice(&id.to_le_bytes());
    tag
}

pub struct PrivateProfile {
    fs: Filesystem,
    mount: u32,
    uid: u32,
    root: InodeRef,
    grants: VecDeque<Grant>,
    paging: Vec<Paging>,
    paging_checked: bool,
    quarantined: bool,
}

impl PrivateProfile {
    /// Format an exclusively owned, blank Live device and reopen it through
    /// a fresh cache. Only RAM and the new-file image builder call this.
    pub fn fresh_live<B: DurableDevice + 'static>(
        device: B,
        uuid: [u8; 16],
        clock: fn() -> i64,
    ) -> Result<Self> {
        let dev = Self::provision_device(device, uuid, 1000, clock, None, |_, _| Ok(()))?;
        Self::open_tree(dev, uuid, 1000, clock)
    }

    /// Only for a blank, independently bounded account partition. The caller
    /// publishes the UUID in the account record after successful cold readback.
    pub fn provision<B: DurableDevice + 'static>(
        device: B,
        uuid: [u8; 16],
        uid: u32,
        clock: fn() -> i64,
    ) -> Result<()> {
        Self::provision_with_progress(device, uuid, uid, clock, |_, _| Ok(()))
    }

    pub fn provision_with_progress<B: DurableDevice + 'static>(
        device: B,
        uuid: [u8; 16],
        uid: u32,
        clock: fn() -> i64,
        progress: impl FnMut(usize, usize) -> Result<()>,
    ) -> Result<()> {
        Self::provision_device(device, uuid, uid, clock, None, progress).map(drop)
    }

    /// Consume the installer's preflight without scanning the partition a
    /// second time. All writes remain confined to the checked ranges.
    pub fn provision_checked<B: DurableDevice + 'static>(
        device: B,
        uuid: [u8; 16],
        uid: u32,
        clock: fn() -> i64,
        checked: crate::partition::install::CheckedProfile,
        progress: impl FnMut(usize, usize) -> Result<()>,
    ) -> Result<()> {
        Self::provision_device(device, uuid, uid, clock, Some(checked), progress).map(drop)
    }

    fn provision_device<B: DurableDevice + 'static>(
        device: B,
        uuid: [u8; 16],
        uid: u32,
        clock: fn() -> i64,
        checked: Option<crate::partition::install::CheckedProfile>,
        mut progress: impl FnMut(usize, usize) -> Result<()>,
    ) -> Result<Arc<Sectors<B>>> {
        if !(1000..=1001).contains(&uid) || uuid == [0; 16] {
            return Err(FsError::PermissionDenied);
        }
        let mut table_sectors = 0;
        let dev = if let Some(plan) = checked {
            if plan.partition().1 != device.block_count() {
                return Err(FsError::InvalidBlockNumber);
            }
            let mut dev = Sectors::exclusive(device)?;
            dev.installation = Some(plan);
            voryael_ext4::mkfs::format_verified(&dev, "Voryael", uuid, |done, total| {
                table_sectors = total / 512;
                progress(done / 512, total / 512).map_err(|_| voryael_ext4::Error::Io("progress"))
            })?;
            Arc::new(dev)
        } else {
            Self::format_blank(device, uuid, "Voryael", &mut progress)?
        };
        let mut service = || {
            if table_sectors != 0 {
                progress(table_sectors, table_sectors)?;
            }
            Ok::<_, FsError>(())
        };
        let session = Arc::new(Session {
            uid,
            clock,
            generation: AtomicU32::new(clock() as u32),
        });
        let fs = Filesystem::mount_with_runtime(dev.clone(), session)?;
        service()?;
        fs.apply_mkdir("/profile", 0o700)?;
        service()?;
        fs.finish()?;
        service()?;
        // Discard the writer and its cache before rereading the partition.
        let fs = Filesystem::mount_recovering(dev.clone())?;
        service()?;
        let root = fs.stat_ino(fs.lookup_at(2u32, b"profile")?)?;
        if fs.sb.uuid != uuid
            || !root.is_dir()
            || (root.uid, root.gid, root.mode & 0o7777) != (uid, uid, 0o700)
        {
            return Err(FsError::IoError);
        }
        fs.finish()?;
        Ok(dev)
    }

    fn format_blank<B: DurableDevice + 'static>(
        mut device: B,
        uuid: [u8; 16],
        label: &str,
        mut progress: impl FnMut(usize, usize) -> Result<()>,
    ) -> Result<Arc<Sectors<B>>> {
        let sectors = device.block_count();
        if !(32768..=crate::partition::install::MAX_SECTORS).contains(&sectors)
            || sectors % 2048 != 0
        {
            return Err(FsError::InvalidBlockNumber);
        }
        for start in (0..sectors).step_by(2048) {
            progress(start, sectors)?;
            if !device.is_blank(start..start + 2048)? {
                return Err(FsError::InvalidMagicNumber);
            }
        }
        let dev = Arc::new(Sectors::exclusive(device)?);
        voryael_ext4::mkfs::format_verified(dev.as_ref(), label, uuid, |_, _| Ok(()))?;
        Ok(dev)
    }

    /// Mounted only on an exclusively owned, pre-provisioned volume.
    pub fn mount<B: DurableDevice + 'static>(
        device: B,
        expected: [u8; 16],
        uid: u32,
        clock: fn() -> i64,
    ) -> Result<Self> {
        if !(1000..=1001).contains(&uid) {
            return Err(FsError::PermissionDenied);
        }
        Self::open_tree(Arc::new(Sectors::exclusive(device)?), expected, uid, clock)
    }

    fn open_tree<B: DurableDevice + 'static>(
        dev: Arc<Sectors<B>>,
        expected: [u8; 16],
        uid: u32,
        clock: fn() -> i64,
    ) -> Result<Self> {
        let sb = Superblock::read(dev.as_ref())?;
        if expected == [0; 16]
            || sb.uuid != expected
            || (uid == 0 && (sb.volume_name != "VoryaelRoot" || sb.blocks_count != 4096))
            || !(4096..=voryael_ext4::MAX_PROFILE_BLOCKS).contains(&sb.blocks_count)
            || sb.blocks_count % 256 != 0
            || sb.inodes_count > voryael_ext4::MAX_PROFILE_INODES
            || sb.blocks_count * 4096 != super::ByteDevice::size_bytes(dev.as_ref())
        {
            return Err(FsError::PermissionDenied);
        }
        let session = Arc::new(Session {
            uid,
            clock,
            generation: AtomicU32::new(clock() as u32),
        });
        let mount = next_grant()?;
        let fs = Filesystem::mount_with_runtime(dev, session)?;
        let (root, mode) = if uid == 0 {
            (2, 0o755)
        } else {
            (fs.lookup_at(2u32, b"profile")?, 0o700)
        };
        let inode = fs.stat_ino(root)?;
        if !inode.is_dir() || inode.uid != uid || inode.gid != uid || inode.mode & 0o7777 != mode {
            fs.finish()?;
            return Err(FsError::PermissionDenied);
        }
        Ok(Self {
            fs,
            mount,
            uid,
            root: InodeRef::new(root, inode.generation),
            grants: VecDeque::new(),
            paging: Vec::new(),
            paging_checked: false,
            quarantined: false,
        })
    }

    fn ready(&self) -> Result<()> {
        if self.quarantined {
            return Err(FsError::IoError);
        }
        Ok(self.fs.check_writable()?)
    }

    fn revoke_tree(&mut self, path: &str) {
        let path = path.trim_matches('/');
        self.grants.retain(|g| {
            g.path != path
                && !g
                    .path
                    .strip_prefix(path)
                    .is_some_and(|tail| tail.starts_with('/'))
        });
    }

    fn validate(&self, inode: &Inode, need: u16) -> Result<()> {
        // More restrictive than a shared Unix tree: private volumes must
        // never grant access via a hard link to another owner's file.
        if inode.uid != self.uid
            || inode.gid != self.uid
            || inode.mode & need != need
            || (inode.is_file()
                && (inode.links_count == 0 || (self.uid == 0 && inode.links_count != 1)))
            || inode.mode & 0o7000 != 0
            || inode.file_acl != 0
            || inode.flags & !InodeFlags::EXTENTS.bits() != 0
            || !(inode.is_file() || inode.is_dir() || (self.uid != 0 && inode.is_symlink()))
        {
            return Err(FsError::PermissionDenied);
        }
        if inode.is_dir() && inode.size > 1024 * 1024 {
            return Err(FsError::IoError);
        }
        Ok(())
    }

    fn component(name: &str) -> Result<()> {
        if name.len() > 255 || matches!(name, "" | "." | "..") || name.contains(['/', '\0']) {
            return Err(FsError::InvalidPath);
        }
        Ok(())
    }

    fn walk(&self, path: &str, need: u16) -> Result<(InodeRef, Inode)> {
        self.walk_from(self.root, path, need, true, 12)
    }

    fn entry(&self, path: &str) -> Result<(InodeRef, Inode)> {
        self.walk_from(self.root, path, 0, false, 12)
    }

    fn walk_from(
        &self,
        mut current: InodeRef,
        path: &str,
        need: u16,
        follow: bool,
        links_left: u8,
    ) -> Result<(InodeRef, Inode)> {
        self.ready()?;
        if path.len() > 1024 || path.contains("//") {
            return Err(FsError::InvalidPath);
        }
        let mut attr = self.fs.stat_ino(current)?;
        let mut rest = path.trim_matches('/');
        while !rest.is_empty() {
            let (part, tail) = rest.split_once('/').unwrap_or((rest, ""));
            rest = tail;
            Self::component(part)?;
            self.validate(&attr, SEARCH)?;
            if !attr.is_dir() {
                return Err(FsError::InvalidPath);
            }
            let child = self.fs.lookup_at(current, part.as_bytes())?;
            attr = self.fs.stat_ino(child)?;
            if attr.is_symlink() && (follow || !rest.is_empty()) {
                self.validate(&attr, 0)?;
                if links_left == 0 || !(1..=1024).contains(&attr.size) {
                    return Err(FsError::InvalidPath);
                }
                let bytes = self
                    .fs
                    .read_link_ino(InodeRef::new(child, attr.generation))?;
                let target = core::str::from_utf8(&bytes).map_err(|_| FsError::InvalidPath)?;
                // Never let ext4 resolve an absolute path, traverse '..',
                // or restart in the system namespace behind the VFS.
                if target.is_empty() || target.starts_with('/') || target.ends_with('/') {
                    return Err(FsError::InvalidPath);
                }
                if rest.is_empty() {
                    return self.walk_from(current, target, need, follow, links_left - 1);
                }
                let mut path = String::new();
                path.try_reserve_exact(target.len() + 1 + rest.len()).map_err(|_| FsError::IoError)?;
                path.push_str(target);
                path.push('/');
                path.push_str(rest);
                return self.walk_from(current, &path, need, follow, links_left - 1);
            }
            current = InodeRef::new(child, attr.generation);
        }
        self.validate(&attr, need)?;
        Ok((current, attr))
    }

    fn remember(&mut self, path: &str, file: InodeRef) -> Result<u32> {
        let path = path.trim_matches('/');
        if let Some(grant) = self
            .grants
            .iter()
            .find(|g| g.path == path && g.file == file)
        {
            return Ok(grant.token);
        }
        let reservation = self.reserve_grant(path)?;
        Ok(self.publish_grant(reservation, file))
    }

    // Keep every live lookup intact until the incoming owner is ready.
    // Creation reserves the same metadata before mutating the journal.
    fn reserve_grant(&mut self, path: &str) -> Result<(u32, String)> {
        if path.len() > 1024 {
            return Err(FsError::InvalidPath);
        }
        let name = copy_text(path.trim_matches('/'))?;
        if self.grants.len() < MAX_GRANTS {
            self.grants.try_reserve(1).map_err(|_| FsError::IoError)?;
        }
        Ok((next_grant()?, name))
    }

    fn publish_grant(&mut self, (token, path): (u32, String), file: InodeRef) -> u32 {
        if self.grants.len() == MAX_GRANTS {
            self.grants.pop_front();
        }
        self.grants.push_back(Grant { token, path, file });
        token
    }

    fn create_entry(&mut self, path: &str, data: Option<&[u8]>) -> Result<u32> {
        let reservation = self.reserve_grant(path)?;
        let (dir, name) = self.parent(path, true)?;
        let ino = match data {
            Some(bytes) => self.fs.create_with_data_at(dir, name, 0o600, bytes)?,
            None => self.fs.apply_mkdir_at(dir, name, 0o700)?,
        };
        let attr = self.fs.stat_ino(ino)?;
        self.validate(&attr, 0)?;
        Ok(self.publish_grant(reservation, InodeRef::new(ino, attr.generation)))
    }

    fn granted(&self, token: u32, need: u16) -> Result<(InodeRef, Inode)> {
        let grant = self
            .grants
            .iter()
            .find(|g| g.token == token)
            .ok_or(FsError::PermissionDenied)?;
        let (id, attr) = self.walk(&grant.path, need)?;
        if grant.file != id {
            return Err(FsError::FileNotFound);
        }
        Ok((id, attr))
    }

    fn unique(&self, path: &str) -> Result<(InodeRef, Inode)> {
        let (id, attr) = self.walk_from(self.root, path, 0, true, 0)?;
        if attr.is_file() && attr.links_count != 1 {
            return Err(FsError::PermissionDenied);
        }
        Ok((id, attr))
    }

    fn file_identity(&self, file: InodeRef) -> Result<FileIdentity> {
        Ok(FileIdentity {
            mount: self.mount,
            inode: file.ino,
            generation: file.generation.ok_or(FsError::IoError)?,
        })
    }

    // The walk checks search permission, owners, flags and link policy.
    // Keep the result private to this operation: another mount operation
    // may replace a component, change permissions or add a hard link.
    fn selected(&self, file: SelectedFile<'_>, need: u16) -> Result<(InodeRef, Inode)> {
        let (id, attr) = self.unique(file.path)?;
        if self.file_identity(id)? != file.expected {
            return Err(FsError::FileNotFound);
        }
        if !attr.is_file() || attr.mode & need != need {
            return Err(FsError::PermissionDenied);
        }
        Ok((id, attr))
    }

    fn read_bytes(&self, token: u32, at: u64, limit: usize, partial: bool) -> Result<Vec<u8>> {
        let (id, attr) = self.granted(token, READ)?;
        self.read_file(id, &attr, at, limit, partial)
    }

    fn read_file(&self, id: InodeRef, attr: &Inode, at: u64, limit: usize, partial: bool) -> Result<Vec<u8>> {
        if !attr.is_file() || limit > 8 << 20 || (!partial && attr.size > limit as u64) {
            return Err(FsError::PermissionDenied);
        }
        let mut data = buffer(attr.size.saturating_sub(at).min(limit as u64) as usize)?;
        if !data.is_empty() && self.fs.read_ino(id, at, &mut data)? != data.len() {
            return Err(FsError::IoError);
        }
        Ok(data)
    }

    fn write_at(&self, id: InodeRef, attr: &Inode, at: u64, data: &[u8]) -> Result<()> {
        let end = at.checked_add(data.len() as u64).ok_or(FsError::InvalidPath)?;
        if !attr.is_file()
            || !attr.has_extents()
            || data.len() > 256 * 1024
            || end > self.fs.max_file_size_ino(id.ino)?
        {
            return Err(FsError::InvalidPath);
        }
        if !data.is_empty() && self.fs.apply_pwrite_ino(id, at, data)? != attr.size.max(end) {
            return Err(FsError::IoError);
        }
        Ok(())
    }

    fn resize_file(&self, id: InodeRef, attr: &Inode, size: u64) -> Result<()> {
        if !attr.is_file() || !attr.has_extents() {
            return Err(FsError::InvalidPath);
        }
        self.fs.apply_truncate_ino(id, size)?;
        Ok(())
    }

    fn parent<'a>(&self, path: &'a str, modify: bool) -> Result<(InodeRef, &'a [u8])> {
        if path.len() > 1024 || path.contains("//") {
            return Err(FsError::InvalidPath);
        }
        let (parent, base) = path.rsplit_once('/').unwrap_or(("", path));
        Self::component(base)?;
        let (dir, attr) = self.walk(parent, SEARCH | if modify { WRITE } else { 0 })?;
        if !attr.is_dir() {
            return Err(FsError::InvalidPath);
        }
        Ok((dir, base.as_bytes()))
    }

    fn replace(&self, id: InodeRef, attr: Inode, data: &[u8]) -> Result<()> {
        if data.len() > 2 << 20 {
            return Err(FsError::DiskFull);
        }
        if !attr.is_file() || !attr.has_extents() {
            return Err(FsError::InvalidPath);
        }
        self.fs.replace_inode(id, data)?;
        Ok(())
    }

    fn paging_attributes(&self, attr: &Inode) -> bool {
        self.validate(attr, READ | WRITE).is_ok()
            && attr.is_file() && attr.links_count == 1 && attr.mode & 0o777 == 0o600
            && attr.has_extents() && attr.size.is_multiple_of(PAGE as u64)
            && (PAGE as u64..=((SLOTS + 1) * PAGE) as u64).contains(&attr.size)
    }

    // Called exactly once on first paging use of an exclusively owned,
    // recovered account mount. No current lease can exist yet. A name match
    // alone must never authorize removal, even outside the profile tree.
    fn recover_paging(&mut self, buf: &mut [u8]) -> Result<()> {
        if self.paging_checked { return Ok(()); }
        assert!(self.paging.is_empty());
        if self.fs.stat_ino(2u32)?.size > 1024 * 1024 { return Err(FsError::IoError); }
        for entry in self.fs.read_dir_ino(2u32)? {
            let Some(suffix) = entry.name.strip_prefix(PAGING_PREFIX.as_bytes()) else { continue };
            if suffix.len() != 8 || !suffix.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
                continue;
            }
            let id = u32::from_str_radix(core::str::from_utf8(suffix).unwrap(), 16).unwrap();
            if id == 0 { continue; }
            let attr = self.fs.stat_ino(entry.inode)?;
            if !self.paging_attributes(&attr) { continue; }
            let file = InodeRef::new(entry.inode, attr.generation);
            let tag = paging_header(self.fs.sb.uuid, self.uid, file, id);
            if self.fs.read_ino(file, 0, buf)? != PAGE { return Err(FsError::IoError); }
            if buf[..tag.len()] != tag || buf[tag.len()..].iter().any(|&v| v != 0) { continue; }
            if self.fs.lookup_at(2u32, &entry.name)? != file.ino { return Err(FsError::IoError); }
            self.fs.apply_unlink_at(2u32, &entry.name)?;
        }
        self.paging_checked = true;
        Ok(())
    }

    fn paging_file(&self, item: &Paging) -> Result<InodeRef> {
        self.ready()?;
        // The volume root is outside the account's /profile subtree. No
        // application grant can reach it, even by way of a symbolic link.
        if self.uid == 0 || self.root.ino == 2 ||
            self.fs.lookup_at(2u32, item.name.as_bytes())? != item.file.ino {
            return Err(FsError::PermissionDenied);
        }
        let attr = self.fs.stat_ino(item.file)?;
        if !self.paging_attributes(&attr) {
            return Err(FsError::PermissionDenied);
        }
        Ok(item.file)
    }

    fn paging_range(&self, file: &SwapFile, page: usize, len: usize) -> Result<(InodeRef, u64)> {
        if len == 0 || len > 256 << 10 || !len.is_multiple_of(PAGE)
            || page.checked_add(len / PAGE).is_none_or(|end| end > SLOTS) {
            return Err(FsError::InvalidBlockNumber);
        }
        let item = self.paging.iter().find(|p| Lease::ptr_eq(&p.owner, &file.0))
            .ok_or(FsError::PermissionDenied)?;
        Ok((self.paging_file(item)?, ((page + 1) * PAGE) as u64))
    }

    fn release_paging(&mut self, all: bool) -> Result<usize> {
        let mut removed = 0;
        for i in (0..self.paging.len()).rev() {
            let item = &self.paging[i];
            if !all && !item.owner.is_unique() { continue; }
            self.paging_file(item)?;
            self.fs.apply_unlink_at(2u32, item.name.as_bytes())?;
            self.paging.swap_remove(i);
            removed += 1;
        }
        Ok(removed)
    }

    pub fn finish(mut self) -> Result<()> {
        self.ready()?;
        self.release_paging(true)?;
        Ok(self.fs.finish()?)
    }

    /// Move and optionally rename in one journal transaction. The target
    /// must be absent and both directories belong to this same profile.
    pub fn move_to(&mut self, path: &str, destination: &str) -> Result<()> {
        self.entry(path)?;
        let (src, name) = self.parent(path, true)?;
        let (dst, new) = self.parent(destination, true)?;
        self.fs.apply_rename_at(src, name, dst, new, false)?;
        self.revoke_tree(path);
        Ok(())
    }
}

/// Kernel-only ext4 root. Never implement AccountVolume or expose arbitrary
/// root paths through the application's mount table. The inner VFS operates
/// with UID 0 only for these fixed system paths.
pub struct SystemRoot(PrivateProfile);

impl SystemRoot {
    const ACCOUNTS: &'static str = "/etc/accounts";

    /// Drop clean system-mount buffers without performing storage I/O.
    pub fn reclaim_clean(&self) -> usize {
        self.0.fs.reclaim_clean()
    }

    pub fn provision<B: DurableDevice + 'static>(
        device: B,
        uuid: [u8; 16],
        accounts: &[u8; 512],
        clock: fn() -> i64,
    ) -> Result<()> {
        Self::provision_with_log(device, uuid, accounts, clock, None, || Ok(()))
    }

    /// Stage the installation log before the original clean close and cold
    /// account readback. This avoids reopening the root for a lone append.
    pub fn provision_with_log<B: DurableDevice + 'static>(
        device: B,
        uuid: [u8; 16],
        accounts: &[u8; 512],
        clock: fn() -> i64,
        log: Option<&[u8]>,
        mut service: impl FnMut() -> Result<()>,
    ) -> Result<()> {
        if uuid == [0; 16] || device.block_count() != 32768 {
            return Err(FsError::InvalidBlockNumber);
        }
        let dev = PrivateProfile::format_blank(device, uuid, "VoryaelRoot", |_, _| service())?;
        service()?;
        let mut tree = PrivateProfile::open_tree(dev.clone(), uuid, 0, clock)?;
        for dir in ["/etc", "/var", "/var/packages"] {
            tree.create_path(dir, true)?;
            service()?;
        }
        tree.create_with_data(Self::ACCOUNTS, accounts)?;
        service()?;
        let mut root = Self(tree);
        if let Some(bytes) = log {
            root.install_log(bytes)?;
        }
        root.finish()?;
        service()?;
        let mut cold = Self(PrivateProfile::open_tree(dev, uuid, 0, clock)?);
        if cold.accounts()? != *accounts {
            return Err(FsError::IoError);
        }
        cold.finish()
    }

    pub fn mount<B: DurableDevice + 'static>(
        device: B,
        uuid: [u8; 16],
        clock: fn() -> i64,
    ) -> Result<Self> {
        let dev = Arc::new(Sectors::exclusive(device)?);
        Ok(Self(PrivateProfile::open_tree(dev, uuid, 0, clock)?))
    }

    pub fn accounts(&mut self) -> Result<[u8; 512]> {
        let f = self.0.open(Self::ACCOUNTS)?;
        if f.size != 512 || self.0.permissions(f.handle)? != (0o600, 0, 0) {
            return Err(FsError::PermissionDenied);
        }
        self.0.read(&f)?.try_into().map_err(|_| FsError::IoError)
    }

    /// A one-way journaled change. Never enroll over existing credentials.
    pub fn enroll(&mut self, pending: &[u8; 512], ready: &[u8; 512]) -> Result<()> {
        if &pending[..8] != b"VOOBE001"
            || &ready[..8] != b"VACCEXT4"
            || pending[208..256] != ready[208..256]
            || self.accounts()? != *pending
        {
            return Err(FsError::PermissionDenied);
        }
        let file = self.0.open(Self::ACCOUNTS)?;
        self.0.write(file.handle, ready)?;
        self.0.fs.fresh_read()?;
        if self.accounts()? != *ready {
            return Err(FsError::IoError);
        }
        Ok(())
    }

    /// Root-only diagnostic record; never include field contents.
    pub fn install_log(&mut self, text: &[u8]) -> Result<()> {
        if text.is_empty() || text.len() > 4096 {
            return Err(FsError::InvalidPath);
        }
        self.0.create_with_data("/var/install.log", text)?;
        self.0.fs.fresh_read()?;
        let file = self.0.open("/var/install.log")?;
        if self.0.permissions(file.handle)? != (0o600, 0, 0) || self.0.read(&file)? != text {
            return Err(FsError::IoError);
        }
        Ok(())
    }

    fn bank(index: u8) -> Result<&'static str> {
        match index {
            0 => Ok("/var/packages/a.vup"),
            1 => Ok("/var/packages/b.vup"),
            _ => Err(FsError::InvalidPath),
        }
    }

    /// Only the updater chooses the inactive bank. Each slice must extend
    /// exactly the previous one; no implicit holes or stale suffixes.
    pub fn stage(&mut self, index: u8, at: usize, bytes: &[u8]) -> Result<()> {
        let path = Self::bank(index)?;
        if bytes.is_empty() || at.saturating_add(bytes.len()) > 960 * 512 {
            return Err(FsError::InvalidPath);
        }
        if at == 0 {
            match self.0.open(path) {
                Ok(f) => self.0.write(f.handle, bytes)?,
                Err(FsError::FileNotFound) => {
                    self.0.create_with_data(path, bytes)?;
                }
                Err(e) => return Err(e),
            }
        } else {
            let (id, attr) = self.0.walk(path, WRITE)?;
            if !attr.is_file() || attr.size != at as u64 {
                return Err(FsError::InvalidPath);
            }
            if self.0.fs.apply_pwrite_ino(id, at as u64, bytes)? != (at + bytes.len()) as u64 {
                return Err(FsError::IoError);
            }
        }
        Ok(())
    }

    pub fn package(&mut self, index: u8, size: usize) -> Result<Vec<u8>> {
        self.0.ready()?;
        self.0.quarantined = true;
        self.0.fs.fresh_read()?;
        self.0.quarantined = false;
        let f = self.0.open(Self::bank(index)?)?;
        if f.size != size as u64 || size > 960 * 512 {
            return Err(FsError::IoError);
        }
        self.0.read(&f)
    }

    pub fn info(&self) -> Result<String> {
        self.0.info()
    }
    pub fn check(&mut self) -> Result<String> {
        self.0.check()
    }
    /// Flush outstanding filesystem and device writes without releasing
    /// the authenticated root mount or advancing its incarnation.
    pub fn sync(&mut self) -> Result<()> {
        self.0.sync()
    }
    pub fn finish(self) -> Result<()> {
        self.0.finish()
    }
}

impl FileSystem for PrivateProfile {
    fn reclaim_clean(&self) -> usize {
        self.fs.reclaim_clean()
    }
    fn name(&self) -> &'static str {
        "ext4"
    }
    fn info(&self) -> Result<String> {
        let (hits, misses) = self.fs.cache_stats();
        Ok(format!(
            "{}, {} blocks free\nCache: {hits} hits, {misses} misses",
            super::describe(&self.fs.sb),
            self.space()?.free_blocks
        ))
    }
    fn check(&mut self) -> Result<String> {
        self.ready()?;
        if self.fs.sb.blocks_count > voryael_ext4::MAX_PROFILE_BLOCKS
            || self.fs.sb.inodes_count > voryael_ext4::MAX_PROFILE_INODES
        {
            return Err(FsError::InvalidBlockNumber);
        }
        // A failed cold audit must never clear RECOVER or leave a stale
        // cache available to desktop or Browser handles.
        self.quarantined = true;
        self.fs.fresh_read()?;
        let physical = voryael_ext4::verify::verify(&self.fs)?;
        let logical = self.fs.audit(self.fs.sb.inodes_count, 8192)?;
        self.quarantined =
            !(physical.is_clean() && logical.is_clean() && physical.warnings.is_empty());
        Ok(format!(
            "ext4 {}: {}; {} namespace anomalies",
            if self.quarantined {
                "needs review"
            } else {
                "checked"
            },
            physical.summary(),
            logical.anomalies_count
        ))
    }
    fn open(&mut self, path: &str) -> Result<VfsFile> {
        let (file, attr) = self.walk(path, READ)?;
        let name = copy_text(path.trim_matches('/').rsplit('/').next().unwrap_or(""))?;
        let token = self.remember(path, file)?;
        Ok(VfsFile {
            name,
            handle: token,
            size: attr.size,
            is_directory: attr.is_dir(),
        })
    }
    fn read(&mut self, file: &VfsFile) -> Result<Vec<u8>> {
        self.contents(file.handle)
    }
    fn preview(&mut self, file: &VfsFile) -> Result<Vec<u8>> {
        self.read_bytes(file.handle, 0, 65536, true)
    }
    fn list(&mut self, path: &str) -> Result<Vec<(String, bool)>> {
        let (dir, _) = self.walk(path, READ | SEARCH)?;
        let mut result = Vec::new();
        let entries = self.fs.read_dir_ino(dir)?;
        result.try_reserve_exact(entries.len()).map_err(|_| FsError::IoError)?;
        for e in entries {
            if matches!(e.name.as_slice(), b"." | b"..") {
                continue;
            }
            let name = String::from_utf8(e.name).map_err(|_| FsError::InvalidPath)?;
            Self::component(&name)?;
            let attr = self.fs.stat_ino(e.inode)?;
            result.push((name, attr.is_dir()));
        }
        Ok(result)
    }
    fn edit(&mut self, path: &str, op: Edit<'_>) -> Result<()> {
        let (dir, name) = self.parent(path, !matches!(op, Edit::Write(_) | Edit::Chmod(_)))?;
        match op {
            Edit::Chmod(mode) => {
                let (file, _) = self.entry(path)?;
                if self.uid == 0 || mode & !0o777 != 0 || self.fs.stat_ino(file)?.is_symlink() {
                    return Err(FsError::PermissionDenied);
                }
                self.fs.apply_chmod_ino(file, mode)?;
            }
            Edit::HardLink(new) | Edit::Symlink(new) => {
                Self::component(new)?;
                let (file, attr) = self.entry(path)?;
                self.validate(&attr, READ)?;
                if self.uid == 0 || !attr.is_file() {
                    return Err(FsError::PermissionDenied);
                }
                if matches!(op, Edit::HardLink(_)) {
                    self.fs.apply_link_at(file, dir, new.as_bytes())?;
                } else {
                    self.fs.apply_symlink_at(dir, new.as_bytes(), name)?;
                }
            }
            Edit::Mkdir => {
                self.fs.apply_mkdir_at(dir, name, 0o700)?;
            }
            Edit::Touch => match self.walk(path, WRITE) {
                Ok((_, i)) if i.is_file() => (),
                Ok(_) => return Err(FsError::InvalidPath),
                Err(FsError::FileNotFound) => {
                    self.fs.apply_create_at(dir, name, 0o600)?;
                }
                Err(e) => return Err(e),
            },
            Edit::Write(bytes) => {
                let (id, attr) = self.walk(path, WRITE)?;
                self.replace(id, attr, bytes)?;
            }
            Edit::Rename(new) => {
                Self::component(new)?;
                self.entry(path)?;
                self.fs
                    .apply_rename_at(dir, name, dir, new.as_bytes(), false)?;
                self.revoke_tree(path);
            }
            Edit::Delete => {
                let (id, attr) = self.entry(path)?;
                if attr.is_dir() {
                    self.fs.apply_rmdir_at(dir, name)?;
                } else {
                    self.fs.apply_unlink_at(dir, name)?;
                }
                self.revoke_tree(path);
                if attr.links_count == 1 {
                    self.grants.retain(|g| g.file != id);
                }
            }
        }
        Ok(())
    }
    fn sync(&mut self) -> Result<()> {
        self.ready()?;
        Ok(self.fs.flush()?)
    }
    fn unmount(self: Box<Self>) -> Result<()> {
        (*self).finish()
    }
}

impl AccountVolume for PrivateProfile {
    fn create_swap(&mut self) -> Result<SwapFile> {
        self.ready()?;
        if self.uid == 0 || self.root.ino == 2 { return Err(FsError::PermissionDenied); }
        self.paging.try_reserve(1).map_err(|_| FsError::IoError)?;
        let lease = SwapFile(Lease::try_new(()).map_err(|_| FsError::IoError)?);
        let mut name = String::new();
        name.try_reserve_exact(PAGING_PREFIX.len() + 8).map_err(|_| FsError::IoError)?;
        let mut block = buffer(PAGE)?;
        self.recover_paging(&mut block)?;
        block.fill(0);
        if self.fs.free_blocks()? <= 256 { return Err(FsError::DiskFull); }
        // Never adopt or overwrite an existing name, including corrupt or
        // unrecognized files. A distinct nonzero grant is used each time.
        for _ in 0..=self.fs.sb.inodes_count {
            let id = next_grant()?;
            name.clear();
            write!(&mut name, "{PAGING_PREFIX}{id:08x}").unwrap();
            match self.fs.lookup_at(2u32, name.as_bytes()) {
                Ok(_) => continue,
                Err(voryael_ext4::Error::NotFound) => (),
                Err(e) => return Err(e.into()),
            }
            let uuid = self.fs.sb.uuid;
            let uid = self.uid;
            let mut identity = None;
            let bytes = block.as_mut_slice();
            self.fs.create_initialized_at(2u32.into(), name.as_bytes(), 0o600, |file| {
                let tag = paging_header(uuid, uid, file, id);
                bytes[..tag.len()].copy_from_slice(&tag);
                identity = Some(file);
                bytes
            })?;
            self.paging.push(Paging { name, file: identity.unwrap(), owner: lease.0.clone() });
            return Ok(lease);
        }
        Err(FsError::DiskFull)
    }

    fn read_swap(&mut self, file: &SwapFile, page: usize, bytes: &mut [u8]) -> Result<()> {
        let (id, offset) = self.paging_range(file, page, bytes.len())?;
        if self.fs.read_ino(id, offset, bytes)? != bytes.len() { return Err(FsError::IoError); }
        Ok(())
    }

    fn write_swap(&mut self, file: &SwapFile, page: usize, bytes: &[u8]) -> Result<()> {
        let (id, offset) = self.paging_range(file, page, bytes.len())?;
        // Retain space for account saves and metadata updates.
        if self.fs.free_blocks()? < (bytes.len() / 4096 + 256) as u64 { return Err(FsError::DiskFull); }
        if self.fs.apply_pwrite_ino(id, offset, bytes)? < offset + bytes.len() as u64 {
            return Err(FsError::IoError);
        }
        Ok(())
    }

    fn reap_swap(&mut self) -> Result<usize> {
        self.release_paging(false)
    }

    fn resolve(&mut self, path: &str) -> Result<u32> {
        let (file, _) = self.walk(path, 0)?;
        self.remember(path, file)
    }
    fn resolve_unique(&mut self, path: &str) -> Result<u32> {
        let (file, _) = self.unique(path)?;
        self.remember(path, file)
    }
    fn identity(&self, token: u32) -> Result<FileIdentity> {
        self.ready()?;
        let file = self.grants.iter().find(|g| g.token == token)
            .ok_or(FsError::PermissionDenied)?.file;
        self.file_identity(file)
    }
    fn selected_size(&self, file: SelectedFile<'_>) -> Result<u64> {
        Ok(self.selected(file, 0)?.1.size)
    }
    fn read_selected(&self, file: SelectedFile<'_>, at: u64, len: usize) -> Result<(u64, Vec<u8>)> {
        let (id, attr) = self.selected(file, READ)?;
        Ok((attr.size, self.read_file(id, &attr, at, len, true)?))
    }
    fn write_selected(&mut self, file: SelectedFile<'_>, at: u64, data: &[u8], limit: u64) -> Result<()> {
        let (id, attr) = self.selected(file, WRITE)?;
        if attr.size > limit || at.checked_add(data.len() as u64).is_none_or(|end| end > limit) {
            return Err(FsError::DiskFull);
        }
        self.write_at(id, &attr, at, data)
    }
    fn truncate_selected(&mut self, file: SelectedFile<'_>, size: u64) -> Result<()> {
        let (id, attr) = self.selected(file, WRITE)?;
        self.resize_file(id, &attr, size)
    }
    fn stat(&mut self, token: u32) -> Result<(u64, bool)> {
        let (_, attr) = self.granted(token, 0)?;
        Ok((attr.size, attr.is_dir()))
    }
    fn permissions(&mut self, token: u32) -> Result<(u16, u16, u16)> {
        let (_, attr) = self.granted(token, 0)?;
        Ok((attr.mode & 0o777, self.uid as u16, self.uid as u16))
    }
    fn read_range(&mut self, token: u32, at: u64, len: usize) -> Result<Vec<u8>> {
        self.read_bytes(token, at, len, true)
    }
    fn contents(&mut self, token: u32) -> Result<Vec<u8>> {
        self.read_bytes(token, 0, 8 << 20, false)
    }
    fn write(&mut self, token: u32, data: &[u8]) -> Result<()> {
        let (id, attr) = self.granted(token, WRITE)?;
        self.replace(id, attr, data)
    }
    fn write_range(&mut self, token: u32, at: u64, data: &[u8]) -> Result<()> {
        let (id, attr) = self.granted(token, WRITE)?;
        self.write_at(id, &attr, at, data)
    }
    fn copy_file(&mut self, token: u32, destination: &str) -> Result<()> {
        let (source, attr) = self.granted(token, READ)?;
        if !attr.is_file() || !attr.has_extents() {
            return Err(FsError::InvalidPath);
        }
        let (parent, name) = self.parent(destination, true)?;
        // The small-file shortcut must not materialize sparse holes.
        if attr.size == 0
            || (attr.size <= 256 * 1024 && self.fs.file_run(source, 0)? == (true, attr.size))
        {
            let data = self.contents(token)?;
            self.fs.create_with_data_at(parent, name, 0o600, &data)?;
            return Ok(());
        }
        match self.fs.lookup_at(parent, name) {
            Err(voryael_ext4::Error::NotFound) => (),
            Ok(_) => return Err(FsError::InvalidPath),
            Err(e) => return Err(e.into()),
        }
        // A crash can strand a private partial file. Never claim an
        // existing partial, overwrite a destination or unlink the source.
        let tmp = (0..128)
            .map(|i| format!(".copy-{token}-{i}.part"))
            .find(|s| {
                s.as_bytes() != name
                    && matches!(
                        self.fs.lookup_at(parent, s.as_bytes()),
                        Err(voryael_ext4::Error::NotFound)
                    )
            })
            .ok_or(FsError::DiskFull)?;
        let mut buf = buffer(128 * 1024)?;
        let ino = self.fs.apply_create_at(parent, tmp.as_bytes(), 0o600)?;
        let result = (|| {
            let mut at = 0;
            while at < attr.size {
                let (data, end) = self.fs.file_run(source, at)?;
                if !data {
                    at = end;
                    continue;
                }
                while at < end {
                    let n = (end - at).min(buf.len() as u64) as usize;
                    if self.fs.read_ino(source, at, &mut buf[..n])? != n
                        || self.fs.apply_pwrite_ino(ino, at, &buf[..n])? != at + n as u64
                    {
                        return Err(FsError::IoError);
                    }
                    at += n as u64;
                }
            }
            if self.fs.stat_ino(ino)?.size != attr.size {
                self.fs.apply_truncate_ino(ino, attr.size)?;
            }
            self.fs.flush()?;
            self.fs
                .apply_rename_at(parent, tmp.as_bytes(), parent, name, false)?;
            Ok(())
        })();
        if result.is_err() && self.fs.check_writable().is_ok() {
            self.fs.apply_unlink_at(parent, tmp.as_bytes())?;
        }
        result
    }
    fn truncate(&mut self, token: u32, size: u64) -> Result<()> {
        let (id, attr) = self.granted(token, WRITE)?;
        self.resize_file(id, &attr, size)
    }
    fn create_with_data(&mut self, path: &str, data: &[u8]) -> Result<u32> {
        self.create_entry(path, Some(data))
    }
    fn create_path(&mut self, path: &str, directory: bool) -> Result<u32> {
        self.create_entry(path, (!directory).then_some(&[]))
    }
    fn move_into(&mut self, path: &str, destination: &str) -> Result<()> {
        let name = path.rsplit('/').next().ok_or(FsError::InvalidPath)?;
        if destination.len() > 1024 || destination.contains("//") || name.len() > 255 {
            return Err(FsError::InvalidPath);
        }
        self.move_to(
            path,
            &format!("{}/{name}", destination.trim_end_matches('/')),
        )
    }
    fn space(&self) -> Result<Space> {
        self.ready()?;
        Ok(Space {
            total_blocks: self.fs.sb.blocks_count as usize,
            free_blocks: self.fs.free_blocks()? as usize,
            block_size: self.fs.sb.block_size() as usize,
        })
    }
}
