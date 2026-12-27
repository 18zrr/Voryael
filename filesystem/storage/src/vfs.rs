//! Shared mount table and filesystem interfaces.

use alloc::string::String;
use alloc::vec::Vec;

use crate::BlockDevice;
use crate::ext4::Ext4;
use crate::fat32::Fat32;
use crate::ntfs::Ntfs;
use crate::FsError;

/// Filesystem-independent file description.
pub struct VfsFile {
    pub name: String,
    pub size: u64,
    pub is_directory: bool,
    pub handle: u32,
}

/// Equality of two observations of an account object, including its mount
/// and incarnation. This value confers no authority to open, read or write.
/// A broker must resolve the selected path again under the transaction lock.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileIdentity {
    pub(crate) mount: u32,
    pub(crate) inode: u32,
    pub(crate) generation: u32,
}

/// A selection to revalidate under the account mount lock. Neither field
/// grants access on its own. No entry from the lookup cache is retained.
#[derive(Clone, Copy)]
pub struct SelectedFile<'a> {
    pub path: &'a str,
    pub expected: FileIdentity,
}

/// A rename takes a new basename in the same directory. It cannot cross mounts.
pub enum Edit<'a> {
    Touch,
    Mkdir,
    Write(&'a [u8]),
    Chmod(u16),
    HardLink(&'a str),
    Symlink(&'a str),
    Rename(&'a str),
    Delete,
}

/// Mounts are owned by the table; flags are checked before backend dispatch.
pub struct MountTable<T>(Vec<(&'static str, bool, T)>);
impl<T> MountTable<T> {
    pub const fn new() -> Self {
        Self(Vec::new())
    }
    pub fn mount(&mut self, path: &'static str, writable: bool, fs: T) -> Result<(), FsError> {
        if !path.starts_with('/')
            || (path != "/" && path.ends_with('/'))
            || self.0.iter().any(|e| e.0 == path)
        {
            return Err(FsError::InvalidPath);
        }
        self.0.try_reserve(1).map_err(|_| FsError::IoError)?;
        self.0.push((path, writable, fs));
        Ok(())
    }
    pub fn entries(&self) -> impl Iterator<Item = (&'static str, bool, &T)> {
        self.0.iter().map(|(p, w, f)| (*p, *w, f))
    }
    pub fn into_mounts(self) -> impl DoubleEndedIterator<Item = (&'static str, T)> {
        self.0.into_iter().map(|(path, _, fs)| (path, fs))
    }
    pub fn detach(&mut self, path: &str) -> Result<T, FsError> {
        let i = self
            .0
            .iter()
            .position(|(p, _, _)| *p == path)
            .ok_or(FsError::FileNotFound)?;
        Ok(self.0.remove(i).2)
    }
    pub fn resolve<'a>(
        &mut self,
        path: &'a str,
        write: bool,
    ) -> Result<(&mut T, &'a str), FsError> {
        if path.len() > 1024
            || path.contains('\0')
            || path.contains("//")
            || path.split('/').any(|p| matches!(p, "." | ".."))
        {
            return Err(FsError::InvalidPath);
        }
        let path = path.trim_matches('/');
        let (prefix, writable, fs) = self
            .0
            .iter_mut()
            .filter(|(p, _, _)| {
                let p = p.trim_matches('/');
                p.is_empty()
                    || path == p
                    || path.strip_prefix(p).is_some_and(|s| s.starts_with('/'))
            })
            .max_by_key(|e| e.0.len())
            .ok_or(FsError::FileNotFound)?;
        if write && !*writable {
            return Err(FsError::PermissionDenied);
        }
        let local = &path[prefix.trim_matches('/').len()..];
        Ok((fs, local.trim_start_matches('/')))
    }
}

pub trait FileSystem {
    fn name(&self) -> &'static str;
    /// Nonblocking memory-pressure hook. Only discard bytes recoverable
    /// from stable storage. Return the number of payload bytes released.
    fn reclaim_clean(&self) -> usize { 0 }
    fn info(&self) -> Result<String, FsError> {
        Ok(String::from(self.name()))
    }
    /// Non-repairing check. Drivers without an audit must not report success.
    fn check(&mut self) -> Result<String, FsError> {
        Err(FsError::PermissionDenied)
    }
    fn open(&mut self, path: &str) -> Result<VfsFile, FsError>;
    fn read(&mut self, file: &VfsFile) -> Result<Vec<u8>, FsError>;
    fn list(&mut self, path: &str) -> Result<Vec<(String, bool)>, FsError>;
    fn edit(&mut self, _: &str, _: Edit<'_>) -> Result<(), FsError> {
        Err(FsError::PermissionDenied)
    }
    fn sync(&mut self) -> Result<(), FsError> {
        Ok(())
    }
    fn unmount(mut self: alloc::boxed::Box<Self>) -> Result<(), FsError> {
        self.sync()
    }
    fn preview(&mut self, file: &VfsFile) -> Result<Vec<u8>, FsError> {
        let mut bytes = self.read(file)?;
        bytes.truncate(65536);
        Ok(bytes)
    }
}

/// Trusted, mount-local account operations used by desktop services. A
/// resolved identifier is opaque; it must never be supplied by an app.
pub trait AccountVolume: FileSystem + Send {
    /// Kernel-only encrypted paging store. Never return an ordinary path
    /// grant for the paging inode. A dropped handle can be reaped later.
    fn create_swap(&mut self) -> Result<SwapFile, FsError>;
    /// Read whole ciphertext pages into a kernel-owned buffer.
    fn read_swap(&mut self, file: &SwapFile, page: usize, bytes: &mut [u8]) -> Result<(), FsError>;
    /// Complete a bounded journal transaction before acknowledging eviction.
    fn write_swap(&mut self, file: &SwapFile, page: usize, bytes: &[u8]) -> Result<(), FsError>;
    /// Remove only paging files whose owners have already released them.
    fn reap_swap(&mut self) -> Result<usize, FsError>;
    fn resolve(&mut self, path: &str) -> Result<u32, FsError>;
    /// Brokers with narrower grants than the whole account must reject
    /// aliases, including intermediate symbolic links.
    fn resolve_unique(&mut self, path: &str) -> Result<u32, FsError>;
    /// Short-lived lookup tokens can expire from the mount's bounded cache.
    /// Take an identity immediately after resolving, while holding the mount.
    fn identity(&self, token: u32) -> Result<FileIdentity, FsError>;
    /// Rewalk the entire path without aliases and check the regular file's identity.
    fn selected_size(&self, file: SelectedFile<'_>) -> Result<u64, FsError>;
    /// Return the size and range from one validated observation of the file.
    fn read_selected(&self, file: SelectedFile<'_>, at: u64, len: usize)
        -> Result<(u64, Vec<u8>), FsError>;
    /// Apply a positional write only if both old and new sizes fit the grant.
    fn write_selected(&mut self, file: SelectedFile<'_>, at: u64, data: &[u8], limit: u64)
        -> Result<(), FsError>;
    /// Recheck write permission and identity immediately before truncating.
    fn truncate_selected(&mut self, file: SelectedFile<'_>, size: u64) -> Result<(), FsError>;
    fn stat(&mut self, id: u32) -> Result<(u64, bool), FsError>;
    fn permissions(&mut self, id: u32) -> Result<(u16, u16, u16), FsError>;
    fn read_range(&mut self, id: u32, at: u64, len: usize) -> Result<Vec<u8>, FsError>;
    fn contents(&mut self, id: u32) -> Result<Vec<u8>, FsError>;
    fn write(&mut self, id: u32, bytes: &[u8]) -> Result<(), FsError>;
    fn write_range(&mut self, id: u32, at: u64, bytes: &[u8]) -> Result<(), FsError>;
    /// Stream one regular file and publish the destination exclusively.
    fn copy_file(&mut self, id: u32, destination: &str) -> Result<(), FsError>;
    fn truncate(&mut self, id: u32, size: u64) -> Result<(), FsError>;
    /// Create exclusively and publish the initial contents atomically.
    fn create_with_data(&mut self, path: &str, data: &[u8]) -> Result<u32, FsError>;
    fn create_path(&mut self, path: &str, directory: bool) -> Result<u32, FsError>;
    fn move_into(&mut self, path: &str, destination: &str) -> Result<(), FsError>;
    fn space(&self) -> Result<Space, FsError>;
    fn rename(&mut self, path: &str, name: &str) -> Result<(), FsError> {
        self.edit(path, Edit::Rename(name))
    }
    fn unlink(&mut self, path: &str) -> Result<(), FsError> {
        self.edit(path, Edit::Delete)
    }
}

/// Opaque per-mount lease. The mount keeps one reference until cleanup.
/// A sole reference on the mount means that the pager has retired.
pub struct SwapFile(pub(crate) triomphe::Arc<()>);

pub struct Space {
    pub total_blocks: usize,
    pub free_blocks: usize,
    pub block_size: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_components_and_denies_writes_before_dispatch() {
        let mut table = MountTable::new();
        table.mount("/", true, 1).unwrap();
        table.mount("/media", false, 2).unwrap();
        table.mount("/media/local", true, 3).unwrap();
        assert_eq!(
            table.resolve("media/file", false).unwrap(),
            (&mut 2, "file")
        );
        assert_eq!(
            table.resolve("/media", true),
            Err(FsError::PermissionDenied)
        );
        assert_eq!(
            table.resolve("/media/local/n", true).unwrap(),
            (&mut 3, "n")
        );
        assert_eq!(
            table.resolve("/media-old/n", true).unwrap(),
            (&mut 1, "media-old/n")
        );
        for path in ["/media/../file", "media//local", "media/\0n"] {
            assert_eq!(table.resolve(path, false), Err(FsError::InvalidPath));
        }
        assert_eq!(table.mount("/media", true, 4), Err(FsError::InvalidPath));
    }
}

impl<B: BlockDevice> FileSystem for Fat32<B> {
    fn name(&self) -> &'static str {
        "fat32"
    }
    fn list(&mut self, path: &str) -> Result<Vec<(String, bool)>, FsError> {
        let dir = self.open(path)?;
        if !dir.is_directory {
            return Err(FsError::InvalidPath);
        }
        Ok(self
            .read_directory(dir.first_cluster)?
            .into_iter()
            .map(|f| (f.name, f.is_directory))
            .collect())
    }
    fn edit(&mut self, path: &str, op: Edit<'_>) -> Result<(), FsError> {
        use crate::fat32::Change;
        let change = match op {
            Edit::Touch => match self.open(path) {
                Ok(f) if !f.is_directory => return Ok(()),
                Ok(_) => return Err(FsError::InvalidPath),
                Err(FsError::FileNotFound) => Change::Create,
                Err(e) => return Err(e),
            },
            Edit::Mkdir | Edit::Chmod(_) | Edit::HardLink(_) | Edit::Symlink(_) => {
                return Err(FsError::PermissionDenied);
            }
            Edit::Write(bytes) => Change::Replace(bytes),
            Edit::Rename(n) => Change::Rename(n),
            Edit::Delete => Change::Delete,
        };
        self.change(path, change)
    }
    fn sync(&mut self) -> Result<(), FsError> {
        self.sync()
    }

    fn open(&mut self, path: &str) -> Result<VfsFile, FsError> {
        let file = Fat32::open(self, path)?;
        Ok(VfsFile {
            name: file.name,
            size: file.size as u64,
            is_directory: file.is_directory,
            handle: file.first_cluster,
        })
    }

    fn read(&mut self, file: &VfsFile) -> Result<Vec<u8>, FsError> {
        let entry = crate::fat32::FatFile {
            name: file.name.clone(),
            size: file.size as u32,
            first_cluster: file.handle,
            is_directory: file.is_directory,
        };
        Fat32::read_file(self, &entry)
    }
}

impl<B: BlockDevice> FileSystem for Ntfs<B> {
    fn name(&self) -> &'static str {
        "ntfs"
    }
    fn list(&mut self, path: &str) -> Result<Vec<(String, bool)>, FsError> {
        self.list_names(path)
    }

    fn open(&mut self, path: &str) -> Result<VfsFile, FsError> {
        let file = Ntfs::open(self, path)?;
        Ok(VfsFile {
            name: file.name,
            size: file.size,
            is_directory: file.is_directory,
            handle: file.reference as u32,
        })
    }

    fn read(&mut self, file: &VfsFile) -> Result<Vec<u8>, FsError> {
        let entry = crate::ntfs::NtfsFile {
            reference: file.handle as u64,
            name: file.name.clone(),
            size: file.size,
            is_directory: file.is_directory,
        };
        Ntfs::read_file(self, &entry)
    }
}

impl<B: BlockDevice + Send + 'static> FileSystem for Ext4<B> {
    fn reclaim_clean(&self) -> usize {
        Ext4::reclaim_clean(self)
    }
    fn check(&mut self) -> Result<String, FsError> {
        Ext4::check(self)
    }
    fn info(&self) -> Result<String, FsError> {
        Ok(crate::ext4::describe(self.superblock()))
    }
    fn name(&self) -> &'static str {
        "ext4"
    }
    fn list(&mut self, path: &str) -> Result<Vec<(String, bool)>, FsError> {
        let id = self.resolve(path)?;
        Ok(self
            .read_dir(id)?
            .into_iter()
            .map(|f| (f.name, f.is_directory))
            .collect())
    }

    fn open(&mut self, path: &str) -> Result<VfsFile, FsError> {
        let file = Ext4::open(self, path)?;
        Ok(VfsFile {
            name: file.name,
            size: file.size,
            is_directory: file.is_directory,
            handle: file.inode,
        })
    }

    fn read(&mut self, file: &VfsFile) -> Result<Vec<u8>, FsError> {
        let entry = crate::ext4::Ext4File {
            inode: file.handle,
            name: file.name.clone(),
            is_directory: file.is_directory,
            size: file.size,
        };
        Ext4::read_file(self, &entry)
    }
    fn preview(&mut self, file: &VfsFile) -> Result<Vec<u8>, FsError> {
        self.read_range(file.handle, 0, 65536)
    }
}
