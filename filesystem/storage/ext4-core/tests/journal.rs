//! Independent e2fsprogs oracles and a volatile disk with explicit barriers.
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
    time::Instant,
};
use voryael_ext4::{
    block_io::BlockDevice, checksum::linux_crc32c, jbd2, mkfs, Error, Filesystem, Result,
};

const SIZE: usize = 16 << 20;
const BS: usize = 4096;
const UUID: [u8; 16] = *b"ext4-disposable!";

#[test]
fn read_runs_split_at_replay_and_reclamation_cancels_inflight_fills() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Barrier;
    use voryael_ext4::block_cache::CachedDevice;
    struct Counted {
        reads: Mutex<Vec<(u64, usize)>>,
        pause: AtomicUsize,
        io: Barrier,
    }
    impl BlockDevice for Counted {
        fn size_bytes(&self) -> u64 { (32 * BS) as u64 }
        fn read_at(&self, pos: u64, buf: &mut [u8]) -> Result<()> {
            self.reads.lock().unwrap().push((pos, buf.len()));
            for (i, b) in buf.iter_mut().enumerate() {
                *b = ((pos as usize + i) / BS) as u8;
            }
            if self.pause.swap(0, Ordering::SeqCst) != 0 {
                self.io.wait();
                self.io.wait();
            }
            Ok(())
        }
    }
    let disk = Arc::new(Counted {
        reads: Mutex::default(), pause: AtomicUsize::new(0), io: Barrier::new(2),
    });
    let cache = CachedDevice::new(disk.clone(), BS as u32, 32);
    let mut out = vec![0; 16 * BS];
    cache.read_at(0, &mut out).unwrap();
    assert_eq!(*disk.reads.lock().unwrap(), [(0, 16 * BS)]);
    for (i, page) in out.chunks(BS).enumerate() {
        assert!(page.iter().all(|&b| b == i as u8));
    }
    cache.populate_cache(5, vec![0xab; BS]);
    cache.read_at(0, &mut out).unwrap();
    assert_eq!(cache.stats(), (16, 16));
    assert_eq!(disk.reads.lock().unwrap().len(), 1);
    assert_eq!(cache.reclaim_clean(), 15 * BS);
    assert_eq!(cache.pinned_blocks(), 1);
    assert!(cache.invalidate_cache().is_err());
    cache.read_at(0, &mut out).unwrap();
    assert_eq!(&disk.reads.lock().unwrap()[1..], [(0, 5 * BS), ((6 * BS) as u64, 10 * BS)]);
    assert!(out[5 * BS..6 * BS].iter().all(|&b| b == 0xab));
    for count in [1, 16] {
        let start = (16 * BS) as u64;
        disk.pause.store(1, Ordering::SeqCst);
        std::thread::scope(|s| {
            let worker = s.spawn(|| cache.read_at(start, &mut out[..count * BS]));
            disk.io.wait();
            let release = cache.reclaim_clean();
            disk.io.wait();
            worker.join().unwrap().unwrap();
            assert!(release > 0);
        });
        assert_eq!(cache.reclaim_clean(), 0, "an older fill survived pressure");
        cache.read_at(start, &mut out[..count * BS]).unwrap();
        assert_eq!(cache.pinned_blocks(), 1);
    }
    assert_eq!(cache.reclaim_clean(), 16 * BS);
    let mut unaligned = vec![0; BS * 17];
    cache.read_at(7, &mut unaligned).unwrap();
    assert!(unaligned[5 * BS - 7..6 * BS - 7].iter().all(|&b| b == 0xab));
    assert!(cache.read_at(u64::MAX - 1, &mut out).is_err());
    assert!(cache.read_at((17 * BS) as u64, &mut out).is_err());
    cache.unpin_all();
    assert_eq!(cache.reclaim_clean(), BS);
    assert_eq!(cache.reclaim_clean(), 0);
}

#[test]
fn installed_multi_group_profiles_cross_group_zero_and_remount() {
    use std::os::unix::fs::FileExt;
    use std::sync::atomic::{AtomicU64, Ordering};
    const GROUP_BYTES: u64 = 128 << 20;
    struct Sparse(fs::File, u64, AtomicU64);
    impl BlockDevice for Sparse {
        fn size_bytes(&self) -> u64 {
            self.1
        }
        fn is_writable(&self) -> bool {
            true
        }
        fn read_at(&self, pos: u64, data: &mut [u8]) -> Result<()> {
            self.0
                .read_exact_at(data, pos)
                .map_err(|_| Error::Io("read"))
        }
        fn write_at(&self, pos: u64, data: &[u8]) -> Result<()> {
            if pos + data.len() as u64 > self.1 {
                return Err(Error::OutOfBounds);
            }
            if pos >= self.2.load(Ordering::SeqCst) {
                self.2.store(u64::MAX, Ordering::SeqCst);
                return Err(Error::Io("interrupted checkpoint"));
            }
            self.0
                .write_all_at(data, pos)
                .map_err(|_| Error::Io("write"))
        }
        fn flush(&self) -> Result<()> {
            self.0.sync_data().map_err(|_| Error::Io("sync"))
        }
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/ext4/tests");
    fs::create_dir_all(&root).unwrap();
    // Cover decimal 50 GB, both splits of 50 GiB and the first group
    // count (257) with only one inode-table block per group.
    for mib in [
        129u64, 432, 4944, 8112, 8193, 16208, 25520, 32769, 47507, 51024, 65537, 2_000_001,
        2_096_976, 2_097_152,
    ] {
        let last_group = ((mib << 20) - 1) / GROUP_BYTES * GROUP_BYTES;
        let interrupt = matches!(mib, 4944 | 16208 | 51024);
        let path = root.join(format!("profile-{mib}-{}.ext4", std::process::id()));
        let file = fs::File::options()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        file.set_len(mib << 20).unwrap();
        let disk = Arc::new(Sparse(file, mib << 20, AtomicU64::new(u64::MAX)));
        if mib == 65537 {
            // Stale UNINIT maps and unused inode slots are unspecified.
            // Group 1: super + nine GDT blocks, then both maps and table.
            disk.write_at(GROUP_BYTES + 10 * BS as u64, &[0xa5; BS * 3])
                .unwrap();
        }
        mkfs::format(disk.as_ref(), "Voryael", UUID).unwrap();
        if mib == 65537 {
            let mut old = [0; BS * 3];
            disk.read_at(GROUP_BYTES + 10 * BS as u64, &mut old)
                .unwrap();
            assert_eq!(old, [0xa5; BS * 3]);
            let fs = Filesystem::mount_recovering(disk.clone()).unwrap();
            disk.2.store(GROUP_BYTES, Ordering::SeqCst);
            assert!(fs.apply_mkdir("/interrupted", 0o700).is_err());
            assert_eq!(disk.2.load(Ordering::SeqCst), u64::MAX);
            drop(fs);
            let recovered = Filesystem::mount_recovering(disk.clone()).unwrap();
            assert_eq!(recovered.lookup_at(2u32, b"interrupted").unwrap(), 17);
            // Fill group zero; the next empty file must materialize the
            // maps in a fresh group even without allocating any data.
            for n in 0..22 {
                recovered
                    .apply_create(&format!("/empty{n}"), 0o600)
                    .unwrap();
            }
            recovered.finish().unwrap();
            disk.read_at(GROUP_BYTES + 10 * BS as u64, &mut old)
                .unwrap();
            assert_ne!(old, [0xa5; BS * 3]);
        }
        if interrupt {
            // Leave 64 MiB less metadata for the last-group write. Unwritten
            // extents force real allocation without writing gigabytes of data.
            let reserve = format!("fallocate reserve 0 {}", (mib - 64) * 256 - 1);
            for command in ["write /dev/null reserve", &reserve] {
                assert!(Command::new("debugfs")
                    .args(["-w", "-R", command])
                    .arg(&path)
                    .status()
                    .unwrap()
                    .success());
            }
        }
        let mounted = Filesystem::mount_recovering(disk.clone()).unwrap();
        assert_eq!(mounted.sb.blocks_count, mib * 256);
        assert!(mounted.sb.inodes_count <= voryael_ext4::MAX_PROFILE_INODES);
        if mib > 32768 {
            // Group zero has only five free inodes after formatting.
            for n in 0..6 {
                mounted.apply_mkdir(&format!("/dir{n}"), 0o700).unwrap();
            }
        }
        if mib == 432 {
            for n in 0..66 {
                mounted
                    .create_with_data_at(
                        2u32.into(),
                        format!("file{n}").as_bytes(),
                        0o600,
                        &vec![n; 2 << 20],
                    )
                    .unwrap();
            }
        }
        mounted.apply_mkdir("/saved", 0o700).unwrap();
        if interrupt {
            disk.2.store(last_group, Ordering::SeqCst);
            assert!(mounted
                .create_with_data_at(2u32.into(), b"upper", 0o600, &[0x59; BS])
                .is_err());
            assert_eq!(disk.2.load(Ordering::SeqCst), u64::MAX);
        }
        drop(mounted);
        let fs = Filesystem::mount_recovering(disk).unwrap();
        fs.lookup_at(2u32, b"saved").unwrap();
        if mib > 32768 {
            assert!(fs.lookup_at(2u32, b"dir5").unwrap() > fs.sb.inodes_per_group);
        }
        if interrupt {
            let ino = fs.lookup_at(2u32, b"upper").unwrap();
            let mut out = [0; BS];
            assert_eq!(fs.read_ino(ino, 0, &mut out).unwrap(), BS);
            assert_eq!(out, [0x59; BS]);
        }
        let report = voryael_ext4::verify::verify(&fs).unwrap();
        assert!(
            report.is_clean() && report.warnings.is_empty(),
            "{}",
            report.summary()
        );
        assert!(fs.audit(8192, 8192).unwrap().is_clean());
        fs.finish().unwrap();
        let checked = Command::new("e2fsck")
            .args(["-fn"])
            .arg(&path)
            .env("LC_ALL", "C")
            .output()
            .unwrap();
        let report = String::from_utf8_lossy(&checked.stdout);
        assert!(
            checked.status.success() && !report.contains("? no") && !report.contains("WARNING:"),
            "{mib}: {report}"
        );
        if mib == 432 {
            assert_eq!(cat(&path, "/file65"), vec![65; 2 << 20]);
        } else if interrupt {
            let map = Command::new("debugfs")
                .args(["-R", "bmap /upper 0"])
                .arg(&path)
                .output()
                .unwrap();
            let block: u64 = std::str::from_utf8(&map.stdout)
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            assert!(block * BS as u64 >= last_group);
            assert_eq!(cat(&path, "/upper"), vec![0x59; BS]);
        }
    }
}

#[derive(Default)]
struct State {
    image: Vec<u8>,
    // Ordered writes and fences, recorded only during the selected operation.
    trace: Option<Vec<Event>>,
    fail: Option<usize>,
}

#[derive(Clone, Debug)]
enum Event {
    Write(usize, Vec<u8>),
    Flush,
}

struct Disk(Mutex<State>);
impl Disk {
    fn new(image: Vec<u8>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(State {
            image,
            ..State::default()
        })))
    }
    fn snapshot(&self) -> Vec<u8> {
        self.0.lock().unwrap().image.clone()
    }
    fn fresh() -> Arc<Self> {
        let d = Self::new(vec![0xa5; SIZE]);
        mkfs::format(d.as_ref(), "Pulsar", UUID).unwrap();
        d
    }
    fn mount(self: &Arc<Self>) -> Filesystem {
        Filesystem::mount_recovering(self.clone()).unwrap()
    }
    fn record(&self, ev: Event) -> Result<()> {
        let mut s = self.0.lock().unwrap();
        if let Some(n) = s.fail.as_mut() {
            if *n == 0 {
                return Err(Error::Io("injected failure"));
            }
            *n -= 1;
        }
        if let Some(trace) = s.trace.as_mut() {
            trace.push(ev.clone());
        }
        if let Event::Write(at, data) = ev {
            s.image
                .get_mut(at..at + data.len())
                .ok_or(Error::OutOfBounds)?
                .copy_from_slice(&data);
        }
        Ok(())
    }
}
impl BlockDevice for Disk {
    fn is_writable(&self) -> bool {
        true
    }
    fn size_bytes(&self) -> u64 {
        self.0.lock().unwrap().image.len() as u64
    }
    fn read_at(&self, offset: u64, out: &mut [u8]) -> Result<()> {
        let at = offset as usize;
        out.copy_from_slice(
            self.0
                .lock()
                .unwrap()
                .image
                .get(at..at + out.len())
                .ok_or(Error::OutOfBounds)?,
        );
        Ok(())
    }
    fn write_at(&self, offset: u64, data: &[u8]) -> Result<()> {
        self.record(Event::Write(offset as usize, data.to_vec()))
    }
    fn flush(&self) -> Result<()> {
        self.record(Event::Flush)
    }
}

fn oracle(name: &str, image: &[u8], replay: bool) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/ext4/tests");
    fs::create_dir_all(&root).unwrap();
    let dir = root.join(format!("{name}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("disk.img");
    fs::write(&path, image).unwrap();
    let run = |cmd: &str, args: &[&str], log: &str| {
        let out = Command::new(cmd).args(args).arg(&path).output().unwrap();
        let bytes = [out.stdout, out.stderr].concat();
        fs::write(dir.join(log), &bytes).unwrap();
        assert!(
            out.status.success() || (log == "replay" && out.status.code() == Some(1)),
            "{cmd} {log}: {}",
            String::from_utf8_lossy(&bytes)
        );
        bytes
    };
    if replay {
        let out = run("e2fsck", &["-y", "-E", "journal_only"], "replay");
        assert!(String::from_utf8_lossy(&out).contains("recovering journal"));
    }
    run("e2fsck", &["-fn"], "check");
    run("dumpe2fs", &["-h"], "header");
    path
}

fn cat(path: &std::path::Path, file: &str) -> Vec<u8> {
    let out = Command::new("debugfs")
        .args(["-R", &format!("cat {file}")])
        .arg(path)
        .output()
        .unwrap();
    assert!(out.status.success());
    out.stdout
}

#[test]
fn grouped_journal_and_home_writes_preserve_five_fences_and_ring_wrap() {
    let d = Disk::fresh();
    let fs = d.mount();
    let at = journal_offset(&fs);
    let id = fs.apply_create("/stream", 0o600).unwrap();
    fs.finish().unwrap();
    let mut image = d.snapshot();
    // Exactly three payload blocks fit ahead of the ring boundary.
    update_sequence(&mut image, at, 1021);
    let d = Disk::new(image);
    let fs = d.mount();
    let data: Vec<u8> = (0..39 * BS - 19)
        .map(|i| (i * 13 + (i >> 9) * 7 + 3) as u8)
        .collect();
    d.0.lock().unwrap().trace = Some(Vec::new());
    fs.replace_inode(id.into(), &data).unwrap();
    let trace = d.0.lock().unwrap().trace.take().unwrap();
    let mut phases = [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    let mut phase = 0;
    for event in trace {
        match event {
            Event::Flush => phase += 1,
            Event::Write(pos, bytes) => {
                assert_eq!(pos % BS, 0);
                assert_eq!(bytes.len() % BS, 0);
                assert!((BS..=65536).contains(&bytes.len()));
                phases[phase].push((pos, bytes));
            }
        }
    }
    assert_eq!(phase, 5);
    assert_eq!(phases[0][0].0, at + 1021 * BS);
    assert_eq!(phases[0][0].1.len(), 3 * BS);
    assert_eq!(phases[0][1].0, at + BS);
    for i in [0, 3] {
        assert!(phases[i].iter().any(|(_, bytes)| bytes.len() == 65536));
    }
    assert_eq!(phases[1].len(), 1);
    assert_eq!(phases[1][0].1.len(), BS);
    assert_eq!(&phases[1][0].1[..8], b"\xc0\x3b\x39\x98\0\0\0\x02");
    for (i, start) in [(2, 1021u32), (4, 0)] {
        assert_eq!(phases[i].len(), 1);
        assert_eq!(phases[i][0].0, at);
        assert_eq!(&phases[i][0].1[28..32], &start.to_be_bytes());
    }
    let mut out = vec![0; data.len()];
    assert_eq!(fs.read_ino(id, 0, &mut out).unwrap(), data.len());
    assert_eq!(out, data);
    fs.finish().unwrap();
    assert_eq!(cat(&oracle("stream", &d.snapshot(), false), "/stream"), data);
}

#[test]
fn whole_block_writes_refresh_clean_and_pinned_images_without_losing_pins() {
    use voryael_ext4::block_cache::CachedDevice;
    for capacity in [0, 8] {
        let d = Disk::new(vec![0; 8 * BS]);
        let cache = CachedDevice::new(d.clone(), BS as u32, capacity);
        cache.populate_cache(2, vec![0xba; BS]);
        let mut out = vec![0; 4 * BS];
        cache.read_at(BS as u64, &mut out).unwrap();
        let data: Vec<u8> = (0..out.len()).map(|i| (i / BS + 1) as u8).collect();
        cache.write_at(BS as u64, &data).unwrap();
        assert_eq!(cache.pinned_blocks(), 1);
        assert_eq!(&d.snapshot()[BS..5 * BS], data);
        let misses = cache.stats().1;
        cache.read_at(BS as u64, &mut out).unwrap();
        if capacity > 0 { assert_eq!(cache.stats().1, misses); }
        assert_eq!(out, data);
        d.0.lock().unwrap().fail = Some(0);
        assert!(cache.write_at(BS as u64, &vec![0xb7; 4 * BS]).is_err());
        cache.reclaim_clean();
        assert_eq!(cache.pinned_blocks(), 1);
        cache.read_at(BS as u64, &mut out).unwrap();
        assert_eq!(out, data);
    }
}

#[test]
fn native_format_links_sparse_metadata_and_cold_read() {
    let d = Disk::fresh();
    oracle("fresh", &d.snapshot(), false);
    let fs = d.mount();
    assert_eq!(fs.sb.uuid, UUID);
    assert_eq!(fs.sb.volume_name, "Pulsar");
    fs.apply_mkdir("/home", 0o700).unwrap();
    let id = fs.apply_create("/home/data", 0o600).unwrap();
    fs.apply_pwrite_ino(id, 0, b"native").unwrap();
    let offset = (1u64 << 33) + 4095;
    fs.apply_pwrite_ino(id, offset, b"last").unwrap();
    let mut tail = [1; 7];
    assert_eq!(fs.read_ino(id, offset - 3, &mut tail).unwrap(), 7);
    assert_eq!(&tail, b"\0\0\0last");
    fs.apply_truncate_ino(id, 6).unwrap();
    fs.apply_link("/home/data", "/hard").unwrap();
    fs.apply_symlink("/home/data", "/soft").unwrap();
    fs.apply_chown_ino(id, 1000, 1001).unwrap();
    fs.apply_chmod_ino(id, 0o640).unwrap();
    fs.apply_utimens_ino(id, 1700000000, 123, 1700000001, 456)
        .unwrap();
    fs.apply_create("/temp", 0o600).unwrap();
    fs.apply_rename("/temp", "/home/gone", false).unwrap();
    fs.apply_unlink("/home/gone").unwrap();
    fs.apply_mkdir("/gone", 0o755).unwrap();
    fs.apply_rmdir("/gone").unwrap();
    fs.finish().unwrap();
    let path = oracle("operations", &d.snapshot(), false);
    assert_eq!(cat(&path, "/hard"), b"native");
    let fs = d.mount();
    let attr = fs.stat_ino(id).unwrap();
    let physical = voryael_ext4::verify::verify(&fs).unwrap();
    assert!(physical.is_clean(), "{physical:?}");
    let logical = fs.audit(4096, 4096).unwrap();
    assert!(logical.is_clean(), "{logical:?}");
    assert_eq!(
        (attr.uid, attr.gid, attr.mode & 0o777, attr.links_count),
        (1000, 1001, 0o640, 2)
    );
    assert_eq!((attr.mtime, attr.mtime_nsec), (1700000001, 456));
    assert_eq!(
        fs.read_link_ino(fs.lookup_at(2u32, b"soft").unwrap())
            .unwrap(),
        b"/home/data"
    );
    fs.finish().unwrap();
}

fn journal_offset(fs: &Filesystem) -> usize {
    let (journal, _) = fs.read_inode_verified(8).unwrap();
    jbd2::journal_block_to_physical(fs, &journal, 0)
        .unwrap()
        .unwrap() as usize
        * BS
}

fn update_sequence(image: &mut [u8], at: usize, seq: u32) {
    let jsb = &mut image[at..at + 1024];
    jsb[24..28].copy_from_slice(&seq.to_be_bytes());
    jsb[252..256].fill(0);
    let crc = linux_crc32c(!0, jsb);
    jsb[252..256].copy_from_slice(&crc.to_be_bytes());
}

fn publish(fs: &Filesystem, disk: &Disk, tx: &voryael_ext4::transaction::Transaction) -> Vec<u8> {
    let header = jbd2::read_superblock(fs).unwrap().unwrap();
    let at = journal_offset(fs);
    let mut image = disk.snapshot();
    let log = tx.commit_for(&header).unwrap();
    assert!(log.len() < header.max_len as usize);
    for (i, b) in log.iter().enumerate() {
        let start = at + (1 + i) * BS;
        image[start..start + BS].copy_from_slice(b);
    }
    image[at + 28..at + 32].copy_from_slice(&1u32.to_be_bytes());
    update_sequence(&mut image, at, tx.sequence);
    image
}

#[test]
fn multi_descriptor_escaped_payload_matches_independent_replay() {
    use voryael_ext4::transaction::Transaction;
    let disk = Disk::fresh();
    let fs = disk.mount();
    let id = fs.apply_create("/many", 0o600).unwrap();
    let mut expected = vec![0u8; 260 * BS];
    for (index, chunk) in expected.chunks(64 * BS).enumerate() {
        fs.apply_pwrite_ino(id, (index * 64 * BS) as u64, chunk)
            .unwrap();
    }
    let inode = fs.stat_ino(id).unwrap();
    let mut tx = Transaction::begin(83, 4096, true, true);
    for (i, b) in expected.chunks_mut(BS).enumerate() {
        b.fill((i % 251) as u8);
        b[..4].copy_from_slice(&jbd2::JBD2_MAGIC_NUMBER.to_be_bytes());
        let block = fs.map_inode_logical(&inode, i as u64).unwrap().unwrap();
        tx.add_write(block, b.to_vec()).unwrap();
    }
    let image = publish(&fs, &disk, &tx);
    let path = oracle("multi-external", &image, true);
    let external = cat(&path, "/many");
    assert!(
        external == expected,
        "independent recovery diverged at {:?}",
        external.iter().zip(&expected).position(|(a, b)| a != b)
    );
    let native = Disk::new(image);
    let mounted = native.mount();
    assert_eq!(mounted.cache_pinned_blocks(), 0);
    mounted.finish().unwrap();
    let path = oracle("multi-native", &native.snapshot(), false);
    assert!(cat(&path, "/many") == expected);
}

fn refused_unchanged(image: Vec<u8>) {
    let disk = Disk::new(image.clone());
    disk.0.lock().unwrap().trace = Some(Vec::new());
    assert!(Filesystem::mount_recovering(disk.clone()).is_err());
    assert!(disk.snapshot() == image);
    assert!(!disk
        .0
        .lock()
        .unwrap()
        .trace
        .as_ref()
        .unwrap()
        .iter()
        .any(|e| matches!(e, Event::Write(..))));
}

#[test]
fn invalid_log_and_damaged_allocation_refused_before_any_home_write() {
    use voryael_ext4::transaction::Transaction;
    let disk = Disk::fresh();
    let fs = disk.mount();
    let at = journal_offset(&fs);
    let bitmap = fs.groups[0].block_bitmap;
    let mut bad = disk.snapshot();
    bad[bitmap as usize * BS + 1] ^= 1;
    refused_unchanged(bad);
    let mut tx = Transaction::begin(14, 4096, true, true);
    tx.add_write(0, fs.read_block(0).unwrap()).unwrap();
    let image = publish(&fs, &disk, &tx);
    for offset in [
        at + 252,
        at + BS,
        at + BS + 90,
        at + 3 * BS,
        at + 3 * BS + 16,
    ] {
        let mut bad = image.clone();
        bad[offset] ^= 1;
        refused_unchanged(bad);
    }
    let mut primary = fs.read_block(0).unwrap();
    primary[1024 + 0x68] ^= 1;
    let crc = linux_crc32c(!0, &primary[1024..2044]);
    primary[2044..2048].copy_from_slice(&crc.to_le_bytes());
    tx.writes[0].bytes = primary;
    refused_unchanged(publish(&fs, &disk, &tx));
    for target in [
        bitmap,
        (at / BS) as u64,
        fs.groups[0].inode_table,
        fs.sb.blocks_count,
    ] {
        let mut tx = Transaction::begin(15, 4096, true, true);
        tx.add_write(fs.sb.blocks_count - 1, vec![77; BS]).unwrap();
        tx.add_write(target, vec![0; BS]).unwrap();
        refused_unchanged(publish(&fs, &disk, &tx));
    }
}

#[test]
fn committed_alias_and_checksumming_directory_damage_are_refused_before_replay() {
    use voryael_ext4::transaction::Transaction;
    let disk = Disk::fresh();
    let fs = disk.mount();
    let ino = fs
        .create_with_data_at(2.into(), b"one", 0o600, b"keep")
        .unwrap();
    fs.create_with_data_at(2.into(), b"two", 0o600, b"other")
        .unwrap();
    let inode = fs.stat_ino(ino).unwrap();
    let offset = (ino as usize - 1) * 256;
    let block = fs.groups[0].inode_table + (offset / BS) as u64;
    let mut table = fs.read_block(block).unwrap();
    let raw = &mut table[offset % BS..offset % BS + 256];
    // Point a valid checksummed file extent at the journal itself.
    let journal = (journal_offset(&fs) / BS) as u32;
    raw[60..64].copy_from_slice(&journal.to_le_bytes());
    let (lo, hi) = fs
        .csum
        .compute_inode_checksum(ino, inode.generation, raw)
        .unwrap();
    raw[124..126].copy_from_slice(&lo.to_le_bytes());
    raw[130..132].copy_from_slice(&hi.to_le_bytes());
    assert!(fs.csum.verify_inode(ino, inode.generation, raw));
    let mut tx = Transaction::begin(35, 4096, true, true);
    tx.add_write(block, table).unwrap();
    refused_unchanged(publish(&fs, &disk, &tx));

    let root = fs.stat_ino(2u32).unwrap();
    let dir = fs.map_inode_logical(&root, 0).unwrap().unwrap();
    let mut bytes = fs.read_block(dir).unwrap();
    let pos = bytes.windows(3).position(|s| s == b"two").unwrap();
    bytes[pos..pos + 3].copy_from_slice(b"one");
    for restamp in [false, true] {
        if restamp {
            assert!(fs.csum.patch_dir_entry_tail(2, root.generation, &mut bytes));
        }
        let mut tx = Transaction::begin(36, 4096, true, true);
        tx.add_write(dir, bytes.clone()).unwrap();
        refused_unchanged(publish(&fs, &disk, &tx));
    }
}

#[test]
fn unmount_errors_are_reported_and_restartable() {
    let d = Disk::fresh();
    let fs = d.mount();
    fs.apply_create("/durable", 0o600).unwrap();
    let image = d.snapshot();
    d.0.lock().unwrap().trace = Some(Vec::new());
    fs.finish().unwrap();
    let n = d.0.lock().unwrap().trace.take().unwrap().len();
    let clean = d.snapshot();
    assert!(n >= 3);
    for stop in 0..n {
        let d = Disk::new(image.clone());
        let fs = d.mount();
        d.0.lock().unwrap().fail = Some(stop);
        assert!(fs.finish().is_err());
        d.0.lock().unwrap().fail = None;
        let fs = d.mount();
        fs.lookup_at(2u32, b"durable").unwrap();
        fs.finish().unwrap();
        assert!(d.snapshot() == clean);
    }
}

#[test]
fn standalone_failed_sync_retires_writer_until_recovery() {
    let disk = Disk::fresh();
    let fs = disk.mount();
    fs.create_with_data_at(2.into(), b"saved", 0o600, b"last commit")
        .unwrap();
    disk.0.lock().unwrap().fail = Some(0);
    assert!(fs.flush().is_err());
    disk.0.lock().unwrap().fail = None;
    let before = disk.snapshot();
    assert!(fs.check_writable().is_err());
    assert!(fs.apply_unlink("/saved").is_err());
    assert!(fs.finish().is_err());
    assert!(before == disk.snapshot());
    let fs = disk.mount();
    assert!(fs.lookup_at(2u32, b"saved").is_ok());
    fs.finish().unwrap();
}

#[test]
fn create_with_payload_publishes_all_or_nothing() {
    let d = Disk::fresh();
    let fs = d.mount();
    let dir = voryael_ext4::InodeRef::any(2);
    let payload = vec![0x51; 8193];
    let initial = d.snapshot();
    d.0.lock().unwrap().trace = Some(Vec::new());
    fs.create_with_data_at(dir, b"save", 0o600, &payload)
        .unwrap();
    let trace = d.0.lock().unwrap().trace.take().unwrap();
    for stop in 0..trace.len() {
        let d = Disk::new(initial.clone());
        let fs = d.mount();
        d.0.lock().unwrap().fail = Some(stop);
        assert!(fs
            .create_with_data_at(dir, b"save", 0o600, &payload)
            .is_err());
        drop(fs);
        d.0.lock().unwrap().fail = None;
        let fs = d.mount();
        match fs.lookup_at(dir, b"save") {
            Ok(id) => {
                let mut out = vec![0; payload.len()];
                assert_eq!(fs.read_ino(id, 0, &mut out).unwrap(), payload.len());
                assert_eq!(out, payload);
            }
            Err(Error::NotFound) => (),
            other => panic!("error after interruption {stop}: {other:?}"),
        }
        fs.finish().unwrap();
    }
    fs.finish().unwrap();
    let path = oracle("create-payload", &d.snapshot(), false);
    assert_eq!(cat(&path, "/save"), payload);
}

#[test]
fn replacement_recovers_only_complete_versions_under_reordered_sector_loss() {
    let d = Disk::fresh();
    let fs = d.mount();
    let old = vec![0x37; BS * 2 + 1];
    let new = vec![0x86; BS * 4 - 1];
    let id = fs
        .create_with_data_at(2.into(), b"save", 0o600, &old)
        .unwrap();
    let mut stable = d.snapshot();
    d.0.lock().unwrap().trace = Some(Vec::new());
    fs.replace_inode(id.into(), &new).unwrap();
    let events = d.0.lock().unwrap().trace.take().unwrap();
    let mut phase = 0;
    let mut pending = Vec::new();
    let mut cuts = 0;
    for event in events {
        match event {
            Event::Write(at, bytes) => {
                for (i, sector) in bytes.chunks_exact(512).enumerate() {
                    pending.push((at + i * 512, sector.to_vec()));
                }
            }
            Event::Flush => {
                // Any subset of the writes since the preceding fence may
                // reach stable storage. Include non-prefix sector mixtures.
                for mask in 0..16u64 {
                    let mut image = stable.clone();
                    for (i, (at, sector)) in pending.iter().enumerate() {
                        if mask & (1 << (i % 4)) != 0 {
                            image[*at..*at + 512].copy_from_slice(sector);
                        }
                    }
                    let interrupted = Disk::new(image);
                    let recovered = interrupted.mount();
                    let expected = if phase > 2 || (phase == 2 && mask & 1 != 0) {
                        &new
                    } else {
                        &old
                    };
                    let mut data = vec![0; new.len() + 1];
                    let n = recovered.read_ino(id, 0, &mut data).unwrap();
                    assert!(&data[..n] == expected, "phase {phase}, sector mask {mask}");
                    recovered.finish().unwrap();
                    cuts += 1;
                }
                for (at, sector) in pending.drain(..) {
                    stable[at..at + 512].copy_from_slice(&sector);
                }
                phase += 1;
            }
        }
    }
    assert_eq!(phase, 5);
    println!("{cuts} mixed-sector replacement cuts recovered");
    fs.finish().unwrap();
    let path = oracle("replace", &d.snapshot(), false);
    assert!(cat(&path, "/save") == new);
}

#[test]
fn payload_growth_and_limits_preserve_namespace_and_free_counts() {
    let disk = Disk::fresh();
    let fs = disk.mount();
    let dir = fs.apply_mkdir("/many", 0o700).unwrap();
    let before = fs.free_blocks().unwrap();
    let mut blocks = 0;
    for n in 0..40 {
        let name = format!("{n:03}{}", "x".repeat(220));
        let bytes = vec![n; [0, 1, 4095, 4096, 4097][n as usize % 5]];
        fs.create_with_data_at(dir.into(), name.as_bytes(), 0o600, &bytes)
            .unwrap();
        blocks += bytes.len().div_ceil(BS) as u64;
    }
    let extra = fs.stat_ino(dir).unwrap().size / BS as u64 - 1;
    assert!(extra >= 2);
    assert_eq!(fs.free_blocks().unwrap(), before - blocks - extra);
    let max = vec![0x67; 2 << 20];
    let id = fs
        .create_with_data_at(dir.into(), b"large", 0o600, &max)
        .unwrap();
    let remaining = fs.free_blocks().unwrap();
    assert_eq!(remaining, before - blocks - extra - 512);
    assert!(fs
        .create_with_data_at(dir.into(), b"large", 0o600, b"wrong")
        .is_err());
    assert!(fs
        .replace_inode(id.into(), &vec![0; max.len() + 1])
        .is_err());
    assert_eq!(fs.free_blocks().unwrap(), remaining);
    fs.finish().unwrap();
    let path = oracle("growth", &disk.snapshot(), false);
    assert!(cat(&path, "/many/large") == max);
}

#[test]
fn dirty_ring_replays_natively_and_with_e2fsck() {
    let d = Disk::fresh();
    let fs = d.mount();
    let at = journal_offset(&fs);
    fs.finish().unwrap();
    let mut bytes = d.snapshot();
    update_sequence(&mut bytes, at, 1023);
    let d = Disk::new(bytes);
    let fs = d.mount();
    let mut before = d.snapshot();
    d.0.lock().unwrap().trace = Some(Vec::new());
    fs.apply_mkdir("/wrapped", 0o700).unwrap();
    let events = d.0.lock().unwrap().trace.take().unwrap();
    for e in events {
        if let Event::Write(pos, data) = e {
            before[pos..pos + data.len()].copy_from_slice(&data);
            if pos == at {
                break;
            }
        }
    }
    drop(fs);
    assert_eq!(
        u32::from_be_bytes(before[at + 28..at + 32].try_into().unwrap()),
        1023
    );
    if let Some(path) = std::env::var_os("VORYAEL_EXT4_WRAP_FIXTURE") {
        use std::io::Write;
        fs::File::create_new(path)
            .unwrap()
            .write_all(&before)
            .unwrap();
    }
    let path = oracle("external-replay", &before, true);
    let replayed = Disk::new(fs::read(path).unwrap());
    let external = replayed.mount();
    external.lookup_at(2u32, b"wrapped").unwrap();
    external.finish().unwrap();
    let native = Disk::new(before.clone());
    let fs = native.mount();
    fs.lookup_at(2u32, b"wrapped").unwrap();
    fs.finish().unwrap();
    native.mount().finish().unwrap();
    oracle("native-replay", &native.snapshot(), false);
    // Interrupt recovery itself at each write and barrier, then recover
    // again from the exact prefix the device accepted.
    let trace = Disk::new(before.clone());
    trace.0.lock().unwrap().trace = Some(Vec::new());
    let mounted = trace.mount();
    let operations = trace.0.lock().unwrap().trace.take().unwrap().len();
    drop(mounted);
    for stop in 0..operations {
        let d = Disk::new(before.clone());
        d.0.lock().unwrap().fail = Some(stop);
        assert!(Filesystem::mount_recovering(d.clone()).is_err());
        d.0.lock().unwrap().fail = None;
        let fs = d.mount();
        fs.lookup_at(2u32, b"wrapped").unwrap();
        fs.finish().unwrap();
    }
    before[at + BS + 99] ^= 1;
    let damaged = Disk::new(before.clone());
    assert!(matches!(
        Filesystem::mount_recovering(damaged.clone()),
        Err(Error::BadChecksum { .. })
    ));
    assert_eq!(damaged.snapshot(), before);
}

#[test]
fn split_mount_markers_only_and_reject_wrong_features_without_mutation() {
    let d = Disk::fresh();
    let clean = d.snapshot();
    let fs = d.mount();
    let marked = d.snapshot();
    drop(fs);
    for (first, second) in [(&clean, &marked), (&marked, &clean)] {
        let mut cut = first.clone();
        cut[1536..2048].copy_from_slice(&second[1536..2048]);
        let disk = Disk::new(cut);
        disk.mount().finish().unwrap();
        assert_eq!(disk.snapshot(), clean);
    }
    for (field, bit) in [(0x78, 1), (0x3fc, 2), (0x60, 4)] {
        let mut bad = clean.clone();
        bad[1024 + field] ^= bit;
        if field == 0x60 {
            bad[1024 + 0x78] ^= 1;
        }
        let disk = Disk::new(bad.clone());
        assert!(Filesystem::mount_recovering(disk.clone()).is_err());
        assert_eq!(disk.snapshot(), bad);
    }
    for (field, bit) in [(0x5d, 4), (0x62, 2), (0x65, 2), (0x5c, 4)] {
        let mut bad = clean.clone();
        bad[1024 + field] ^= bit;
        let crc = linux_crc32c(!0, &bad[1024..2044]);
        bad[2044..2048].copy_from_slice(&crc.to_le_bytes());
        let disk = Disk::new(bad.clone());
        assert!(Filesystem::mount_recovering(disk.clone()).is_err());
        assert_eq!(disk.snapshot(), bad);
    }
}

#[test]
fn revoke_across_sequence_rollover_and_ignore_incomplete_tail() {
    use voryael_ext4::transaction::Transaction;
    let disk = Disk::fresh();
    let fs = disk.mount();
    let id = fs.apply_create("/probe", 0o600).unwrap();
    fs.apply_pwrite_ino(id, 0, b"original").unwrap();
    let block = fs
        .map_inode_logical(&fs.stat_ino(id).unwrap(), 0)
        .unwrap()
        .unwrap();
    let at = journal_offset(&fs);
    let header = jbd2::read_superblock(&fs).unwrap().unwrap();
    let mut image = disk.snapshot();
    let mut pos = at + BS;
    for seq in [u32::MAX, 0, 1] {
        let mut tx = Transaction::begin(seq, 4096, true, true);
        if seq == 0 {
            tx.add_revoke(block);
        } else {
            tx.add_write(block, vec![0xab; BS]).unwrap();
        }
        let mut log = tx.commit_for(&header).unwrap();
        if seq == 1 {
            log.pop();
        }
        for bytes in log {
            image[pos..pos + BS].copy_from_slice(&bytes);
            pos += BS;
        }
    }
    image[at + 28..at + 32].copy_from_slice(&1u32.to_be_bytes());
    update_sequence(&mut image, at, u32::MAX);
    let disk = Disk::new(image);
    let fs = disk.mount();
    let mut out = [0; 8];
    fs.read_ino(id, 0, &mut out).unwrap();
    assert_eq!(&out, b"original");
    fs.finish().unwrap();
    oracle("revocation", &disk.snapshot(), false);
}

#[test]
fn baseline_same_32_files() {
    let d = Disk::fresh();
    let t = Instant::now();
    let fs = d.mount();
    println!("mount {:?}", t.elapsed());
    let data = vec![42; 65536];
    let t = Instant::now();
    for n in 0..32 {
        let id = fs.apply_create(&format!("/f{n}"), 0o600).unwrap();
        fs.apply_pwrite_ino(id, 0, &data).unwrap();
    }
    println!("create {:?}", t.elapsed());
    let t = Instant::now();
    let mut out = vec![0; 65536];
    for n in 0..32 {
        let id = fs.lookup_at(2u32, format!("f{n}").as_bytes()).unwrap();
        assert_eq!(fs.read_ino(id, 0, &mut out).unwrap(), out.len());
        assert_eq!(out, data);
    }
    println!("read {:?}", t.elapsed());
    let t = Instant::now();
    for n in 0..32 {
        fs.apply_unlink(&format!("/f{n}")).unwrap();
    }
    println!("delete {:?}", t.elapsed());
    fs.finish().unwrap();
    oracle("bench", &d.snapshot(), false);
}

#[test]
fn fail_each_write_and_barrier_and_cut_each_sector() {
    let d = Disk::fresh();
    let fs = d.mount();
    let journal = journal_offset(&fs);
    let before = d.snapshot();
    d.0.lock().unwrap().trace = Some(Vec::new());
    fs.apply_mkdir("/pending", 0o700).unwrap();
    let events = d.0.lock().unwrap().trace.take().unwrap();
    drop(fs);
    let published = events
        .iter()
        .position(|e| matches!(e,Event::Write(pos,_) if *pos==journal))
        .unwrap();
    assert_eq!(
        events.iter().filter(|e| matches!(e, Event::Flush)).count(),
        5
    );
    for n in 0..events.len() {
        let d = Disk::new(before.clone());
        let fs = d.mount();
        d.0.lock().unwrap().fail = Some(n);
        assert!(
            fs.apply_mkdir("/pending", 0o700).is_err(),
            "failure ignored at {n}"
        );
        d.0.lock().unwrap().fail = None;
        assert!(fs.apply_create("/later", 0o600).is_err());
        assert!(fs.finish().is_err());
        let fs = d.mount();
        assert_eq!(
            fs.lookup_at(2u32, b"pending").is_ok(),
            n > published,
            "event {n}"
        );
        fs.finish().unwrap();
    }
    let mut durable = before;
    let mut staged = durable.clone();
    let mut cuts = 0;
    let mut committed = false;
    for (n, e) in events.iter().enumerate() {
        match e {
            Event::Flush => {
                durable.copy_from_slice(&staged);
                committed = n > published;
            }
            Event::Write(at, bytes) => {
                // Power loss: previous barriers are stable. Persist a sector
                // prefix of only this command, losing other unfenced writes.
                for prefix in (512..=bytes.len()).step_by(512) {
                    let mut image = durable.clone();
                    image[*at..*at + prefix].copy_from_slice(&bytes[..prefix]);
                    let d = Disk::new(image);
                    cuts += 1;
                    match Filesystem::mount_recovering(d.clone()) {
                        Ok(fs) => {
                            let expected = committed || n == published;
                            assert_eq!(
                                fs.lookup_at(2u32, b"pending").is_ok(),
                                expected,
                                "event {n} prefix {prefix}"
                            );
                            fs.finish().unwrap();
                        }
                        Err(e) => panic!("event {n} prefix {prefix}: {e}"),
                    }
                }
                staged[*at..*at + bytes.len()].copy_from_slice(bytes);
            }
        }
    }
    println!(
        "{} injected failures; {cuts} sector cuts recovered",
        events.len()
    );
}

#[test]
fn allocation_exhaustion_and_serialized_concurrent_writers() {
    let d = Disk::fresh();
    let fs = Arc::new(d.mount());
    let writers: Vec<_> = (0..4)
        .map(|w| {
            let fs = fs.clone();
            std::thread::spawn(move || {
                for n in 0..16 {
                    let id = fs.apply_create(&format!("/w{w}-{n}"), 0o600).unwrap();
                    fs.apply_pwrite_ino(id, 0, &[w; 4096]).unwrap();
                }
            })
        })
        .collect();
    for w in writers {
        w.join().unwrap();
    }
    let fs = Arc::into_inner(fs).unwrap();
    let id = fs.apply_create("/fill", 0o600).unwrap();
    let mut full = false;
    for n in 0..SIZE / 65536 {
        match fs.apply_pwrite_ino(id, (n * 65536) as u64, &[7; 65536]) {
            Ok(size) => assert_eq!(size, ((n + 1) * 65536) as u64),
            Err(Error::NoSpaceLeftOnDevice) => {
                full = true;
                break;
            }
            other => panic!("unexpected allocation result {other:?}"),
        }
    }
    assert!(full);
    let available = fs.free_blocks().unwrap();
    assert!(matches!(
        fs.create_with_data_at(2.into(), b"overflow", 0o600, &[1; 65536]),
        Err(Error::NoSpaceLeftOnDevice)
    ));
    assert!(matches!(
        fs.lookup_at(2u32, b"overflow"),
        Err(Error::NotFound)
    ));
    assert_eq!(fs.free_blocks().unwrap(), available);
    fs.apply_unlink("/fill").unwrap();
    fs.finish().unwrap();
    oracle("stress", &d.snapshot(), false);
    let fs = d.mount();
    for w in 0..4 {
        for n in 0..16 {
            let id = fs.lookup_at(2u32, format!("w{w}-{n}").as_bytes()).unwrap();
            let mut out = [0; 4096];
            assert_eq!(fs.read_ino(id, 0, &mut out).unwrap(), 4096);
            assert_eq!(out, [w; 4096]);
        }
    }
    fs.finish().unwrap();
}
