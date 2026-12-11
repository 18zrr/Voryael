//! Sector-write and barrier cuts on a real dosfstools image. Hardware
//! integration is exercised separately by tools/test_storage_stage.py.
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    process::Command,
};
use voryael_fs::{
    disk::BlockDevice,
    fat32::{Change, Fat32},
    FsError,
};

struct TestDir(PathBuf);
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct PowerCut<'a> {
    file: &'a File,
    sectors: usize,
    // Data before the last successful flush can be lost. In the second
    // mode individual sector writes reach the disk before a flush.
    immediate: bool,
    budget: Option<usize>,
    dirty: BTreeMap<usize, [u8; 512]>,
    original: BTreeMap<usize, [u8; 512]>,
}
impl PowerCut<'_> {
    fn step(&mut self) -> Result<(), FsError> {
        if let Some(left) = self.budget.as_mut() {
            *left = left.checked_sub(1).ok_or(FsError::IoError)?;
        }
        Ok(())
    }
    fn persist(&mut self, n: usize, b: &[u8; 512]) -> Result<(), FsError> {
        let offset = n as u64 * 512;
        if let std::collections::btree_map::Entry::Vacant(slot) = self.original.entry(n) {
            let mut old = [0; 512];
            self.file
                .read_exact_at(&mut old, offset)
                .map_err(|_| FsError::IoError)?;
            slot.insert(old);
        }
        self.file
            .write_all_at(b, offset)
            .map_err(|_| FsError::IoError)
    }
}
impl BlockDevice for &mut PowerCut<'_> {
    fn block_count(&self) -> usize {
        self.sectors
    }
    fn read_block(&mut self, n: usize, out: &mut [u8; 512]) -> Result<(), FsError> {
        if n >= self.sectors {
            return Err(FsError::InvalidBlockNumber);
        }
        if let Some(b) = self.dirty.get(&n) {
            *out = *b;
            return Ok(());
        }
        self.file
            .read_exact_at(out, n as u64 * 512)
            .map_err(|_| FsError::IoError)
    }
    fn write_block(&mut self, n: usize, b: &[u8; 512]) -> Result<(), FsError> {
        if n >= self.sectors {
            return Err(FsError::InvalidBlockNumber);
        }
        self.step()?;
        if self.immediate {
            self.persist(n, b)
        } else {
            self.dirty.insert(n, *b);
            Ok(())
        }
    }
    fn sync(&mut self) -> Result<(), FsError> {
        self.step()?;
        for (n, b) in std::mem::take(&mut self.dirty) {
            self.persist(n, &b)?;
        }
        Ok(())
    }
}

#[test]
#[ignore = "integration gate: requires mkfs.fat, fsck.fat, mcopy, mtype and python3"]
fn every_fat_write_and_barrier_preserves_a_complete_generation() {
    let tmp = Command::new("mktemp").arg("-d").output().unwrap();
    assert!(tmp.status.success());
    let dir = TestDir(PathBuf::from(
        std::str::from_utf8(&tmp.stdout).unwrap().trim(),
    ));
    let path = dir.0.join("fat.img");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/make_fat_volume.py");
    assert!(Command::new("python3")
        .arg(script)
        .arg(&path)
        .status()
        .unwrap()
        .success());
    let old = b"original data";
    let new = vec![0x5a; 1400];
    let sample = dir.0.join("sample");
    std::fs::write(&sample, old).unwrap();
    for name in ["::FILE.TXT", "::KEEP.TXT"] {
        assert!(Command::new("mcopy")
            .arg("-i")
            .arg(&path)
            .arg(&sample)
            .arg(name)
            .status()
            .unwrap()
            .success());
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    let sectors = file.metadata().unwrap().len() as usize / 512;
    for immediate in [false, true] {
        let mut finished = false;
        for budget in 0..64 {
            let mut disk = PowerCut {
                file: &file,
                sectors,
                immediate,
                budget: Some(budget),
                dirty: BTreeMap::new(),
                original: BTreeMap::new(),
            };
            {
                let mut fs = Fat32::mount_writable(&mut disk).unwrap();
                finished = fs.change("FILE.TXT", Change::Replace(&new)).is_ok();
            }
            disk.dirty.clear();
            disk.budget = None;
            {
                let mut fs = Fat32::mount_writable(&mut disk).unwrap();
                let entry = fs.open("FILE.TXT").unwrap();
                let actual = fs.read_file(&entry).unwrap();
                assert!(actual == old || actual == new);
                if finished {
                    assert_eq!(actual, new);
                }
                let output = Command::new("mtype")
                    .arg("-i")
                    .arg(&path)
                    .arg("::FILE.TXT")
                    .output()
                    .unwrap();
                assert!(output.status.success());
                assert_eq!(output.stdout, actual);
            }
            let keep = Command::new("mtype")
                .arg("-i")
                .arg(&path)
                .arg("::KEEP.TXT")
                .output()
                .unwrap();
            assert!(keep.status.success());
            assert_eq!(keep.stdout, old);
            let check = Command::new("fsck.fat")
                .arg("-n")
                .arg(&path)
                .output()
                .unwrap();
            assert!(
                check.status.success(),
                "{}",
                String::from_utf8_lossy(&check.stdout)
            );
            for (n, b) in disk.original {
                file.write_all_at(&b, n as u64 * 512).unwrap();
            }
            if finished {
                println!("completed at cut {budget}, write-through={immediate}");
                break;
            }
        }
        assert!(finished);
    }
}
