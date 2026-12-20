//! Offline recovery for a private v5 profile in a regular installed disk
//! image. Source never opens for writing. No partition editing or retirement.
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    fs::{self, File, OpenOptions},
    io::Read,
    os::unix::fs::{FileExt, OpenOptionsExt},
    path::Path,
    sync::Arc,
};
use voryael_ext4::{mkfs, Filesystem};
use voryael_fs::{
    disk::{BlockDevice, VoryaelFs},
    ext4::{DurableDevice, Ext4, Sectors, SystemRoot},
    partition, FsError,
};

const SECTORS: usize = 32768;
const OUTPUT: u64 = 32 << 20;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct Image(File, usize);
impl BlockDevice for Image {
    fn block_count(&self) -> usize {
        self.1
    }
    fn read_block(&mut self, n: usize, b: &mut [u8; 512]) -> std::result::Result<(), FsError> {
        if n >= self.1 {
            return Err(FsError::InvalidBlockNumber);
        }
        self.0
            .read_exact_at(b, n as u64 * 512)
            .map_err(|_| FsError::IoError)
    }
    fn write_block(&mut self, _: usize, _: &[u8; 512]) -> std::result::Result<(), FsError> {
        Err(FsError::PermissionDenied)
    }
}

// v5 replay, if required, is private to this snapshot.
struct Snapshot(Vec<[u8; 512]>);
impl BlockDevice for Snapshot {
    fn block_count(&self) -> usize {
        self.0.len()
    }
    fn read_block(&mut self, n: usize, b: &mut [u8; 512]) -> std::result::Result<(), FsError> {
        *b = *self.0.get(n).ok_or(FsError::InvalidBlockNumber)?;
        Ok(())
    }
    fn write_block(&mut self, n: usize, b: &[u8; 512]) -> std::result::Result<(), FsError> {
        *self.0.get_mut(n).ok_or(FsError::InvalidBlockNumber)? = *b;
        Ok(())
    }
}

struct Output(Image);
impl BlockDevice for Output {
    fn block_count(&self) -> usize {
        self.0.block_count()
    }
    fn read_block(&mut self, n: usize, out: &mut [u8; 512]) -> std::result::Result<(), FsError> {
        self.0.read_block(n, out)
    }
    fn write_block(&mut self, n: usize, data: &[u8; 512]) -> std::result::Result<(), FsError> {
        if n >= self.block_count() {
            return Err(FsError::InvalidBlockNumber);
        }
        self.0
             .0
            .write_all_at(data, n as u64 * 512)
            .map_err(|_| FsError::IoError)
    }
}
impl DurableDevice for Output {
    fn barrier(&mut self) -> std::result::Result<(), FsError> {
        self.0 .0.sync_all().map_err(|_| FsError::IoError)
    }
}

struct Entry {
    path: String,
    id: u32,
    metadata: (u16, u16, u16),
    dir: bool,
    size: u64,
    hash: Option<[u8; 32]>,
}

fn inventory(fs: &mut VoryaelFs<Snapshot>) -> Result<Vec<Entry>> {
    let mut pending = vec![String::new()];
    let mut entries = Vec::new();
    let mut required = 0u64;
    while let Some(path) = pending.pop() {
        if path.len() + "/profile".len() > 1024 {
            return Err("export path exceeds VFS limit".into());
        }
        let id = fs.resolve(&path)?;
        let (size, dir) = fs.stat(id)?;
        let metadata = fs.permissions(id)?;
        if metadata.0 & !0o7777 != 0 {
            return Err("invalid source permissions".into());
        }
        if dir {
            for (name, _) in fs.list(&path)? {
                if name.contains(['/', '\0']) || matches!(name.as_str(), "" | "." | "..") {
                    return Err("invalid source name".into());
                }
                pending.push(format!("{path}/{name}"));
            }
        }
        required = required
            .checked_add(if dir { 1 } else { size.div_ceil(4096) })
            .ok_or("size overflow")?;
        // Bound total logical data including holes. Leave room for metadata
        // and reject oversized sparse exports before creating any file.
        if required > 5120 {
            return Err("profile exceeds 20 MiB export budget".into());
        }
        entries.push(Entry {
            path,
            id,
            dir,
            size,
            metadata,
            hash: None,
        });
    }
    Ok(entries)
}

fn export(source: &Path, slot: usize, output: &Path, installed: bool) -> Result<()> {
    if !matches!(slot, 3 | 4) || !source.symlink_metadata()?.is_file() {
        return Err("expected regular disk image and GPT profile 3 or 4".into());
    }
    let file = File::open(source)?;
    let len = file.metadata()?.len();
    if !file.metadata()?.is_file() || len % 512 != 0 {
        return Err("invalid disk image".into());
    }
    let mut src = Image(file, usize::try_from(len / 512)?);
    let (start, count) = partition::select(&mut src, slot)?;
    if (start, count) != (4096 + (slot - 3) * SECTORS, SECTORS) {
        return Err("unexpected profile geometry".into());
    }
    let mut snapshot = Snapshot(vec![[0; 512]; count]);
    for (i, b) in snapshot.0.iter_mut().enumerate() {
        src.read_block(start + i, b)?;
    }
    let source_hash = Sha256::digest(snapshot.0.as_flattened());
    let mut old = VoryaelFs::mount(snapshot)?;
    let uid = 1000 + (slot - 3) as u16;
    if old.superblock().total_blocks + voryael_fs::journal::JOURNAL_BLOCKS != count
        || old.permissions(1)? != (0o700, uid, uid)
    {
        return Err("unprovisioned or mismatched account".into());
    }
    let mut entries = inventory(&mut old)?;
    let logical: u64 = entries.iter().filter(|e| !e.dir).map(|e| e.size).sum();
    let restricted = entries
        .iter()
        .filter(|e| {
            let (mode, owner, group) = e.metadata;
            owner != uid || group != uid || mode & 0o7000 != 0
        })
        .count();
    println!("GPT {slot}: {} entries, {logical} logical bytes, {restricted} entries outside private account policy",entries.len());
    if installed && restricted != 0 {
        return Err(
            "installed migration would make entries inaccessible; use standalone export".into(),
        );
    }
    let output_size = if installed {
        SECTORS as u64 * 512
    } else {
        OUTPUT
    };
    let mut uuid = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut uuid)?;
    uuid[6] = (uuid[6] & 15) | 0x40;
    uuid[8] = (uuid[8] & 63) | 0x80;
    // Publish atomically only after cold verification. A crash may leave a
    // clearly named private partial file, never a partial final destination.
    if output.try_exists()? {
        return Err("destination already exists".into());
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temporary = parent.join(format!(".profile-{}.partial", hex(&uuid)));
    let file = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .mode(0o600)
        .open(&temporary)?;
    file.set_len(output_size)?;
    let disk = Arc::new(Sectors::exclusive(Output(Image(
        file.try_clone()?,
        output_size as usize / 512,
    )))?);
    mkfs::format(
        disk.as_ref(),
        if installed {
            "Voryael"
        } else {
            "Profile export"
        },
        uuid,
    )?;
    let mut new = Filesystem::mount_recovering(disk.clone())?;
    let required: u64 = entries
        .iter()
        .map(|e| if e.dir { 1 } else { e.size.div_ceil(4096) })
        .sum();
    if new.free_blocks()? < required || u64::from(new.sb.free_inodes_count) < entries.len() as u64 {
        return Err("insufficient ext4 blocks or inodes".into());
    }
    for entry in &mut entries {
        let path = format!("/profile{}", entry.path);
        let id = if entry.dir {
            new.apply_mkdir(&path, 0o700)?
        } else {
            new.apply_create(&path, 0o600)?
        };
        if !entry.dir {
            let mut digest = Sha256::new();
            let mut offset = 0;
            while offset < entry.size {
                let chunk = old.read_range(entry.id, offset, 65536)?;
                if chunk.is_empty() {
                    return Err("short source read".into());
                }
                if chunk.iter().any(|b| *b != 0) {
                    new.apply_pwrite_ino(id, offset, &chunk)?;
                }
                digest.update(&chunk);
                offset += chunk.len() as u64;
            }
            if new.stat_ino(id)?.size != entry.size {
                new.apply_truncate_ino(id, entry.size)?;
            }
            entry.hash = Some(digest.finalize().into());
        }
        let (mode, user, group) = entry.metadata;
        new.apply_chown_ino(id, user.into(), group.into())?;
        new.apply_chmod_ino(id, mode)?;
    }
    new.fresh_read()?;
    let physical = voryael_ext4::verify::verify(&new)?;
    if !physical.is_clean() || !physical.warnings.is_empty() || !new.audit(8192, 8192)?.is_clean() {
        return Err("ext4 export failed structural verification".into());
    }
    new.finish()?;
    drop(disk);
    file.sync_all()?;
    let check = Ext4::inspect(Image(file, output_size as usize / 512))?;
    if check.superblock().uuid != uuid {
        return Err("export UUID changed".into());
    }
    for entry in &entries {
        let path = format!("/profile{}", entry.path);
        let id = check.resolve(&path)?;
        let stat = check.metadata(id)?;
        let (mode, user, group) = entry.metadata;
        if (stat.mode & 0o7777, stat.uid, stat.gid, stat.is_dir())
            != (mode, user.into(), group.into(), entry.dir)
        {
            return Err(format!("metadata mismatch {path:?}").into());
        }
        println!(
            "verified {} {user}:{group} {mode:04o} {path:?}",
            if entry.dir { "dir" } else { "file" }
        );
        if let Some(expected) = entry.hash {
            if !stat.is_file() || stat.size != entry.size {
                return Err("export size mismatch".into());
            }
            let mut digest = Sha256::new();
            let mut offset = 0;
            while offset < entry.size {
                let chunk = check.read_range(id, offset, 65536)?;
                if chunk.is_empty() {
                    return Err("short verification read".into());
                }
                digest.update(&chunk);
                offset += chunk.len() as u64;
            }
            let actual: [u8; 32] = digest.finalize().into();
            if actual != expected {
                return Err(format!("content mismatch {path:?}").into());
            }
            println!("sha256 {} {path:?}", hex(&actual));
        }
    }
    let mut after = Sha256::new();
    let mut b = [0; 512];
    for i in 0..count {
        src.read_block(start + i, &mut b)?;
        after.update(b);
    }
    if after.finalize() != source_hash {
        return Err("source changed during export".into());
    }
    if partition::select(&mut src, slot)? != (start, count) {
        return Err("source partition changed during export".into());
    }
    // hard_link fails without overwriting if a destination appeared meanwhile.
    fs::hard_link(&temporary, output)?;
    let directory = File::open(parent)?;
    directory.sync_all()?;
    fs::remove_file(temporary)?;
    directory.sync_all()?;
    println!(
        "Verified GPT {slot}, UID {uid}, {} entries, source SHA256 {}, ext4 UUID {}",
        entries.len(),
        hex(&source_hash),
        hex(&uuid)
    );
    Ok(())
}
fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // Internal modes used only on the migration tool's private regular files.
    if let [flag, source] = args.as_slice() {
        if flag == "--check-unused-slot" {
            if !fs::symlink_metadata(source)?.is_file() {
                return Err("expected regular image".into());
            }
            let file = File::open(source)?;
            let mut dev = Image(
                file.try_clone()?,
                usize::try_from(file.metadata()?.len() / 512)?,
            );
            if partition::select(&mut dev, 4)? != (36864, SECTORS) {
                return Err("unexpected unused volume geometry".into());
            }
            let mut pristine = Snapshot(vec![[0; 512]; SECTORS]);
            VoryaelFs::format(&mut pristine)?;
            let mut sector = [0; 512];
            for (i, expected) in pristine.0.iter().enumerate() {
                dev.read_block(36864 + i, &mut sector)?;
                if sector != *expected {
                    return Err("unused slot differs from a pristine v5 template".into());
                }
            }
            return Ok(());
        }
    }
    if let [flag, input, output] = args.as_slice() {
        if flag == "--system-root" {
            if !fs::symlink_metadata(input)?.is_file() || fs::metadata(input)?.len() != 512 {
                return Err("expected account record".into());
            }
            let mut record = [0; 512];
            File::open(input)?.read_exact(&mut record)?;
            if &record[..8] != b"VACCEXT4" {
                return Err("invalid account record".into());
            }
            let file = OpenOptions::new()
                .create_new(true)
                .read(true)
                .write(true)
                .mode(0o600)
                .open(output)?;
            file.set_len(SECTORS as u64 * 512)?;
            return Ok(SystemRoot::provision(
                Output(Image(file, SECTORS)),
                record[240..256].try_into()?,
                &record,
                || 0,
            )?);
        }
    }
    let installed = args.first().is_some_and(|flag| flag == "--installed-slot");
    let [source, slot, output] = &args[usize::from(installed)..] else {
        return Err("usage: export_profile DISK.img 3|4 NEW.ext4".into());
    };
    export(
        Path::new(source),
        slot.to_str().ok_or("invalid slot")?.parse()?,
        Path::new(output),
        installed,
    )
}
