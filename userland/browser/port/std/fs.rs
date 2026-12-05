//! Read-only namespace for the process's immutable launch document and resources. The
//! profile database is a separate capability, never reachable by a file URL.
use crate::fs::TryLockError;
use crate::io::{self, BorrowedCursor, ErrorKind, IoSlice, IoSliceMut, SeekFrom};
use crate::path::{Path, PathBuf};
use crate::sync::{Arc, Mutex};
use crate::sys::time::SystemTime;
use crate::sys::{unsupported, zenith::call};

pub use super::common::{copy, exists};
pub use super::unsupported::{
    DirBuilder, DirEntry, FileTimes, ReadDir, link, readdir, readlink, remove_dir_all,
    rename, rmdir, set_times, set_times_nofollow, symlink, unlink,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FileType { File, Directory }

impl FileType {
    pub fn is_dir(&self) -> bool { *self == Self::Directory }
    pub fn is_file(&self) -> bool { *self == Self::File }
    pub fn is_symlink(&self) -> bool { false }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePermissions(bool);
impl FilePermissions {
    pub fn readonly(&self) -> bool { self.0 }
    pub fn set_readonly(&mut self, value: bool) { self.0 = value; }
}

#[derive(Clone, Debug)]
pub struct FileAttr { kind: FileType, len: u64, resource: Option<Arc<str>> }
impl FileAttr {
    pub fn file_type(&self) -> FileType { self.kind }
    pub fn size(&self) -> u64 { self.len }
    pub fn perm(&self) -> FilePermissions { FilePermissions(true) }
    pub fn modified(&self) -> io::Result<SystemTime> { unsupported() }
    pub fn accessed(&self) -> io::Result<SystemTime> { unsupported() }
    pub fn created(&self) -> io::Result<SystemTime> { unsupported() }
}

pub fn stat(path: &Path) -> io::Result<FileAttr> {
    if path == Path::new("/") { return Ok(FileAttr { kind: FileType::Directory, len: 0, resource: None }); }
    let relative = path.strip_prefix("/").unwrap_or(path);
    let resource = if relative == Path::new("document") || relative == Path::new("document.html") {
        None
    } else {
        let absolute = Path::new("/").join(relative);
        Some(Arc::<str>::from(absolute.to_str().ok_or(ErrorKind::InvalidInput)?))
    };
    let len = match &resource {
        Some(name) => call(62, name.as_ptr().addr(), name.len(), 0),
        None => call(38, 0, 0, 0),
    };
    if len < 0 { return Err(ErrorKind::NotFound.into()); }
    Ok(FileAttr { kind: FileType::File, len: len as u64, resource })
}
pub use stat as lstat;
pub fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    stat(path)?;
    Ok(Path::new("/").join(path).components().collect())
}
pub fn set_perm(path: &Path, _: FilePermissions) -> io::Result<()> {
    stat(path)?;
    Err(ErrorKind::ReadOnlyFilesystem.into())
}
pub use set_perm as set_perm_nofollow;

#[derive(Clone, Default, Debug)]
pub struct OpenOptions {
    read: bool,
    write: bool,
    append: bool,
    create: bool,
    create_new: bool,
    truncate: bool,
}
impl OpenOptions {
    pub fn new() -> Self { Self::default() }
    pub fn read(&mut self, v: bool) { self.read = v; }
    pub fn write(&mut self, v: bool) { self.write = v; }
    pub fn append(&mut self, v: bool) { self.append = v; }
    pub fn create(&mut self, v: bool) { self.create = v; }
    pub fn create_new(&mut self, v: bool) { self.create_new = v; }
    pub fn truncate(&mut self, v: bool) { self.truncate = v; }
    fn check(&self) -> io::Result<()> {
        if self.write || self.append || self.create || self.create_new || self.truncate {
            return Err(ErrorKind::ReadOnlyFilesystem.into());
        }
        if !self.read { return Err(ErrorKind::InvalidInput.into()); }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct File {
    // try_clone shares the open file description, including its cursor.
    offset: Arc<Mutex<u64>>,
    attr: FileAttr,
}
impl File {
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<Self> {
        opts.check()?;
        let attr = stat(path)?;
        if attr.kind.is_dir() { return Err(ErrorKind::IsADirectory.into()); }
        Ok(Self { offset: Arc::default(), attr })
    }
    pub fn duplicate(&self) -> io::Result<Self> { Ok(self.clone()) }
    pub fn file_attr(&self) -> io::Result<FileAttr> { Ok(self.attr.clone()) }
    pub fn size(&self) -> Option<io::Result<u64>> { Some(Ok(self.attr.len)) }
    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        let mut offset = self.offset.lock().unwrap();
        let count = buf.len().min(4096);
        if count == 0 || *offset >= self.attr.len { return Ok(0); }
        let dst = buf.as_mut_ptr().addr();
        let n = match &self.attr.resource {
            Some(name) => {
                let request = [dst, count, *offset as usize];
                call(62, name.as_ptr().addr(), name.len(), request.as_ptr().addr())
            }
            None => call(7, dst, count, *offset as usize),
        };
        if n < 0 { return Err(io::Error::other("document read failed")); }
        *offset += n as u64;
        Ok(n as usize)
    }
    pub fn read_buf(&self, cursor: BorrowedCursor<'_, u8>) -> io::Result<()> {
        io::default_read_buf(|buf| self.read(buf), cursor)
    }
    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        io::default_read_vectored(|buf| self.read(buf), bufs)
    }
    pub fn is_read_vectored(&self) -> bool { false }
    pub fn seek(&self, pos: SeekFrom) -> io::Result<u64> {
        let mut offset = self.offset.lock().unwrap();
        *offset = match pos {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(delta) => offset.checked_add_signed(delta),
            SeekFrom::End(delta) => self.attr.len.checked_add_signed(delta),
        }.ok_or(ErrorKind::InvalidInput)?;
        Ok(*offset)
    }
    pub fn tell(&self) -> io::Result<u64> { Ok(*self.offset.lock().unwrap()) }
    pub fn write(&self, _: &[u8]) -> io::Result<usize> { Err(ErrorKind::ReadOnlyFilesystem.into()) }
    pub fn write_vectored(&self, _: &[IoSlice<'_>]) -> io::Result<usize> { Err(ErrorKind::ReadOnlyFilesystem.into()) }
    pub fn is_write_vectored(&self) -> bool { false }
    pub fn flush(&self) -> io::Result<()> { Ok(()) }
    pub fn fsync(&self) -> io::Result<()> { Ok(()) }
    pub fn datasync(&self) -> io::Result<()> { Ok(()) }
    pub fn truncate(&self, _: u64) -> io::Result<()> { Err(ErrorKind::ReadOnlyFilesystem.into()) }
    pub fn set_times(&self, _: FileTimes) -> io::Result<()> { Err(ErrorKind::ReadOnlyFilesystem.into()) }
    pub fn set_permissions(&self, _: FilePermissions) -> io::Result<()> { Err(ErrorKind::ReadOnlyFilesystem.into()) }
    pub fn lock(&self) -> io::Result<()> { unsupported() }
    pub fn lock_shared(&self) -> io::Result<()> { unsupported() }
    pub fn try_lock(&self) -> Result<(), TryLockError> { Err(TryLockError::Error(ErrorKind::Unsupported.into())) }
    pub fn try_lock_shared(&self) -> Result<(), TryLockError> { self.try_lock() }
    pub fn unlock(&self) -> io::Result<()> { unsupported() }
}

/// The launch namespace has one directory and no mutable directory handles.
#[derive(Clone, Debug)]
pub struct Dir;
impl Dir {
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<Self> {
        opts.check()?;
        Self::open_for_traversal(path)
    }
    pub fn open_for_traversal(path: &Path) -> io::Result<Self> {
        if stat(path)?.kind.is_dir() { Ok(Self) } else { Err(ErrorKind::NotADirectory.into()) }
    }
    pub fn duplicate(&self) -> io::Result<Self> { Ok(Self) }
    pub fn open_file(&self, path: &Path, opts: &OpenOptions) -> io::Result<File> {
        File::open(&Path::new("/").join(path), opts)
    }
    pub fn metadata(&self) -> io::Result<FileAttr> { stat(Path::new("/")) }
    pub fn open_dir(&self, path: &Path, opts: &OpenOptions) -> io::Result<Self> {
        Self::open(&Path::new("/").join(path), opts)
    }
    pub fn create_dir(&self, _: &Path) -> io::Result<()> { Err(ErrorKind::ReadOnlyFilesystem.into()) }
    pub fn remove_file(&self, _: &Path) -> io::Result<()> { Err(ErrorKind::ReadOnlyFilesystem.into()) }
    pub fn remove_dir(&self, _: &Path) -> io::Result<()> { Err(ErrorKind::ReadOnlyFilesystem.into()) }
    pub fn rename(&self, _: &Path, _: &Self, _: &Path) -> io::Result<()> { Err(ErrorKind::ReadOnlyFilesystem.into()) }
}
