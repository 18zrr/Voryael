//! Verification only. Signatures cover fixed binary fields, not re-serialized text.
#![no_std]
extern crate alloc;
use alloc::vec::Vec;
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

pub const SYSTEM: u8 = 1;
pub const PACKAGES: u8 = 2;
pub const MAX_PACK: usize = 480 * 1024;
/// The review medium holds a firmware-inclusive kernel and notices.
/// Reserve its first sector for VUPSYS01.
pub const MAX_SYSTEM: usize = (24 << 20) - 512;
pub type Result<T> = core::result::Result<T, &'static str>;

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or("Truncated bundle")?;
        self.0 = b;
        Ok(a)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn word(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn counter(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn text(&mut self, max: usize) -> Result<&'a str> {
        let n = self.byte()? as usize;
        if n == 0 || n > max {
            return Err("Invalid field length");
        }
        let s = self.take(n)?;
        if !s.iter().all(|c| (32..127).contains(c)) {
            return Err("Invalid text");
        }
        core::str::from_utf8(s).map_err(|_| "Invalid text")
    }
    fn name(&mut self) -> Result<&'a str> {
        let s = self.text(32)?;
        if !s.as_bytes()[0].is_ascii_lowercase()
            || !s.bytes().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_' | b'.')
            })
        {
            return Err("Unsafe name");
        }
        Ok(s)
    }
}

/// SHA-256 digest used for signed targets and readback verification.
pub fn hash(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

fn signature(key: &[u8], message: &[u8], sig: &[u8]) -> Result<()> {
    let key = VerifyingKey::from_bytes(key.try_into().map_err(|_| "Invalid public key")?)
        .map_err(|_| "Invalid public key")?;
    key.verify_strict(
        message,
        &Signature::from_slice(sig).map_err(|_| "Invalid signature")?,
    )
    .map_err(|_| "Signature rejected")
}

/// Verified release metadata and borrowed payload, including package ownership.
pub struct Bundle<'a> {
    pub sequence: u64,
    pub epoch: u64,
    pub expires: u64,
    pub notes: &'a str,
    pub payload: &'a [u8],
    pub packages: Vec<Package<'a>>,
}

/// Verify both roles, then length, digest, ABI and the complete payload.
/// `now=None` is only for re-opening already committed, digest-pinned data.
pub fn verify<'a>(
    data: &'a [u8],
    root: &[u8; 32],
    kind: u8,
    now: Option<u64>,
) -> Result<Bundle<'a>> {
    if data.len()
        > match kind {
            SYSTEM => MAX_SYSTEM,
            PACKAGES => MAX_PACK,
            _ => return Err("Unknown role"),
        }
    {
        return Err("Bundle too large");
    }
    let mut r = Reader(data);
    if r.take(8)? != b"VORYKEY1" || r.byte()? != kind {
        return Err("Wrong signing role");
    }
    let epoch = r.counter()?;
    let expires = r.counter()?;
    let delegate = r.take(32)?;
    let cert_len = data.len() - r.0.len();
    signature(root, &data[..cert_len], r.take(64)?)?;
    if r.take(8)? != b"VORYX641" || r.byte()? != 1 {
        return Err("Incompatible architecture or ABI");
    }
    let sequence = r.counter()?;
    let expires = expires.min(r.counter()?);
    if sequence == 0 || epoch == 0 || expires == 0 || now.is_some_and(|t| t >= expires) {
        return Err("Expired or unversioned metadata");
    }
    let size = r.word()? as usize;
    let digest = r.take(32)?;
    let notes = r.text(96)?;
    let signed = data.len() - r.0.len();
    signature(delegate, &data[..signed], r.take(64)?)?;
    if size != r.0.len() || hash(r.0) != digest {
        return Err("Payload length or hash mismatch");
    }
    let packages = if kind == SYSTEM {
        let mut files = Reader(r.0);
        if files.take(8)? != b"VORYIMG1" {
            return Err("Invalid system image");
        }
        let len = files.word()? as usize;
        let kernel = files.take(len)?;
        // Existing recovery images use ET_EXEC; Limine KASLR uses ET_DYN.
        // The authorized candidate still has to pass the isolated boot trial.
        if !kernel.starts_with(b"\x7fELF\x02\x01\x01")
            || !matches!(kernel.get(16..20), Some([2 | 3, 0, 62, 0]))
        {
            return Err("Expected x86_64 executable");
        }
        if !files.0.starts_with(b"PK\x03\x04") {
            return Err("Missing system notices");
        }
        Vec::new()
    } else {
        manifest(r.0)?
    };
    Ok(Bundle {
        sequence,
        epoch,
        expires,
        notes,
        payload: r.0,
        packages,
    })
}

impl Bundle<'_> {
    /// Require progress in this role's sequence, without reverting its delegation epoch.
    pub fn newer(&self, sequence: u64, epoch: u64) -> Result<()> {
        if self.sequence <= sequence || self.epoch < epoch {
            Err("Stale sequence or signing epoch")
        } else {
            Ok(())
        }
    }

    /// Reject selections that would leave any installed package without a dependency.
    pub fn check_selection(&self, enabled: u32) -> Result<()> {
        for (i, p) in self.packages.iter().enumerate() {
            if enabled & (1 << i) == 0 {
                continue;
            }
            for (name, _) in &p.deps {
                if !self
                    .packages
                    .iter()
                    .enumerate()
                    .any(|(i, q)| q.name == *name && enabled & (1 << i) != 0)
                {
                    return Err("Selection would break a dependency");
                }
            }
        }
        Ok(())
    }
}

/// One versioned owner of regular files within `/packages`.
#[derive(PartialEq, Eq)]
pub struct Package<'a> {
    pub name: &'a str,
    pub version: u32,
    pub files: Vec<(&'a str, &'a [u8])>,
    deps: Vec<(&'a str, u32)>,
    conflicts: Vec<&'a str>,
}

/// A full desired set. No links, scripts, devices, modes or absolute paths
/// are representable. Each regular file belongs to precisely one package.
fn manifest(data: &[u8]) -> Result<Vec<Package<'_>>> {
    let mut r = Reader(data);
    let count = r.byte()?;
    if count > 32 {
        return Err("Too many packages");
    }
    let mut set = Vec::<Package>::new();
    for _ in 0..count {
        let name = r.name()?;
        let version = r.word()?;
        if version == 0 || set.iter().any(|p| p.name == name) {
            return Err("Duplicate or invalid package");
        }
        let mut deps = Vec::new();
        let mut conflicts = Vec::new();
        let mut files = Vec::new();
        for _ in 0..r.byte()? {
            let dep = r.name()?;
            let min = r.word()?;
            if dep == name || min == 0 {
                return Err("Invalid dependency");
            }
            deps.push((dep, min));
        }
        for _ in 0..r.byte()? {
            conflicts.push(r.name()?);
        }
        for _ in 0..r.byte()? {
            let file = r.name()?;
            if files.iter().any(|(n, _)| *n == file) {
                return Err("Duplicate file");
            }
            let len = r.word()? as usize;
            files.push((file, r.take(len)?));
        }
        set.push(Package {
            name,
            version,
            files,
            deps,
            conflicts,
        });
    }
    if !r.0.is_empty() {
        return Err("Trailing manifest data");
    }
    for p in &set {
        if p.deps
            .iter()
            .any(|(n, v)| !set.iter().any(|q| q.name == *n && q.version >= *v))
        {
            return Err("Missing dependency");
        }
        if p.conflicts.iter().any(|n| set.iter().any(|q| q.name == *n)) {
            return Err("Package conflict");
        }
    }
    Ok(set)
}
