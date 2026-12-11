//! Host-side view of the same verifier used by the kernel. Payload output is
//! exclusive-create and happens only after verification and freshness checks.
use std::{
    env, fs,
    io::Write,
    time::{SystemTime, UNIX_EPOCH},
};
use voryael_update::{verify, PACKAGES, SYSTEM};

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args().skip(1).collect();
    if !(5..=6).contains(&a.len()) {
        return Err(
            "usage: vup-verify ROOTHEX system|packages MIN_SEQ MIN_EPOCH BUNDLE [OUTPUT]".into(),
        );
    }
    let key: [u8; 32] = hex_key(&a[0])?;
    let role = match a[1].as_str() {
        "system" => SYSTEM,
        "packages" => PACKAGES,
        _ => return Err("Unknown role".into()),
    };
    use std::io::Read;
    let mut bytes = Vec::new();
    fs::File::open(&a[4])?
        .take((voryael_update::MAX_SYSTEM + 1) as u64)
        .read_to_end(&mut bytes)?;
    let b = verify(
        &bytes,
        &key,
        role,
        Some(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs()),
    )?;
    b.newer(a[2].parse()?, a[3].parse()?)?;
    if let Some(path) = a.get(5) {
        fs::File::create_new(path)?.write_all(b.payload)?;
    }
    println!("{} {} {}\n{}", b.sequence, b.epoch, b.expires, b.notes);
    Ok(())
}
fn hex_key(s: &str) -> Result<[u8; 32], Box<dyn std::error::Error>> {
    if s.len() != 64 || !s.is_ascii() {
        return Err("Invalid root".into());
    }
    let mut out = [0; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)?;
    }
    Ok(out)
}
