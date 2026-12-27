use super::*;
use crate::vfs::{AccountVolume, Edit, FileSystem, SelectedFile};

#[test]
fn identity_survives_cache_turnover_but_not_replacement_or_remount() {
    let disk = Writable(Arc::new(Spinlock::new(vec![[0; 512]; 32768])));
    let uuid = [31; 16];
    let mut profile = PrivateProfile::fresh_live(disk.clone(), uuid, || 23).unwrap();
    let first = profile.create_with_data("selected", b"bytes").unwrap();
    let identity = profile.identity(first).unwrap();
    for i in 0..132 {
        profile.create_with_data(&format!("f{i}"), b"").unwrap();
    }
    assert!(profile.identity(first).is_err());
    let selected = SelectedFile { path: "selected", expected: identity };
    assert_eq!(profile.read_selected(selected, 1, 3).unwrap(), (5, b"yte".to_vec()));
    assert!(profile.identity(first).is_err());
    let fresh = profile.resolve_unique("selected").unwrap();
    assert_ne!(first, fresh);
    assert_eq!(profile.identity(fresh).unwrap(), identity);
    profile.write(fresh, b"saved").unwrap();
    assert_eq!(profile.identity(fresh).unwrap(), identity);
    profile.unlink("selected").unwrap();
    let replacement = profile.create_with_data("selected", b"saved").unwrap();
    let other = profile.identity(replacement).unwrap();
    assert_ne!(identity, other);
    assert_eq!(profile.selected_size(selected), Err(FsError::FileNotFound));
    assert_eq!(profile.read_selected(selected, 0, 5), Err(FsError::FileNotFound));
    assert_eq!(profile.write_selected(selected, 0, b"other", 5), Err(FsError::FileNotFound));
    assert_eq!(profile.truncate_selected(selected, 0), Err(FsError::FileNotFound));
    assert_eq!(profile.contents(replacement).unwrap(), b"saved");
    profile.finish().unwrap();
    let mut profile = PrivateProfile::mount(disk, uuid, 1000, || 23).unwrap();
    let fresh = profile.resolve_unique("selected").unwrap();
    assert_ne!(profile.identity(fresh).unwrap(), other);
    let stale = SelectedFile { path: "selected", expected: other };
    assert_eq!(profile.read_selected(stale, 0, 5), Err(FsError::FileNotFound));
    assert_eq!(profile.write_selected(stale, 0, b"other", 5), Err(FsError::FileNotFound));
    assert_eq!(profile.contents(fresh).unwrap(), b"saved");
    profile.finish().unwrap();
}

#[test]
fn selected_io_rechecks_search_aliases_permissions_and_write_limits() {
    let mut profile = crate::live::temporary(|| 0).unwrap();
    let dir = profile.create_path("docs", true).unwrap();
    let path = "docs/item";
    let token = profile.create_with_data(path, b"first").unwrap();
    let file = SelectedFile { path, expected: profile.identity(token).unwrap() };
    let directory = SelectedFile { path: "docs", expected: profile.identity(dir).unwrap() };
    assert_eq!(profile.read_selected(directory, 0, 1), Err(FsError::PermissionDenied));
    assert_eq!(profile.selected_size(file), Ok(5));
    assert_eq!(profile.read_selected(file, 5, 1), Ok((5, Vec::new())));
    for (offset, limit) in [(0, 4), (5, 5), (u64::MAX, u64::MAX)] {
        assert_eq!(profile.write_selected(file, offset, b"x", limit), Err(FsError::DiskFull));
    }
    profile.edit(path, Edit::Chmod(0o400)).unwrap();
    assert_eq!(profile.write_selected(file, 0, b"x", 5), Err(FsError::PermissionDenied));
    assert_eq!(profile.truncate_selected(file, 0), Err(FsError::PermissionDenied));
    profile.edit(path, Edit::Chmod(0o200)).unwrap();
    assert_eq!(profile.read_selected(file, 0, 1), Err(FsError::PermissionDenied));
    assert_eq!(profile.selected_size(file), Ok(5));
    profile.edit(path, Edit::Chmod(0o600)).unwrap();
    profile.edit("docs", Edit::Chmod(0o600)).unwrap();
    assert_eq!(profile.selected_size(file), Err(FsError::PermissionDenied));
    assert_eq!(profile.write_selected(file, 0, b"x", 5), Err(FsError::PermissionDenied));
    profile.edit("docs", Edit::Chmod(0o700)).unwrap();
    assert_eq!(profile.edit("docs", Edit::Symlink("alias")), Err(FsError::PermissionDenied));
    profile.edit(path, Edit::Symlink("alias")).unwrap();
    let via_link = SelectedFile { path: "docs/alias", ..file };
    let linked = profile.resolve(via_link.path).unwrap();
    assert_eq!(profile.identity(linked).unwrap(), file.expected);
    assert!(profile.read_selected(via_link, 0, 5).is_err());
    assert!(profile.truncate_selected(via_link, 1).is_err());
    profile.edit(path, Edit::HardLink("hard")).unwrap();
    assert_eq!(profile.read_selected(file, 0, 5), Err(FsError::PermissionDenied));
    assert_eq!(profile.write_selected(file, 0, b"x", 5), Err(FsError::PermissionDenied));
    profile.unlink("docs/hard").unwrap();
    assert_eq!(profile.read_selected(file, 0, 8).unwrap(), (5, b"first".to_vec()));
    profile.write_selected(file, 3, b"mer", 6).unwrap();
    assert_eq!(profile.read_selected(file, 0, 8).unwrap(), (6, b"firmer".to_vec()));
    profile.truncate_selected(file, 3).unwrap();
    assert_eq!(profile.contents(token).unwrap(), b"fir");
    profile.finish().unwrap();
}

#[test]
fn swap_leases_are_mount_local_and_outside_the_profile_namespace() {
    let disk = Writable(Arc::new(Spinlock::new(vec![[0; 512]; 32768])));
    let uuid = [57; 16];
    let mut profile = PrivateProfile::fresh_live(disk.clone(), uuid, || 0).unwrap();
    let mut other = crate::live::temporary(|| 0).unwrap();
    let original = profile.list("/").unwrap();
    let free = profile.space().unwrap().free_blocks;
    let a = profile.create_swap().unwrap();
    let b = profile.create_swap().unwrap();
    assert_eq!(profile.list("/").unwrap(), original);
    let mut data = vec![0x31; 16 * 4096];
    assert!(other.write_swap(&a, 0, &data).is_err());
    assert!(profile.write_swap(&a, 0, &data[..4095]).is_err());
    assert!(profile.write_swap(&a, usize::MAX, &data).is_err());
    assert!(profile.write_swap(&a, 32753, &data).is_err());
    profile.write_swap(&a, 0, &data).unwrap();
    profile.write_swap(&b, 32752, &data).unwrap();
    assert_eq!(profile.reap_swap().unwrap(), 0);
    profile.reclaim_clean();
    data.fill(0);
    profile.read_swap(&a, 0, &mut data).unwrap();
    assert!(data.iter().all(|&b| b == 0x31));
    assert!(profile.read_swap(&a, 1, &mut data).is_err());
    drop(a);
    assert_eq!(profile.reap_swap().unwrap(), 1);
    assert_eq!(profile.reap_swap().unwrap(), 0);
    profile.read_swap(&b, 32752, &mut data).unwrap();
    assert!(data.iter().all(|&b| b == 0x31));
    profile.finish().unwrap();
    let mut profile = PrivateProfile::mount(disk, uuid, 1000, || 0).unwrap();
    assert!(profile.read_swap(&b, 32752, &mut data).is_err());
    assert_eq!(profile.space().unwrap().free_blocks, free);
    assert!(profile.check().unwrap().starts_with("ext4 checked:"));
    profile.finish().unwrap();
    other.finish().unwrap();
}

#[test]
fn swap_recovery_removes_only_recognized_private_inodes_once() {
    let disk = Writable(Arc::new(Spinlock::new(vec![[0; 512]; 32768])));
    let uuid = [58; 16];
    let mut profile = PrivateProfile::fresh_live(disk.clone(), uuid, || 23).unwrap();
    let mut leases = Vec::new();
    for i in 0..12 {
        let file = profile.create_swap().unwrap();
        profile.write_swap(&file, 0, &[i; 4096]).unwrap();
        leases.push(file);
    }
    // Drop the mount without finish(), then modify disposable media offline.
    drop(profile);
    let inspect = || Filesystem::mount(Arc::new(Sectors::exclusive(disk.clone()).unwrap())).unwrap();
    let fs = inspect();
    let files: Vec<_> = fs.read_dir_ino(2u32).unwrap().into_iter()
        .filter(|e| e.name.starts_with(b".voryael-swap-v1-")).collect();
    assert_eq!(files.len(), leases.len());
    let path = |i: usize| format!("/{}", core::str::from_utf8(&files[i].name).unwrap());
    // Damage magic, UUID, UID, inode, generation, name binding and padding.
    for (i, off) in [0, 8, 24, 28, 32, 36, 4095].into_iter().enumerate() {
        let mut old = [0];
        assert_eq!(fs.read_ino(files[i].inode, off, &mut old).unwrap(), 1);
        fs.apply_pwrite_ino(files[i].inode, off, &[old[0] ^ 1]).unwrap();
    }
    fs.apply_chmod(&path(7), 0o640).unwrap();
    fs.apply_chown_ino(files[8].inode, 1001, 1001).unwrap();
    fs.apply_link(&path(9), "/profile/protected").unwrap();
    let legacy = fs.apply_create("/.voryael-swap-00000001", 0o600).unwrap();
    fs.apply_chown_ino(legacy, 1000, 1000).unwrap();
    fs.apply_pwrite_ino(legacy, 0, &[7; 4096]).unwrap();
    fs.finish().unwrap();
    let mut new = PrivateProfile::mount(disk.clone(), uuid, 1000, || 23).unwrap();
    let before = new.space().unwrap().free_blocks;
    assert!(new.read_swap(&leases[0], 0, &mut [0; 4096]).is_err());
    let a = new.create_swap().unwrap();
    let b = new.create_swap().unwrap();
    new.write_swap(&a, 0, &[3; 4096]).unwrap();
    new.write_swap(&b, 0, &[4; 4096]).unwrap();
    assert_eq!(new.reap_swap().unwrap(), 0);
    drop((a, b));
    assert_eq!(new.reap_swap().unwrap(), 2);
    assert_eq!(new.space().unwrap().free_blocks, before + 4);
    new.finish().unwrap();
    let fs = inspect();
    for (i, file) in files.iter().enumerate() {
        let found = fs.lookup_at(2u32, &file.name);
        if i < 10 {
            assert_eq!(found.unwrap(), file.inode);
            let mut data = [0; 4096];
            assert_eq!(fs.read_ino(file.inode, 4096, &mut data).unwrap(), 4096);
            assert_eq!(data, [i as u8; 4096]);
        } else {
            assert!(matches!(found, Err(voryael_ext4::Error::NotFound)));
        }
    }
    assert_eq!(fs.lookup_at(2u32, b".voryael-swap-00000001").unwrap(), legacy);
    fs.finish().unwrap();
}

#[test]
fn private_links_recheck_modes_and_cannot_escape_or_loop() {
    let disk = Writable(Arc::new(Spinlock::new(vec![[0; 512]; 32768])));
    let uuid = [47; 16];
    let now = || 1700000000;
    let mut profile = PrivateProfile::fresh_live(disk.clone(), uuid, now).unwrap();
    let file = profile.create_with_data("data", b"before").unwrap();
    profile.edit("data", Edit::HardLink("hard")).unwrap();
    profile.edit("data", Edit::Symlink("soft")).unwrap();
    assert!(profile.resolve_unique("soft").is_err());
    assert!(profile.resolve_unique("hard").is_err());
    assert!(profile.edit("data", Edit::Symlink("../escape")).is_err());
    assert!(profile.edit("data", Edit::Chmod(0o4600)).is_err());
    profile.edit("hard", Edit::Chmod(0o400)).unwrap();
    assert_eq!(profile.write(file, b"bad"), Err(FsError::PermissionDenied));
    assert!(profile.edit("soft", Edit::Write(b"bad")).is_err());
    profile.edit("data", Edit::Chmod(0o600)).unwrap();
    profile.edit("soft", Edit::Write(b"after")).unwrap();
    profile.finish().unwrap();
    let fs = Filesystem::mount(Arc::new(Sectors::exclusive(disk.clone()).unwrap())).unwrap();
    for (name, target) in [
        ("loop", "loop"),
        ("up", "../profile/data"),
        ("abs", "/profile/data"),
    ] {
        let id = fs
            .apply_symlink(target, &format!("/profile/{name}"))
            .unwrap();
        fs.apply_chown_ino(id, 1000, 1000).unwrap();
    }
    fs.finish().unwrap();
    let mut profile = PrivateProfile::mount(disk, uuid, 1000, now).unwrap();
    for name in ["loop", "up", "abs"] {
        assert!(profile.resolve(name).is_err());
        profile.unlink(name).unwrap();
    }
    let hard = profile.resolve("hard").unwrap();
    assert_eq!(profile.permissions(hard).unwrap(), (0o600, 1000, 1000));
    profile.unlink("data").unwrap();
    assert!(profile.resolve("soft").is_err());
    profile.unlink("soft").unwrap();
    assert_eq!(profile.resolve_unique("hard").unwrap(), hard);
    assert_eq!(profile.contents(hard).unwrap(), b"after");
    assert!(profile.check().unwrap().starts_with("ext4 checked:"));
    profile.finish().unwrap();
}

#[test]
fn short_sparse_copy_keeps_holes_and_exclusive_moves_revoke_grants() {
    let mut profile = crate::live::temporary(|| 0).unwrap();
    let id = profile.create_path("empty", false).unwrap();
    profile.truncate(id, 192 * 1024).unwrap();
    let free = profile.space().unwrap().free_blocks;
    profile.copy_file(id, "holes").unwrap();
    assert_eq!(profile.space().unwrap().free_blocks, free);
    let old = profile.resolve("holes").unwrap();
    profile.create_path("other", true).unwrap();
    assert!(profile.move_to("holes", "empty").is_err());
    profile.move_into("holes", "/other/").unwrap();
    assert!(profile.stat(old).is_err());
    let moved = profile.resolve("other/holes").unwrap();
    assert_eq!(profile.stat(moved).unwrap(), (192 * 1024, false));
    assert_eq!(profile.read_range(moved, 123, 32).unwrap(), [0; 32]);
    profile.move_into("other/holes", "/").unwrap();
    assert!(profile.stat(moved).is_err());
    assert!(profile.check().unwrap().starts_with("ext4 checked:"));
    profile.finish().unwrap();
}

#[test]
fn bounded_copy_skips_holes_and_preserves_a_private_partial() {
    let disk = Writable(Arc::new(Spinlock::new(vec![[0; 512]; 65536])));
    let uuid = [48; 16];
    let now = || 1700000000;
    let mut profile = PrivateProfile::fresh_live(disk.clone(), uuid, now).unwrap();
    let file = profile.create_path("large", false).unwrap();
    let partial = format!(".copy-{file}-0.part");
    profile.create_with_data(&partial, b"existing").unwrap();
    let chunk = vec![0x6d; 128 << 10];
    for n in 0..68 {
        profile
            .write_range(file, n * chunk.len() as u64, &chunk)
            .unwrap();
    }
    let base = (1u64 << 33) + 4095;
    for n in 0..10 {
        profile
            .write_range(file, base + n * 16384, b"tail")
            .unwrap();
    }
    profile.truncate(file, base + (1 << 20)).unwrap();
    assert!(profile.write_range(file, u64::MAX, b"x").is_err());
    assert!(profile.contents(file).is_err());
    assert!(profile.copy_file(file, "large").is_err());
    profile.copy_file(file, "copy").unwrap();
    assert!(profile.copy_file(file, "copy").is_err());
    profile.sync().unwrap();
    drop(profile);
    let mut profile = PrivateProfile::mount(disk, uuid, 1000, now).unwrap();
    let copy = profile.resolve("copy").unwrap();
    assert_eq!(profile.stat(copy).unwrap(), (base + (1 << 20), false));
    for n in 0..68 {
        assert_eq!(
            profile
                .read_range(copy, n * chunk.len() as u64, chunk.len())
                .unwrap(),
            chunk
        );
    }
    for n in 0..10 {
        assert_eq!(
            profile.read_range(copy, base + n * 16384 - 3, 10).unwrap(),
            b"\0\0\0tail\0\0\0"
        );
    }
    let tmp = profile.resolve(&partial).unwrap();
    assert_eq!(profile.contents(tmp).unwrap(), b"existing");
    assert!(profile.check().unwrap().starts_with("ext4 checked:"));
    profile.finish().unwrap();
}

#[test]
fn system_root_is_separate_and_partial_staging_cannot_replace_active_data() {
    let disk = Writable(Arc::new(Spinlock::new(vec![[0; 512]; 32768])));
    let now = || 1700000000;
    let uuid = [7; 16];
    let account = [23; 512];
    SystemRoot::provision(disk.clone(), uuid, &account, now).unwrap();
    let before = disk.0.lock().clone();
    assert!(SystemRoot::mount(disk.clone(), [1; 16], now).is_err());
    assert!(PrivateProfile::mount(disk.clone(), uuid, 0, now).is_err());
    assert!(*disk.0.lock() == before);
    let mut system = SystemRoot::mount(disk.clone(), uuid, now).unwrap();
    assert_eq!(system.accounts().unwrap(), account);
    system.stage(0, 0, b"active").unwrap();
    system.stage(1, 0, &[1; 8192]).unwrap();
    assert!(system.stage(1, 8193, b"hole").is_err());
    system.stage(1, 8192, b"next").unwrap();
    drop(system);
    let mut system = SystemRoot::mount(disk, uuid, now).unwrap();
    assert_eq!(system.package(0, 6).unwrap(), b"active");
    assert!(system.package(1, 8197).is_err());
    assert_eq!(&system.package(1, 8196).unwrap()[8192..], b"next");
    system.stage(1, 0, b"retry").unwrap();
    assert_eq!(system.package(1, 5).unwrap(), b"retry");
    assert!(system.check().unwrap().starts_with("ext4 checked:"));
    system.finish().unwrap();
}

struct FileDevice {
    blocks: Vec<[u8; BLOCK_SIZE]>,
}

#[derive(Clone)]
struct Writable(Arc<Spinlock<Vec<[u8; 512]>>>);
impl BlockDevice for Writable {
    fn block_count(&self) -> usize {
        self.0.lock().len()
    }
    fn read_block(&mut self, n: usize, b: &mut [u8; 512]) -> Result<(), FsError> {
        *b = self.0.lock()[n];
        Ok(())
    }
    fn write_block(&mut self, n: usize, b: &[u8; 512]) -> Result<(), FsError> {
        self.0.lock()[n] = *b;
        Ok(())
    }
}
impl DurableDevice for Writable {
    fn barrier(&mut self) -> Result<(), FsError> {
        Ok(())
    }
}

#[test]
fn copy_exhaustion_removes_only_its_own_staging_file() {
    let disk = Writable(Arc::new(Spinlock::new(vec![[0; 512]; 32768])));
    let now = || 1700000000;
    let mut profile = PrivateProfile::fresh_live(disk, [49; 16], now).unwrap();
    let id = profile.create_path("source", false).unwrap();
    let data = vec![37; 128 << 10];
    for i in 0..52 {
        profile
            .write_range(id, i * data.len() as u64, &data)
            .unwrap();
    }
    let remaining = profile.space().unwrap().free_blocks;
    assert_eq!(profile.copy_file(id, "full"), Err(FsError::DiskFull));
    assert_eq!(profile.space().unwrap().free_blocks, remaining);
    assert_eq!(
        profile.list("/").unwrap(),
        [(String::from("source"), false)]
    );
    assert_eq!(profile.read_range(id, 51 << 17, data.len()).unwrap(), data);
    assert!(profile.check().unwrap().starts_with("ext4 checked:"));
    profile.finish().unwrap();
}

#[test]
fn interrupted_stream_never_publishes_a_prefix() {
    use core::sync::atomic::{AtomicUsize, Ordering};
    struct Cut(Writable, Arc<AtomicUsize>);
    impl BlockDevice for Cut {
        fn block_count(&self) -> usize {
            self.0.block_count()
        }
        fn read_block(&mut self, n: usize, b: &mut [u8; 512]) -> Result<(), FsError> {
            self.0.read_block(n, b)
        }
        fn write_block(&mut self, n: usize, b: &[u8; 512]) -> Result<(), FsError> {
            self.0.write_block(n, b)
        }
    }
    impl DurableDevice for Cut {
        fn barrier(&mut self) -> Result<(), FsError> {
            if self.1.fetch_sub(1, Ordering::Relaxed) == 1 {
                return Err(FsError::IoError);
            }
            Ok(())
        }
    }
    let now = || 1700000000;
    let disk = Writable(Arc::new(Spinlock::new(vec![[0; 512]; 32768])));
    let barriers = Arc::new(AtomicUsize::new(usize::MAX));
    let uuid = [50; 16];
    let mut profile =
        PrivateProfile::fresh_live(Cut(disk.clone(), barriers.clone()), uuid, now).unwrap();
    let bytes = vec![0x55; 512 << 10];
    let source = profile.create_with_data("source", &bytes).unwrap();
    // Let the private file and first chunk commit, then lose the device.
    barriers.store(12, Ordering::Relaxed);
    assert!(profile.copy_file(source, "result").is_err());
    assert!(profile.sync().is_err());
    drop(profile);
    let mut recovered = PrivateProfile::mount(disk, uuid, 1000, now).unwrap();
    assert_eq!(recovered.resolve("result"), Err(FsError::FileNotFound));
    let id = recovered.resolve("source").unwrap();
    assert_eq!(recovered.contents(id).unwrap(), bytes);
    let partial = recovered
        .resolve(&format!(".copy-{source}-0.part"))
        .unwrap();
    assert_eq!(recovered.permissions(partial).unwrap(), (0o600, 1000, 1000));
    recovered.copy_file(id, "result").unwrap();
    let result = recovered.resolve("result").unwrap();
    assert_eq!(recovered.contents(result).unwrap(), bytes);
    assert!(recovered.check().unwrap().starts_with("ext4 checked:"));
    recovered.finish().unwrap();
}

#[test]
fn profile_checks_ancestors_ownership_stale_handles_and_uuid() {
    let uid = 1000;
    let uuid = [5; 16];
    let disk = Writable(Arc::new(Spinlock::new(vec![[0; 512]; 32768])));
    let dev = Arc::new(Sectors::exclusive(disk.clone()).unwrap());
    voryael_ext4::mkfs::format(dev.as_ref(), "Test", uuid).unwrap();
    let fs = Filesystem::mount(dev).unwrap();
    let root = fs.apply_mkdir("/profile", 0o700).unwrap();
    fs.apply_chown_ino(root, uid, uid).unwrap();
    let denied = fs.apply_mkdir("/profile/denied", 0o600).unwrap();
    fs.apply_chown_ino(denied, uid, uid).unwrap();
    let hidden = fs.apply_create("/profile/denied/file", 0o600).unwrap();
    fs.apply_chown_ino(hidden, uid, uid).unwrap();
    fs.apply_create("/profile/foreign", 0o666).unwrap();
    fs.apply_symlink("/lost+found", "/profile/out").unwrap();
    fs.finish().unwrap();
    let original = disk.0.lock().clone();
    let now = || 1700000000;
    assert!(PrivateProfile::mount(disk.clone(), [1; 16], uid, now).is_err());
    assert!(*disk.0.lock() == original);
    assert!(PrivateProfile::mount(disk.clone(), uuid, 1001, now).is_err());
    let mut profile = PrivateProfile::mount(disk.clone(), uuid, uid, now).unwrap();
    for path in [
        "denied/file",
        "out/file",
        "../../lost+found",
        "foreign",
        "./file",
        "dir//bad",
    ] {
        assert!(profile.open(path).is_err());
        assert!(profile.edit(path, Edit::Write(b"bad")).is_err());
    }
    profile.edit("doc", Edit::Touch).unwrap();
    profile.edit("doc", Edit::Write(b"saved")).unwrap();
    let saved = profile.open("doc").unwrap();
    assert_eq!(profile.read(&saved).unwrap(), b"saved");
    profile.edit("doc", Edit::Delete).unwrap();
    profile.edit("doc", Edit::Touch).unwrap();
    assert!(profile.read(&saved).is_err());
    assert!(profile.edit("doc", Edit::Rename("../escape")).is_err());
    let before = profile.space().unwrap().free_blocks;
    let browser = profile.create_path("BrowserData", true).unwrap();
    assert!(profile.stat(browser).unwrap().1);
    let data = vec![42; 256 * 1024];
    let file = profile.create_with_data("BrowserData/db", &data).unwrap();
    assert!(profile.create_with_data("BrowserData/db", b"bad").is_err());
    assert_eq!(profile.resolve("/BrowserData/db").unwrap(), file);
    assert_eq!(profile.contents(file).unwrap(), data);
    assert_eq!(profile.space().unwrap().free_blocks, before - 65);
    profile.write(file, b"new").unwrap();
    profile.truncate(file, 5000).unwrap();
    assert_eq!(profile.read_range(file, 1, 6).unwrap(), b"ew\0\0\0\0");
    profile.move_into("BrowserData/db", "").unwrap();
    assert!(profile.contents(file).is_err());
    profile.move_into("db", "BrowserData").unwrap();
    assert!(profile.contents(file).is_err());
    let restored = profile.resolve("BrowserData/db").unwrap();
    assert_ne!(file, restored);
    profile.rename("BrowserData", "old").unwrap();
    profile.rename("old", "BrowserData").unwrap();
    assert!(profile.contents(restored).is_err());
    profile.move_into("BrowserData/db", "").unwrap();
    let moved = profile.resolve("db").unwrap();
    assert_eq!(profile.permissions(moved).unwrap(), (0o600, 1000, 1000));
    let old = profile.open("doc").unwrap();
    profile.finish().unwrap();
    let mut profile = PrivateProfile::mount(disk.clone(), uuid, uid, now).unwrap();
    let current = profile.open("doc").unwrap();
    assert!(profile.read(&old).is_err());
    assert!(profile.read(&current).unwrap().is_empty());
    let moved = profile.resolve("db").unwrap();
    assert_eq!(profile.read_range(moved, 0, 3).unwrap(), b"new");
    let report = profile.check().unwrap();
    assert!(report.starts_with("ext4 checked:"), "{report}");
    profile.finish().unwrap();
    let inspect = Ext4::inspect(disk).unwrap();
    let attr = inspect
        .metadata(inspect.resolve("/profile/doc").unwrap())
        .unwrap();
    assert_eq!(
        (attr.uid, attr.gid, attr.mode & 0o777, attr.mtime),
        (uid, uid, 0o600, now())
    );
}

#[test]
fn provisioning_refuses_nonblank_media_and_reopens_a_fresh_root() {
    let disk = Writable(Arc::new(Spinlock::new(vec![[0; 512]; 32768])));
    let now = || 1700000000;
    disk.0.lock()[32767][511] = 7;
    let before = disk.0.lock().clone();
    assert!(PrivateProfile::provision(disk.clone(), [9; 16], 1001, now).is_err());
    assert!(*disk.0.lock() == before);
    disk.0.lock()[32767][511] = 0;
    PrivateProfile::provision(disk.clone(), [9; 16], 1001, now).unwrap();
    let mut profile = PrivateProfile::mount(disk, [9; 16], 1001, now).unwrap();
    assert!(profile.list("/").unwrap().is_empty());
    assert!(profile.info().unwrap().contains("journal inode 8"));
    let report = profile.check().unwrap();
    assert!(report.starts_with("ext4 checked:"), "{report}");
    profile.finish().unwrap();
}

#[test]
fn failed_cold_check_quarantines_even_cached_handles() {
    let disk = Writable(Arc::new(Spinlock::new(vec![[0; 512]; 32768])));
    let now = || 1700000000;
    PrivateProfile::provision(disk.clone(), [7; 16], 1000, now).unwrap();
    let mut profile = PrivateProfile::mount(disk.clone(), [7; 16], 1000, now).unwrap();
    let id = profile.create_with_data("document", b"saved").unwrap();
    assert_eq!(profile.contents(id).unwrap(), b"saved");
    // Corrupt the on-disk allocation map, behind the populated block cache.
    disk.0.lock()[16][2] ^= 1;
    assert!(profile.check().is_err());
    assert!(profile.contents(id).is_err());
    assert!(profile.write(id, b"unsafe").is_err());
    assert!(profile.finish().is_err());
    assert_ne!(disk.0.lock()[2][0x60] & 4, 0);
    let before = disk.0.lock().clone();
    assert!(PrivateProfile::mount(disk.clone(), [7; 16], 1000, now).is_err());
    assert!(*disk.0.lock() == before);
}

impl BlockDevice for FileDevice {
    fn read_block(&mut self, block: usize, buffer: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError> {
        if block >= self.blocks.len() {
            return Err(FsError::InvalidBlockNumber);
        }
        buffer.copy_from_slice(&self.blocks[block]);
        Ok(())
    }

    fn write_block(&mut self, block: usize, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
        if block >= self.blocks.len() {
            return Err(FsError::InvalidBlockNumber);
        }
        panic!(
            "inspection attempted to write sector {block} ({} bytes)",
            data.len()
        )
    }

    fn block_count(&self) -> usize {
        self.blocks.len()
    }
}

#[test]
fn inspection_of_journaled_media_and_refusal_of_corrupt_metadata() {
    use std::{fs, process::Command};
    let work = std::env::temp_dir().join(format!("voryael-ext4-{}", std::process::id()));
    fs::create_dir(&work).unwrap();
    let image = work.join("volume");
    let source = work.join("payload");
    let payload: Vec<u8> = (0..10000).map(|i| (i % 251) as u8).collect();
    fs::write(&source, &payload).unwrap();
    for size in ["1024", "2048", "4096"] {
        assert!(Command::new("mke2fs")
            .args(["-q", "-F", "-t", "ext4", "-b", size, "-L", "inspection"])
            .arg(&image)
            .arg("32M")
            .status()
            .unwrap()
            .success());
        assert!(Command::new("debugfs")
            .current_dir(&work)
            .args(["-w", "-R", "write payload hello", "volume"])
            .output()
            .unwrap()
            .status
            .success());
        let mut disk = FileDevice {
            blocks: fs::read(&image)
                .unwrap()
                .chunks_exact(512)
                .map(|b| b.try_into().unwrap())
                .collect(),
        };
        let mut corrupt = FileDevice {
            blocks: disk.blocks.clone(),
        };
        corrupt.blocks[2][120] ^= 1;
        assert!(matches!(
            Ext4::inspect(corrupt),
            Err(Error::BadChecksum { .. })
        ));
        let original = disk.blocks[2];
        disk.blocks[2][0x60] |= 4;
        let mut sb = [0; 1024];
        sb[..512].copy_from_slice(&disk.blocks[2]);
        sb[512..].copy_from_slice(&disk.blocks[3]);
        let sum = voryael_ext4::checksum::linux_crc32c(!0, &sb[..1020]);
        let old_sum = disk.blocks[3];
        disk.blocks[3][508..].copy_from_slice(&sum.to_le_bytes());
        assert!(matches!(
            Ext4::inspect(FileDevice {
                blocks: disk.blocks.clone()
            }),
            Err(Error::NeedsCheck(_))
        ));
        disk.blocks[2] = original;
        disk.blocks[3] = old_sum;
        let fs = Ext4::inspect(disk).unwrap();
        assert_eq!(fs.superblock().volume_name, "inspection");
        assert_eq!(fs.superblock().journal_inode, 8);
        assert_ne!(fs.superblock().uuid, [0; 16]);
        let id = fs.resolve("/hello").unwrap();
        assert_eq!(fs.read_range(id, 4095, 4097).unwrap(), &payload[4095..8192]);
        assert_eq!(fs.resolve("../hello"), Err(FsError::InvalidPath));
        assert!(fs.read_dir(2).unwrap().iter().any(|e| e.name == "hello"));
    }
    fs::remove_dir_all(work).unwrap();
}

/// Validate against a real mkfs.ext4 image when the tool is available.
#[test]
fn reads_real_ext4_image() {
    use std::eprintln;
    use std::process::Command;

    if Command::new("mkfs.ext4").arg("-V").output().is_err() {
        eprintln!("mkfs.ext4 unavailable; skipping ext4 integration test");
        return;
    }

    let tmp = Command::new("mktemp").arg("-d").output().unwrap();
    assert!(tmp.status.success());
    let work = std::path::Path::new(core::str::from_utf8(&tmp.stdout).unwrap().trim());
    let image = work.join("ext4.img");
    let source = work.join("source");
    let image_path = image.to_str().unwrap();
    let source_path = source.to_str().unwrap();
    std::fs::write(source_path, b"hello from ext4").unwrap();

    let create = Command::new("truncate")
        .args(["-s", "32M", image_path])
        .status()
        .unwrap();
    assert!(create.success());

    let format = Command::new("mkfs.ext4")
        .args([
            "-q",
            "-F",
            "-b",
            "1024",
            "-O",
            "none,extent,filetype,sparse_super,large_file",
            image_path,
        ])
        .status()
        .unwrap();
    assert!(format.success());

    let write = Command::new("debugfs")
        .args([
            "-w",
            "-R",
            &format!("write {} HELLO.TXT", source_path),
            image_path,
        ])
        .output()
        .unwrap();
    assert!(write.status.success(), "debugfs failed: {:?}", write);

    let bytes = std::fs::read(image_path).unwrap();
    std::fs::remove_file(image).unwrap();
    std::fs::remove_file(source).unwrap();
    std::fs::remove_dir(work).unwrap();
    let blocks = bytes
        .chunks(BLOCK_SIZE)
        .map(|chunk| {
            let mut block = [0u8; BLOCK_SIZE];
            block.copy_from_slice(chunk);
            block
        })
        .collect();

    let fs = Ext4::mount(FileDevice { blocks }).unwrap();
    let file = fs.open("/HELLO.TXT").unwrap();
    assert_eq!(fs.read_file(&file).unwrap(), b"hello from ext4");
}
