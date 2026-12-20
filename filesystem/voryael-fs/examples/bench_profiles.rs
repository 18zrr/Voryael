//! Same account operations and stable-storage barriers on new regular files.
use std::{
    env,
    fs::{File, OpenOptions},
    os::unix::fs::{FileExt, OpenOptionsExt},
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Arc,
    },
    time::Instant,
};
use voryael_fs::{
    cache::Cached,
    disk::{BlockDevice, VoryaelFs},
    ext4::{DurableDevice, PrivateProfile},
    vfs::AccountVolume,
    FsError,
};

const SECTORS: usize = 32768;
const UUID: [u8; 16] = *b"bench-disposable";

#[derive(Clone)]
struct Disk {
    file: Arc<File>,
    counters: Arc<[AtomicU64; 3]>,
}

impl BlockDevice for Disk {
    fn block_count(&self) -> usize {
        SECTORS
    }
    fn read_block(&mut self, n: usize, out: &mut [u8; 512]) -> Result<(), FsError> {
        if n >= SECTORS {
            return Err(FsError::InvalidBlockNumber);
        }
        self.counters[0].fetch_add(512, Relaxed);
        self.file
            .read_exact_at(out, n as u64 * 512)
            .map_err(|_| FsError::IoError)
    }
    fn write_block(&mut self, n: usize, bytes: &[u8; 512]) -> Result<(), FsError> {
        if n >= SECTORS {
            return Err(FsError::InvalidBlockNumber);
        }
        self.counters[1].fetch_add(512, Relaxed);
        self.file
            .write_all_at(bytes, n as u64 * 512)
            .map_err(|_| FsError::IoError)
    }
    fn sync(&mut self) -> Result<(), FsError> {
        self.counters[2].fetch_add(1, Relaxed);
        self.file.sync_all().map_err(|_| FsError::IoError)
    }
}
impl DurableDevice for Disk {
    fn barrier(&mut self) -> Result<(), FsError> {
        self.sync()
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [kind, path] = args.as_slice() else {
        return Err("bench_profiles v5|ext4 NEW.img".into());
    };
    let ext4 = match kind.as_str() {
        "v5" => false,
        "ext4" => true,
        _ => return Err("expected v5 or ext4".into()),
    };
    let file = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    file.set_len(SECTORS as u64 * 512)?;
    let mut disk = Disk {
        file: Arc::new(file),
        counters: Arc::default(),
    };
    if ext4 {
        PrivateProfile::provision(disk.clone(), UUID, 1000, || 1700000000)?;
    } else {
        VoryaelFs::format(&mut disk)?;
        let mut fs = VoryaelFs::mount(Cached::new(disk.clone()))?;
        fs.chmod("/", 0o700)?;
        fs.chown("/", 1000, 1000)?;
        fs.flush()?;
    }
    let report = |op: &str, start: Instant| {
        let us = start.elapsed().as_micros();
        let [read, write, sync] = disk.counters.each_ref().map(|n| n.swap(0, Relaxed));
        println!("{kind} {op} {us} us, read={read} written={write} barriers={sync}");
    };
    for counter in disk.counters.iter() {
        counter.store(0, Relaxed);
    }
    let mount = || -> Result<Box<dyn AccountVolume>, FsError> {
        if ext4 {
            Ok(Box::new(PrivateProfile::mount(
                disk.clone(),
                UUID,
                1000,
                || 1700000000,
            )?))
        } else {
            let mut fs = VoryaelFs::mount(Cached::new(disk.clone()))?;
            fs.set_user(1000, 1000);
            Ok(Box::new(fs))
        }
    };
    let start = Instant::now();
    let mut fs = mount()?;
    report("mount", start);
    for size in [4096, 65536] {
        let data: Vec<_> = (0..size).map(|i| (i % 251) as u8).collect();
        let names: Vec<_> = (0..32).map(|n| format!("f{n}")).collect();
        for op in ["create", "read", "delete"] {
            if op == "read" {
                // Every mutation returned success, but no clean unmount.
                drop(fs);
                let start = Instant::now();
                fs = mount()?;
                report("reopen", start);
            }
            let mut samples = [0u128; 32];
            let start = Instant::now();
            for (name, latency) in names.iter().zip(samples.iter_mut()) {
                let then = Instant::now();
                match op {
                    "create" => {
                        fs.create_with_data(name, &data)?;
                    }
                    "read" => {
                        let id = fs.resolve(name)?;
                        assert!(fs.contents(id)? == data);
                    }
                    _ => fs.unlink(name)?,
                }
                *latency = then.elapsed().as_nanos();
            }
            let elapsed = start.elapsed().as_secs_f64();
            report(op, start);
            samples.sort_unstable();
            println!(
                "32 x {size}, p50={:.2} us p95={:.2} us {:.2} ops/s {:.2} payload MiB/s",
                samples[15] as f64 / 1e3,
                samples[30] as f64 / 1e3,
                32. / elapsed,
                if op == "delete" {
                    0.
                } else {
                    32. * size as f64 / 1048576. / elapsed
                }
            );
        }
    }
    let start = Instant::now();
    fs.unmount()?;
    report("unmount", start);
    Ok(())
}
