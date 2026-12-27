//! File Manager application for Voryael
//!
//! This module provides the core functionality for file management operations
//! including browsing, copying, moving, deleting and creating files and directories.

#![no_std]

extern crate alloc;

use alloc::borrow::Cow;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;
use voryael_storage::{
    ext4::PrivateProfile,
    live,
    vfs::{AccountVolume, FileSystem},
    FsError,
};

/// File manager error types
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FileManagerError {
    /// Invalid path provided
    InvalidPath,
    /// Permission denied
    PermissionDenied,
    /// File or directory not found
    NotFound,
    /// Operation failed due to resource constraints
    ResourceFailure,
}

impl From<FsError> for FileManagerError {
    fn from(error: FsError) -> Self {
        match error {
            FsError::PermissionDenied => Self::PermissionDenied,
            FsError::FileNotFound => Self::NotFound,
            FsError::DirectoryNotEmpty | FsError::InvalidPath => Self::InvalidPath,
            _ => Self::ResourceFailure,
        }
    }
}

/// Standalone client of the same private namespace used by Explorer.
/// A session can supply a mounted profile; the default is isolated RAM.
pub struct FileManager {
    current_path: String,
    profile: RefCell<Option<PrivateProfile>>,
}

impl FileManager {
    pub fn new() -> Self {
        Self {
            current_path: "/".to_string(),
            profile: RefCell::new(None),
        }
    }

    pub fn from_profile(profile: PrivateProfile) -> Self {
        Self {
            profile: RefCell::new(Some(profile)),
            ..Self::new()
        }
    }

    fn access<T>(
        &self,
        op: impl FnOnce(&mut PrivateProfile) -> Result<T, FsError>,
    ) -> Result<T, FileManagerError> {
        let mut mounted = self.profile.borrow_mut();
        let profile = match mounted.as_mut() {
            Some(profile) => profile,
            None => mounted.insert(live::temporary(|| 0)?),
        };
        Ok(op(profile)?)
    }

    fn path<'a>(&self, name: &'a str) -> Cow<'a, str> {
        if name.starts_with('/') {
            Cow::Borrowed(name)
        } else {
            Cow::Owned(format!(
                "{}/{}",
                self.current_path.trim_end_matches('/'),
                name
            ))
        }
    }

    /// List contents of a directory
    pub fn list_directory(&self, path: &str) -> Result<Vec<String>, FileManagerError> {
        let entries = self.access(|fs| fs.list(&self.path(path)))?;
        Ok(entries.into_iter().map(|(name, _)| name).collect())
    }

    /// Create a new file at the specified path
    pub fn create_file(&self, path: &str) -> Result<(), FileManagerError> {
        self.access(|fs| fs.create_path(&self.path(path), false).map(drop))
    }

    /// Create a new directory at the specified path
    pub fn create_directory(&self, path: &str) -> Result<(), FileManagerError> {
        self.access(|fs| fs.create_path(&self.path(path), true).map(drop))
    }

    /// Copy a file from source to destination
    pub fn copy_file(&self, src: &str, dst: &str) -> Result<(), FileManagerError> {
        self.access(|fs| {
            let id = fs.resolve(&self.path(src))?;
            fs.copy_file(id, &self.path(dst))
        })
    }

    /// Move a file from source to destination
    pub fn move_file(&self, src: &str, dst: &str) -> Result<(), FileManagerError> {
        self.access(|fs| fs.move_to(&self.path(src), &self.path(dst)))
    }

    /// Delete a file or directory
    pub fn delete(&self, path: &str) -> Result<(), FileManagerError> {
        self.access(|fs| fs.unlink(&self.path(path)))
    }

    pub fn finish(self) -> Result<(), FileManagerError> {
        if let Some(profile) = self.profile.into_inner() {
            profile.finish()?;
        }
        Ok(())
    }

    /// Get the current working directory.
    pub fn current_path(&self) -> &str {
        &self.current_path
    }

    /// Change the current working directory.
    pub fn set_current_path(&mut self, path: &str) {
        self.current_path = path.to_string();
    }
}

#[test]
fn profile_operations_are_exclusive_and_confined() {
    let mut profile = live::temporary(|| 0).unwrap();
    profile.create_with_data("source", b"private").unwrap();
    let mut fm = FileManager::from_profile(profile);
    fm.create_directory("docs").unwrap();
    fm.set_current_path("/docs");
    fm.create_file("new").unwrap();
    assert!(fm.create_file("new").is_err());
    fm.copy_file("/source", "copy").unwrap();
    assert!(fm.move_file("new", "/source").is_err());
    assert!(fm.delete("/docs").is_err());
    assert!(fm.copy_file("../source", "outside").is_err());
    fm.move_file("copy", "/renamed").unwrap();
    fm.delete("new").unwrap();
    assert!(fm.list_directory("").unwrap().is_empty());
    let data = fm
        .access(|fs| {
            let id = fs.resolve("renamed")?;
            fs.contents(id)
        })
        .unwrap();
    assert_eq!(data, b"private");
    fm.finish().unwrap();
}
