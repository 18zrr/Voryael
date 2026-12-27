//! Create a new disposable ext4 developer disk or dedicated Live USB image.
use std::{
    fs::{File, OpenOptions},
    io::Read,
    os::unix::fs::{FileExt, OpenOptionsExt},
};
use voryael_storage::{
    ext4::{DurableDevice, PrivateProfile},
    live::{Medium, MARKER, SECTORS, START},
    BlockDevice, FsError,
};

struct Volume(File);
fn offset(n: usize) -> Result<u64, FsError> {
    if n >= SECTORS {
        return Err(FsError::InvalidBlockNumber);
    }
    Ok(((START + n) * 512) as u64)
}
impl BlockDevice for Volume {
    fn block_count(&self) -> usize {
        SECTORS
    }
    fn read_block(&mut self, n: usize, b: &mut [u8; 512]) -> Result<(), FsError> {
        self.0
            .read_exact_at(b, offset(n)?)
            .map_err(|_| FsError::IoError)
    }
    fn write_block(&mut self, n: usize, b: &[u8; 512]) -> Result<(), FsError> {
        self.0
            .write_all_at(b, offset(n)?)
            .map_err(|_| FsError::IoError)
    }
}
impl DurableDevice for Volume {
    fn barrier(&mut self) -> Result<(), FsError> {
        self.0.sync_data().map_err(|_| FsError::IoError)
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or("missing new image path")?;
    let mib: usize = args
        .next()
        .and_then(|s| s.into_string().ok())
        .ok_or("missing MiB")?
        .parse()?;
    let kind = match args.next() {
        None => Medium::Developer,
        Some(flag) if flag == "--usb" => Medium::Usb,
        _ => return Err("data_image NEW.img 18..4096 [--usb]".into()),
    };
    if !(18..=4096).contains(&mib) || args.next().is_some() {
        return Err("expected 18..4096 MiB".into());
    }
    let mut uuid = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut uuid)?;
    uuid[6] = uuid[6] & 15 | 64;
    uuid[8] = uuid[8] & 63 | 128;
    let file = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    file.set_len((mib as u64) << 20)?;
    PrivateProfile::fresh_live(Volume(file.try_clone()?), uuid, || 0)?.finish()?;
    file.write_all_at(&kind.marker(uuid, mib * 2048)?, (MARKER * 512) as u64)?;
    file.sync_all()?;
    println!("ext4 UUID {:032x}", u128::from_be_bytes(uuid));
    Ok(())
}
