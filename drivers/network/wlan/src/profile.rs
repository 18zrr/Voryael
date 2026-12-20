//! Voryael credential envelope. The caller derives independent transfer and
//! account keys and supplies a fresh 192-bit random nonce on each write.
use crate::ie::Security;
use alloc::vec::Vec;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};
use zeroize::Zeroizing;

pub const LIMIT: usize = 8;
const RECORD: usize = 98;
pub const ONE: usize = 24 + RECORD + 16;
pub const MAX: usize = 24 + LIMIT * RECORD + 16;
pub const ACCOUNT: &[u8] = b"Voryael/wifi/account/1";
pub const TRANSFER: &[u8] = b"Voryael/wifi/install/1";

#[derive(Clone)]
pub struct Credentials {
    pub ssid: Vec<u8>,
    pub pass: Zeroizing<Vec<u8>>,
    pub security: Security,
}

impl Credentials {
    pub fn new(ssid: &[u8], pass: &[u8], security: Security) -> Option<Self> {
        if !(1..=32).contains(&ssid.len())
            || !matches!(
                (security, pass.len()),
                (Security::Open, 0) | (Security::Wpa2Psk, 8..=63) | (Security::Wpa3Sae, 1..=63)
            )
        {
            return None;
        }
        Some(Self {
            ssid: ssid.to_vec(),
            pass: Zeroizing::new(pass.to_vec()),
            security,
        })
    }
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
    let mut plain = Zeroizing::new(alloc::vec![0;profiles.len()*RECORD]);
    for (p, r) in profiles.iter().zip(plain.chunks_exact_mut(RECORD)) {
        r[0] = match p.security {
            Security::Open => 0,
            Security::Wpa2Psk => 2,
            Security::Wpa3Sae => 3,
            _ => return None,
        };
        if p.ssid.len() > 32 || p.pass.len() > 63 {
            return None;
        }
        r[1] = p.ssid.len() as u8;
        r[2] = p.pass.len() as u8;
        r[3..3 + p.ssid.len()].copy_from_slice(&p.ssid);
        r[35..35 + p.pass.len()].copy_from_slice(&p.pass);
    }
    let mut out = nonce.to_vec();
    out.extend(
        XChaCha20Poly1305::new(key.into())
            .encrypt(
                (&nonce).into(),
                Payload {
                    msg: &plain,
                    aad: domain,
                },
            )
            .ok()?,
    );
    Some(out)
}
pub fn open(data: &[u8], key: &[u8; 32], domain: &[u8]) -> Option<Vec<Credentials>> {
    if !(40..=MAX).contains(&data.len()) || (data.len() - 40) % RECORD != 0 {
        return None;
    }
    let plain = Zeroizing::new(
        XChaCha20Poly1305::new(key.into())
            .decrypt(
                data[..24].into(),
                Payload {
                    msg: &data[24..],
                    aad: domain,
                },
            )
            .ok()?,
    );
    plain
        .chunks_exact(RECORD)
        .map(|r| {
            let mode = match r[0] {
                0 => Security::Open,
                2 => Security::Wpa2Psk,
                3 => Security::Wpa3Sae,
                _ => return None,
            };
            Credentials::new(
                r.get(3..3 + r[1] as usize)?,
                r.get(35..35 + r[2] as usize)?,
                mode,
            )
        })
        .collect()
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
