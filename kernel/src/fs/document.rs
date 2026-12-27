//! Foreground writes are authorized at launch. A tab can outlive a rename,
//! an unlink, the lookup cache or even the mount it was opened against.
#[cfg(feature = "native-run")]
use super::{resolve, AccountLease};
use super::{volume, AccountVolume, FsError};
use alloc::{string::String, vec::Vec};
use voryael_storage::vfs::FileIdentity;

pub(crate) struct Destination {
    path: String,
    parent: FileIdentity,
    file: Option<FileIdentity>,
}

fn parent(vol: &mut dyn AccountVolume, name: &str) -> Result<FileIdentity, FsError> {
    let (dir, leaf) = name.rsplit_once('/').unwrap_or(("", name));
    if leaf.is_empty() {
        return Err(FsError::InvalidPath);
    }
    let id = vol.resolve(dir)?;
    if !vol.stat(id)?.1 {
        return Err(FsError::InvalidPath);
    }
    vol.identity(id)
}

impl Destination {
    /// Explorer always uses the account volume, even if an account
    /// subdirectory happens to have the same name as a VFS mount.
    pub(crate) fn note(path: String, limit: usize) -> Result<(Self, Vec<u8>), FsError> {
        volume(|vol| {
            let parent = parent(vol, &path)?;
            let id = vol.resolve(&path)?;
            let file = Some(vol.identity(id)?);
            let data = vol.read_range(id, 0, limit + 1)?;
            Ok((Self { path, parent, file }, data))
        })
    }

    /// Save As can recover a stale draft under a new name, but cannot
    /// follow a replaced parent or overwrite a competing creation.
    pub(crate) fn save_note(
        &mut self,
        new_path: Option<String>,
        old: &[u8],
        data: &[u8],
    ) -> Result<(), FsError> {
        volume(|vol| {
            if let Some(path) = new_path {
                let file = Self::commit(vol, &path, self.parent, None, None, data)?;
                self.path = path;
                self.file = Some(file);
            } else {
                Self::commit(vol, &self.path, self.parent, self.file, Some(old), data)?;
            }
            Ok(())
        })
    }

    /// Redirection need not read a write-only file. An editor additionally
    /// gets a bounded snapshot and must present it on every save.
    #[cfg(feature = "native-run")]
    pub(crate) fn select(path: &str, snapshot: bool) -> Result<(Self, Vec<u8>), FsError> {
        let (mount, name) = resolve(path, true)?;
        AccountLease(mount).apply(|vol, _| {
            let parent = parent(vol, name)?;
            let mut data = Vec::new();
            let file = match vol.resolve(name) {
                Ok(id) => {
                    let (size, directory) = vol.stat(id)?;
                    if directory || snapshot && size > 65536 {
                        return Err(FsError::InvalidPath);
                    }
                    if snapshot {
                        data = vol.contents(id)?;
                    }
                    Some(vol.identity(id)?)
                }
                Err(FsError::FileNotFound) => None,
                Err(e) => return Err(e),
            };
            let mut owned = String::new();
            owned
                .try_reserve_exact(path.len())
                .map_err(|_| FsError::IoError)?;
            owned.push_str(path);
            Ok((
                Self {
                    path: owned,
                    parent,
                    file,
                },
                data,
            ))
        })
    }

    #[cfg(feature = "native-run")]
    pub(crate) fn save(&mut self, old: Option<&[u8]>, bytes: &[u8]) -> Result<(), FsError> {
        let (mount, name) = resolve(&self.path, true)?;
        let file = AccountLease(mount)
            .apply(|vol, _| Self::commit(vol, name, self.parent, self.file, old, bytes))?;
        self.file = Some(file);
        Ok(())
    }

    /// Compare the mount, parent, target incarnation and any original bytes
    /// in the same backend transaction as the journaled write. Creation is
    /// exclusive. Subsequent saves refer to the newly created incarnation.
    fn commit(
        vol: &mut dyn AccountVolume,
        name: &str,
        directory: FileIdentity,
        file: Option<FileIdentity>,
        old: Option<&[u8]>,
        bytes: &[u8],
    ) -> Result<FileIdentity, FsError> {
        if parent(vol, name)? != directory {
            return Err(FsError::FileNotFound);
        }
        let Some(expected) = file else {
            let id = vol.create_with_data(name, bytes)?;
            return vol.identity(id);
        };
        let id = vol.resolve(name)?;
        if vol.identity(id)? != expected {
            return Err(FsError::FileNotFound);
        }
        if let Some(old) = old {
            if vol.stat(id)? != (old.len() as u64, false) || vol.contents(id)? != old {
                return Err(FsError::InvalidPath);
            }
        }
        vol.write(id, bytes)?;
        Ok(expected)
    }
}

/// One trusted Browser gesture. A missing directory may be created only
/// if it is still missing on the same account mount when the data arrives.
#[cfg(feature = "native-run")]
pub(crate) struct Download {
    mount: AccountLease,
    directory: Option<FileIdentity>,
}

#[cfg(feature = "native-run")]
fn downloads(vol: &mut dyn AccountVolume) -> Result<Option<FileIdentity>, FsError> {
    match vol.resolve_unique("Downloads") {
        Ok(id) if vol.stat(id)?.1 => vol.identity(id).map(Some),
        Err(FsError::FileNotFound) => Ok(None),
        _ => Err(FsError::PermissionDenied),
    }
}

#[cfg(feature = "native-run")]
impl Download {
    pub(crate) fn select(mount: &AccountLease) -> Result<Self, FsError> {
        let directory = mount.apply(|vol, _| downloads(vol))?;
        Ok(Self {
            mount: mount.clone(),
            directory,
        })
    }

    pub(crate) fn save(self, name: &str, data: &[u8]) -> Result<(), FsError> {
        if !(1..=40).contains(&name.len())
            || name.starts_with('.')
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        {
            return Err(FsError::InvalidPath);
        }
        if data.len() > 512 << 10 {
            return Err(FsError::DiskFull);
        }
        // The longest spelling is Downloads/63- plus the basename. Avoid
        // allocating after creating the directory or for every collision.
        use core::fmt::Write;
        let mut path = String::new();
        path.try_reserve_exact(13 + name.len())
            .map_err(|_| FsError::IoError)?;
        self.mount.apply(|vol, _| {
            if downloads(vol)? != self.directory {
                return Err(FsError::PermissionDenied);
            }
            if self.directory.is_none() {
                vol.create_path("Downloads", true)?;
            }
            for suffix in 0..64 {
                path.clear();
                path.push_str("Downloads/");
                if suffix != 0 {
                    write!(&mut path, "{suffix}-").map_err(|_| FsError::IoError)?;
                }
                path.push_str(name);
                match vol.resolve_unique(&path) {
                    Ok(_) => continue,
                    Err(FsError::FileNotFound) => {
                        return vol.create_with_data(&path, data).map(|_| ())
                    }
                    Err(e) => return Err(e),
                }
            }
            Err(FsError::DiskFull)
        })
    }
}

/// Run only on test_account's disposable RAM volume.
#[cfg(all(feature = "native-run", not(feature = "installed-system")))]
pub(super) fn exercise() -> (Destination, Download) {
    use voryael_storage::vfs::Edit;
    let (mut original, empty) = Destination::select("selected", true).unwrap();
    let (mut competing, _) = Destination::select("selected", false).unwrap();
    assert!(empty.is_empty());
    original.save(Some(&empty), b"first").unwrap();
    assert!(competing.save(None, b"other").is_err());
    let (mut note, previous) = Destination::note("/selected".into(), 4096).unwrap();
    original.save(Some(b"first"), b"bytes").unwrap();
    assert!(note.save_note(None, &previous, b"lost").is_err());
    assert!(note
        .save_note(Some("/selected".into()), &previous, b"lost")
        .is_err());
    note.save_note(Some("/recovered".into()), &previous, b"draft")
        .unwrap();
    note.save_note(None, b"draft", b"saved").unwrap();
    let (mut replaced, same) = Destination::note("/selected".into(), 4096).unwrap();
    assert!(original.save(Some(b"first"), b"stale").is_err());
    volume(|vol| {
        vol.edit("selected", Edit::Chmod(0o400))?;
        Ok(())
    })
    .unwrap();
    assert!(original.save(Some(b"bytes"), b"denied").is_err());
    volume(|vol| {
        vol.unlink("selected")?;
        vol.create_with_data("selected", b"bytes")?;
        vol.create_path("folder", true)?;
        Ok(())
    })
    .unwrap();
    assert!(original.save(Some(b"bytes"), b"replacement").is_err());
    assert!(replaced.save_note(None, &same, b"lost").is_err());
    assert_eq!(
        Destination::note("/recovered".into(), 4096).unwrap().1,
        b"saved"
    );
    let (mut create, _) = Destination::select("folder/new", true).unwrap();
    volume(|vol| {
        vol.unlink("folder")?;
        vol.create_path("folder", true)?;
        Ok(())
    })
    .unwrap();
    assert!(create.save(Some(b""), b"moved").is_err());
    let (destination, data) = Destination::select("selected", true).unwrap();
    assert_eq!(data, b"bytes");
    let account = super::account_lease().unwrap();
    let initial = Download::select(&account).unwrap();
    let late = Download::select(&account).unwrap();
    initial.save("example.html", b"first").unwrap();
    assert!(late.save("unexpected", b"late").is_err());
    Download::select(&account)
        .unwrap()
        .save("example.html", b"second")
        .unwrap();
    let moved = Download::select(&account).unwrap();
    volume(|vol| {
        for (path, data) in [
            ("Downloads/example.html", &b"first"[..]),
            ("Downloads/1-example.html", b"second"),
        ] {
            let file = vol.resolve_unique(path)?;
            assert_eq!(vol.contents(file)?, data);
            vol.unlink(path)?;
        }
        vol.unlink("Downloads")?;
        vol.create_path("Downloads", true)?;
        Ok(())
    })
    .unwrap();
    assert!(moved.save("unexpected", b"replaced").is_err());
    for bad in ["", ".hidden", "../outside", "sub/file", "a\0b"] {
        assert!(Download::select(&account)
            .unwrap()
            .save(bad, b"bad")
            .is_err());
    }
    volume(|vol| vol.unlink("Downloads")).unwrap();
    (destination, Download::select(&account).unwrap())
}
