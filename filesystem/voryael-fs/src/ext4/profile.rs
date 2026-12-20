//! A private account tree. This type owns the mount: only its trusted
//! creator chooses the UID, volume UUID and clock. No UID comes from a path.
use super::{DurableDevice, Sectors};
use crate::{
    vfs::{AccountVolume, Edit, FileSystem, Space, VfsFile},
    FsError,
};
use alloc::{boxed::Box, collections::VecDeque, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};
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
struct Grant {
    token: u32,
    path: String,
    file: InodeRef,
}
pub struct PrivateProfile {
    fs: Filesystem,
    uid: u32,
    root: InodeRef,
    grants: VecDeque<Grant>,
    quarantined: bool,
}

impl PrivateProfile {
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
        if !(1000..=1001).contains(&uid) || uuid == [0; 16] {
            return Err(FsError::PermissionDenied);
        }
        let dev = Self::format_blank(device, uuid, "Voryael", progress)?;
        let session = Arc::new(Session {
            uid,
            clock,
            generation: AtomicU32::new(clock() as u32),
        });
        let fs = Filesystem::mount_with_runtime(dev.clone(), session)?;
        fs.apply_mkdir("/profile", 0o700)?;
        fs.finish()?;
        // Discard the writer and its cache before rereading the partition.
        let fs = Filesystem::mount_recovering(dev)?;
        let root = fs.stat_ino(fs.lookup_at(2u32, b"profile")?)?;
        if fs.sb.uuid != uuid
            || !root.is_dir()
            || (root.uid, root.gid, root.mode & 0o7777) != (uid, uid, 0o700)
        {
            return Err(FsError::IoError);
        }
        fs.finish()?;
        Ok(())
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
        voryael_ext4::mkfs::format(dev.as_ref(), label, uuid)?;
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
            || sb.inodes_count > 8192
            || sb.blocks_count * 4096 != super::ByteDevice::size_bytes(dev.as_ref())
        {
            return Err(FsError::PermissionDenied);
        }
        let session = Arc::new(Session {
            uid,
            clock,
            generation: AtomicU32::new(clock() as u32),
        });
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
            uid,
            root: InodeRef::new(root, inode.generation),
            grants: VecDeque::new(),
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
            || (inode.is_file() && inode.links_count != 1)
            || inode.mode & 0o7000 != 0
            || inode.file_acl != 0
            || inode.flags & !InodeFlags::EXTENTS.bits() != 0
            || !(inode.is_file() || inode.is_dir())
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
        self.ready()?;
        if path.len() > 1024 || path.contains("//") {
            return Err(FsError::InvalidPath);
        }
        let mut current = self.root;
        let mut attr = self.fs.stat_ino(current)?;
        for part in path.trim_matches('/').split('/').filter(|p| !p.is_empty()) {
            Self::component(part)?;
            self.validate(&attr, SEARCH)?;
            if !attr.is_dir() {
                return Err(FsError::InvalidPath);
            }
            let child = self.fs.lookup_at(current, part.as_bytes())?;
            attr = self.fs.stat_ino(child)?;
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
        let token = NEXT_GRANT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| FsError::IoError)?;
        if self.grants.len() == 128 {
            self.grants.pop_front();
        }
        self.grants.push_back(Grant {
            token,
            path: path.into(),
            file,
        });
        Ok(token)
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

    fn read_bytes(&self, token: u32, at: u64, limit: usize, partial: bool) -> Result<Vec<u8>> {
        let (id, attr) = self.granted(token, READ)?;
        if !attr.is_file() || limit > 8 << 20 || (!partial && attr.size > limit as u64) {
            return Err(FsError::PermissionDenied);
        }
        let mut data = vec![0; attr.size.saturating_sub(at).min(limit as u64) as usize];
        if !data.is_empty() && self.fs.read_ino(id, at, &mut data)? != data.len() {
            return Err(FsError::IoError);
        }
        Ok(data)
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

    pub fn finish(self) -> Result<()> {
        self.ready()?;
        Ok(self.fs.finish()?)
    }
}

/// Kernel-only ext4 root. Never implement AccountVolume or expose arbitrary
/// root paths through the application's mount table. The inner VFS operates
/// with UID 0 only for these fixed system paths.
pub struct SystemRoot(PrivateProfile);

impl SystemRoot {
    const ACCOUNTS: &'static str = "/etc/accounts";

    pub fn provision<B: DurableDevice + 'static>(
        device: B,
        uuid: [u8; 16],
        accounts: &[u8; 512],
        clock: fn() -> i64,
    ) -> Result<()> {
        if uuid == [0; 16] || device.block_count() != 32768 {
            return Err(FsError::InvalidBlockNumber);
        }
        let dev = PrivateProfile::format_blank(device, uuid, "VoryaelRoot", |_, _| Ok(()))?;
        let mut tree = PrivateProfile::open_tree(dev.clone(), uuid, 0, clock)?;
        for dir in ["/etc", "/var", "/var/packages"] {
            tree.create_path(dir, true)?;
        }
        tree.create_with_data(Self::ACCOUNTS, accounts)?;
        tree.finish()?;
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
    pub fn finish(self) -> Result<()> {
        self.0.finish()
    }
}

impl FileSystem for PrivateProfile {
    fn name(&self) -> &'static str {
        "ext4"
    }
    fn info(&self) -> Result<String> {
        Ok(format!(
            "{}, {} blocks free",
            super::describe(&self.fs.sb),
            self.space()?.free_blocks
        ))
    }
    fn check(&mut self) -> Result<String> {
        self.ready()?;
        if self.fs.sb.blocks_count > voryael_ext4::MAX_PROFILE_BLOCKS
            || self.fs.sb.inodes_count > 8192
        {
            return Err(FsError::InvalidBlockNumber);
        }
        // A failed cold audit must never clear RECOVER or leave a stale
        // cache available to desktop or Browser handles.
        self.quarantined = true;
        self.fs.fresh_read()?;
        let physical = voryael_ext4::verify::verify(&self.fs)?;
        let logical = self.fs.audit(8192, 8192)?;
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
        let token = self.remember(path, file)?;
        Ok(VfsFile {
            name: path
                .trim_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or("")
                .into(),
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
        for e in self.fs.read_dir_ino(dir)? {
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
        let (dir, name) = self.parent(path, !matches!(op, Edit::Write(_)))?;
        match op {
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
                self.walk(path, 0)?;
                self.fs
                    .apply_rename_at(dir, name, dir, new.as_bytes(), false)?;
                self.revoke_tree(path);
            }
            Edit::Delete => {
                let (id, attr) = self.walk(path, 0)?;
                if attr.is_dir() {
                    self.fs.apply_rmdir_at(dir, name)?;
                } else {
                    self.fs.apply_unlink_at(dir, name)?;
                }
                self.grants.retain(|g| g.file != id);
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
    fn resolve(&mut self, path: &str) -> Result<u32> {
        let (file, _) = self.walk(path, 0)?;
        self.remember(path, file)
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
    fn truncate(&mut self, token: u32, size: u64) -> Result<()> {
        let (id, attr) = self.granted(token, WRITE)?;
        if !attr.is_file() || !attr.has_extents() {
            return Err(FsError::InvalidPath);
        }
        self.fs.apply_truncate_ino(id, size)?;
        Ok(())
    }
    fn create_with_data(&mut self, path: &str, data: &[u8]) -> Result<u32> {
        let (dir, name) = self.parent(path, true)?;
        self.fs.create_with_data_at(dir, name, 0o600, data)?;
        self.resolve(path)
    }
    fn create_path(&mut self, path: &str, directory: bool) -> Result<u32> {
        if !directory {
            return self.create_with_data(path, &[]);
        }
        self.edit(path, Edit::Mkdir)?;
        self.resolve(path)
    }
    fn move_into(&mut self, path: &str, destination: &str) -> Result<()> {
        self.walk(path, 0)?;
        let (src, name) = self.parent(path, true)?;
        let (dst, attr) = self.walk(destination, SEARCH | WRITE)?;
        if !attr.is_dir() || destination.len() + 1 + name.len() > 1024 {
            return Err(FsError::InvalidPath);
        }
        self.fs.apply_rename_at(src, name, dst, name, false)?;
        self.revoke_tree(path);
        Ok(())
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
