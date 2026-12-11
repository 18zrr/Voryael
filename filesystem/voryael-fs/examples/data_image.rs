//! Create a NEW disposable disk with the guest's fixed-offset v5 volume.
use std::{
    fs::OpenOptions,
    io::{Seek, SeekFrom, Write},
};
use voryael_fs::{
    disk::{BlockDevice, VoryaelFs},
    FsError, BLOCK_SIZE,
};

struct Volume(Vec<[u8; BLOCK_SIZE]>);
impl BlockDevice for Volume {
    fn block_count(&self) -> usize {
        self.0.len()
    }
    fn read_block(&mut self, n: usize, b: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError> {
        *b = *self.0.get(n).ok_or(FsError::InvalidBlockNumber)?;
        Ok(())
    }
    fn write_block(&mut self, n: usize, b: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
        *self.0.get_mut(n).ok_or(FsError::InvalidBlockNumber)? = *b;
        Ok(())
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or("missing new image path")?;
    let mib = args
        .next()
        .and_then(|s| s.into_string().ok())
        .ok_or("missing size (MiB)")?
        .parse::<u64>()?;
    if !(18..=4096).contains(&mib) || args.next().is_some() {
        return Err("invalid image size or arguments".into());
    }
    let mut volume = Volume(vec![[0; BLOCK_SIZE]; 32768]);
    VoryaelFs::format(&mut volume).map_err(|_| "fixture format failed")?;
    let mut file = OpenOptions::new().create_new(true).write(true).open(path)?;
    file.set_len(mib << 20)?;
    file.seek(SeekFrom::Start(2 << 20))?;
    file.write_all(volume.0.as_flattened())?;
    Ok(())
}
