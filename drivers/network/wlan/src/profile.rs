//! Voryael credential envelope. The caller derives independent transfer and
//! account keys and supplies a fresh 192-bit random nonce on each write.
use crate::ie::Security;
use alloc::vec::Vec;
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, aead::AeadInPlace};
use zeroize::Zeroizing;

pub const LIMIT: usize = 8;
const RECORD: usize = 98;
pub const ONE: usize = 24 + RECORD + 16;
pub const MAX: usize = 24 + LIMIT * RECORD + 16;
pub const ACCOUNT: &[u8] = b"Voryael/wifi/account/1";
pub const TRANSFER: &[u8] = b"Voryael/wifi/install/1";

pub struct Credentials {
    pub ssid: Vec<u8>,
    pub pass: Zeroizing<Vec<u8>>,
    pub security: Security,
}

impl Credentials {
    pub fn new(ssid: &[u8], pass: &[u8], security: Security) -> Option<Self> {
        if !valid_lengths(ssid.len(), pass.len(), security) {
            return None;
        }
        let mut name = Vec::new();
        let mut secret = Zeroizing::new(Vec::new());
        name.try_reserve_exact(ssid.len()).ok()?;
        secret.try_reserve_exact(pass.len()).ok()?;
        name.extend_from_slice(ssid);
        secret.extend_from_slice(pass);
        Some(Self {
            ssid: name,
            pass: secret,
            security,
        })
    }

    pub fn try_copy(&self) -> Option<Self> {
        Self::new(&self.ssid, &self.pass, self.security)
    }
}

fn valid_lengths(ssid: usize, pass: usize, security: Security) -> bool {
    (1..=32).contains(&ssid)
        && matches!(
            (security, pass),
            (Security::Open, 0) | (Security::Wpa2Psk, 8..=63) | (Security::Wpa3Sae, 1..=63)
        )
}

pub fn seal(
    profiles: &[Credentials],
    key: &[u8; 32],
    nonce: [u8; 24],
    domain: &[u8],
) -> Option<Vec<u8>> {
    if profiles.len() > LIMIT {
        return None;
    }
    // Reserve all three fields before copying a password. Keep the whole
    // allocation under the zeroizing guard until only ciphertext remains.
    let mut out = Zeroizing::new(Vec::new());
    out.try_reserve_exact(40 + profiles.len() * RECORD).ok()?;
    out.extend_from_slice(&nonce);
    out.resize(24 + profiles.len() * RECORD, 0);
    for (p, r) in profiles.iter().zip(out[24..].chunks_exact_mut(RECORD)) {
        r[0] = match p.security {
            Security::Open => 0,
            Security::Wpa2Psk => 2,
            Security::Wpa3Sae => 3,
            _ => return None,
        };
        if !valid_lengths(p.ssid.len(), p.pass.len(), p.security) {
            return None;
        }
        r[1] = p.ssid.len() as u8;
        r[2] = p.pass.len() as u8;
        r[3..3 + p.ssid.len()].copy_from_slice(&p.ssid);
        r[35..35 + p.pass.len()].copy_from_slice(&p.pass);
    }
    let tag = XChaCha20Poly1305::new(key.into())
        .encrypt_in_place_detached((&nonce).into(), domain, &mut out[24..])
        .ok()?;
    out.extend_from_slice(&tag);
    Some(core::mem::take(&mut *out))
}
pub fn open(data: &[u8], key: &[u8; 32], domain: &[u8]) -> Option<Vec<Credentials>> {
    if !(40..=MAX).contains(&data.len()) || (data.len() - 40) % RECORD != 0 {
        return None;
    }
    let end = data.len() - 16;
    let mut plain = Zeroizing::new(Vec::new());
    plain.try_reserve_exact(data.len() - 40).ok()?;
    plain.extend_from_slice(&data[24..end]);
    XChaCha20Poly1305::new(key.into())
        .decrypt_in_place_detached(data[..24].into(), domain, &mut plain, data[end..].into())
        .ok()?;
    let mut rows = Vec::new();
    rows.try_reserve_exact(plain.len() / RECORD).ok()?;
    for r in plain.chunks_exact(RECORD) {
        let mode = match r[0] {
            0 => Security::Open,
            2 => Security::Wpa2Psk,
            3 => Security::Wpa3Sae,
            _ => return None,
        };
        rows.push(Credentials::new(
            r[3..35].get(..r[1] as usize)?,
            r[35..].get(..r[2] as usize)?,
            mode,
        )?);
    }
    Some(rows)
}

#[test]
fn in_place_envelopes_remain_compatible_at_all_record_counts() {
    use chacha20poly1305::aead::{Aead, Payload};
    let key = [7; 32];
    let mut rows = Vec::new();
    let mut plain = Vec::new();
    for count in 0..=LIMIT {
        let nonce = [count as u8; 24];
        let file = seal(&rows, &key, nonce, ACCOUNT).unwrap();
        let old_format = XChaCha20Poly1305::new((&key).into())
            .encrypt(
                (&nonce).into(),
                Payload {
                    msg: &plain,
                    aad: ACCOUNT,
                },
            )
            .unwrap();
        assert_eq!(&file[..24], &nonce);
        assert_eq!(&file[24..], old_format);
        let restored = open(&file, &key, ACCOUNT).unwrap();
        assert_eq!(restored.len(), count);
        for (old, new) in rows.iter().zip(restored) {
            assert_eq!(old.ssid, new.ssid);
            assert_eq!(old.pass.as_slice(), new.pass.as_slice());
            assert_eq!(old.security, new.security);
        }
        let row = Credentials::new(&[count as u8; 32], &[1; 63], Security::Wpa2Psk).unwrap();
        plain.extend_from_slice(&[2, 32, 63]);
        plain.extend_from_slice(&row.ssid);
        plain.extend_from_slice(&row.pass);
        rows.push(row);
    }
    assert!(seal(&rows, &key, [0; 24], ACCOUNT).is_none());
}

#[test]
fn private_profiles_are_authenticated_and_domain_bound() {
    let p = Credentials::new(b"private", b"fixture password", Security::Wpa3Sae).unwrap();
    let mut file = seal(&[p], &[7; 32], [9; 24], TRANSFER).unwrap();
    assert_eq!(file.len(), ONE);
    assert!(!file.windows(16).any(|s| s == b"fixture password"));
    assert!(open(&file, &[7; 32], ACCOUNT).is_none());
    assert!(open(&file, &[8; 32], TRANSFER).is_none());
    assert_eq!(
        open(&file, &[7; 32], TRANSFER).unwrap()[0].security,
        Security::Wpa3Sae
    );
    file[48] ^= 1;
    assert!(open(&file, &[7; 32], TRANSFER).is_none());
    assert!(open(&file[1..], &[7; 32], TRANSFER).is_none());
    assert!(Credentials::new(b"private", b"", Security::Wpa2Psk).is_none());
    assert!(Credentials::new(b"private", b"12345678", Security::Open).is_none());
}
