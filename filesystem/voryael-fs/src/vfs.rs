//! Minimal VFS layer giving all four filesystems a common interface.

use alloc::string::String;
use alloc::vec::Vec;

use crate::disk::{BlockDevice, VoryaelFs};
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

/// A rename takes a new basename in the same directory. It cannot cross mounts.
pub enum Edit<'a> {
    Touch,
    Mkdir,
    Write(&'a [u8]),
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
        self.0.push((path, writable, fs));
        Ok(())
    }
    pub fn entries(&self) -> impl Iterator<Item = (&'static str, bool, &T)> {
        self.0.iter().map(|(p, w, f)| (*p, *w, f))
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
    fn open(&mut self, path: &str) -> Result<VfsFile, FsError>;
    fn read(&mut self, file: &VfsFile) -> Result<Vec<u8>, FsError>;
    fn list(&mut self, path: &str) -> Result<Vec<(String, bool)>, FsError>;
    fn edit(&mut self, _: &str, _: Edit<'_>) -> Result<(), FsError> {
        Err(FsError::PermissionDenied)
    }
    fn sync(&mut self) -> Result<(), FsError> {
        Ok(())
    }
    fn preview(&mut self, file: &VfsFile) -> Result<Vec<u8>, FsError> {
        let mut bytes = self.read(file)?;
        bytes.truncate(65536);
        Ok(bytes)
    }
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

impl<B: BlockDevice> FileSystem for VoryaelFs<B> {
    fn name(&self) -> &'static str {
        "voryael-fs"
    }

    fn open(&mut self, path: &str) -> Result<VfsFile, FsError> {
        let handle = self.resolve(path)?;
        let (size, is_directory) = self.stat(handle)?;
        Ok(VfsFile {
            name: String::from(path.trim_matches('/').rsplit('/').next().unwrap_or("")),
            size,
            is_directory,
            handle,
        })
    }

    fn read(&mut self, file: &VfsFile) -> Result<Vec<u8>, FsError> {
        self.read(file.handle)
    }
    fn preview(&mut self, file: &VfsFile) -> Result<Vec<u8>, FsError> {
        self.read_range(file.handle, 0, 65536)
    }
    fn list(&mut self, path: &str) -> Result<Vec<(String, bool)>, FsError> {
        self.list(path)
    }
    fn edit(&mut self, path: &str, op: Edit<'_>) -> Result<(), FsError> {
        match op {
            Edit::Touch => match self.resolve(path) {
                Ok(id) if !self.stat(id)?.1 => Ok(()),
                Ok(_) => Err(FsError::InvalidPath),
                Err(FsError::FileNotFound) => self.create_path(path, false).map(|_| ()),
                Err(e) => Err(e),
            },
            Edit::Mkdir => self.create_path(path, true).map(|_| ()),
            Edit::Write(bytes) => {
                let id = self.resolve(path)?;
                self.write(id, bytes)
            }
            Edit::Rename(name) => self.rename(path, name),
            Edit::Delete => self.unlink(path),
        }
    }
    fn sync(&mut self) -> Result<(), FsError> {
        self.flush()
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
            Edit::Mkdir => return Err(FsError::PermissionDenied),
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

impl<B: BlockDevice> FileSystem for Ext4<B> {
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
}
