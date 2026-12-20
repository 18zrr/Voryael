use super::*;
use crate::vfs::{AccountVolume, Edit, FileSystem};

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
