//! Initial RSN four-way exchange for **only** PSK + CCMP-128, descriptor v2.
//! Inputs are complete EAPOL payloads from the associated AP, not Ethernet frames.
//! The transport owns association, timers, retransmissions and hardware key installation.
use aes_kw::KwAes128;
use alloc::vec::Vec;
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

/// Exact supported RSNE (including IE header); no TKIP, transition AKM, SAE or PMF.
pub const RSNE: &[u8] = &[
    48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 2, 0, 0,
];

/// Refusals do not authorize a controlled port.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Policy,
    Credentials,
    Entropy,
    Frame,
    Peer,
    Replay,
    Mic,
    KeyData,
}

/// A pending exchange belongs to exactly one association. It cannot be cloned.
pub struct Pending {
    ap: [u8; 6],
    nonce: [u8; 32],
    replay: u64,
    version: u8,
    ptk: Zeroizing<[u8; 48]>,
}

/// Verified key material for the transport; no Debug or serialization implementation.
pub struct Keys {
    pub pairwise: Zeroizing<[u8; 16]>,
    pub group: Zeroizing<[u8; 16]>,
    pub group_id: u8,
    pub group_rsc: [u8; 6],
}

fn envelope(p: &[u8], info: u16) -> Result<u64, Error> {
    if !(99..=355).contains(&p.len())
        || !matches!(p[0], 1 | 2)
        || p[1] != 3
        || p[4] != 2
        || p[2..4] != ((p.len() - 4) as u16).to_be_bytes()
        || p[5..7] != info.to_be_bytes()
        || p[7..9] != 16u16.to_be_bytes()
        || p[97..99] != ((p.len() - 99) as u16).to_be_bytes()
        || p[49..65] != [0; 16]
        || p[73..81] != [0; 8]
    {
        return Err(Error::Frame);
    }
    Ok(u64::from_be_bytes(p[9..17].try_into().unwrap()))
}

fn mic(kck: &[u8], p: &[u8]) -> [u8; 16] {
    let mut mac = Hmac::<Sha1>::new_from_slice(kck).unwrap();
    mac.update(&p[..81]);
    mac.update(&[0; 16]);
    mac.update(&p[97..]);
    mac.finalize().into_bytes()[..16].try_into().unwrap()
}

fn response(
    version: u8,
    info: u16,
    replay: u64,
    nonce: &[u8; 32],
    data: &[u8],
    kck: &[u8],
) -> Vec<u8> {
    let mut p = vec![0; 99 + data.len()];
    p[0] = version;
    p[1] = 3;
    p[2..4].copy_from_slice(&((95 + data.len()) as u16).to_be_bytes());
    p[4] = 2;
    p[5..7].copy_from_slice(&info.to_be_bytes());
    p[9..17].copy_from_slice(&replay.to_be_bytes());
    p[17..49].copy_from_slice(nonce);
    p[97..99].copy_from_slice(&(data.len() as u16).to_be_bytes());
    p[99..].copy_from_slice(data);
    let tag = mic(kck, &p);
    p[81..97].copy_from_slice(&tag);
    p
}

impl Pending {
    /// Validate the advertised policy and M1, derive a PTK, then emit M2.
    /// The caller must supply a fresh hardware-backed SNonce on every attempt.
    pub fn begin(
        ap: [u8; 6],
        station: [u8; 6],
        ssid: &[u8],
        pass: &[u8],
        advertised: &[u8],
        m1: &[u8],
        random: impl FnOnce(&mut [u8; 32]) -> Result<(), Error>,
    ) -> Result<(Self, Vec<u8>), Error> {
        if advertised != RSNE {
            return Err(Error::Policy);
        }
        if ap == station || [ap, station].iter().any(|a| a[0] & 1 != 0 || *a == [0; 6]) {
            return Err(Error::Peer);
        }
        if !(8..=63).contains(&pass.len())
            || !pass.iter().all(|c| (32..=126).contains(c))
            || !(1..=32).contains(&ssid.len())
        {
            return Err(Error::Credentials);
        }
        let replay = envelope(m1, 0x008a)?;
        if m1.len() != 99 || m1[65..97] != [0; 32] {
            return Err(Error::Frame);
        }
        let nonce: [u8; 32] = m1[17..49].try_into().unwrap();
        if nonce == [0; 32] {
            return Err(Error::Frame);
        }
        let mut snonce = [0; 32];
        random(&mut snonce)?;
        if snonce == [0; 32] || snonce == nonce {
            return Err(Error::Entropy);
        }
        let mut pmk = Zeroizing::new([0; 32]);
        pbkdf2::pbkdf2_hmac::<Sha1>(pass, ssid, 4096, &mut pmk[..]);
        let mut ptk = Zeroizing::new([0; 48]);
        for (i, chunk) in ptk.chunks_mut(20).enumerate() {
            let mut mac = Hmac::<Sha1>::new_from_slice(&pmk[..]).unwrap();
            mac.update(b"Pairwise key expansion\0");
            mac.update(&ap.min(station));
            mac.update(&ap.max(station));
            mac.update(&nonce.min(snonce));
            mac.update(&nonce.max(snonce));
            mac.update(&[i as u8]);
            chunk.copy_from_slice(&mac.finalize().into_bytes()[..chunk.len()]);
        }
        let m2 = response(m1[0], 0x010a, replay, &snonce, RSNE, &ptk[..16]);
        Ok((
            Self {
                ap,
                nonce,
                replay,
                ptk,
                version: m1[0],
            },
            m2,
        ))
    }

    /// Consume M3 exactly once. Send M4 and authorize traffic only after
    /// both keys and receive counters have been installed successfully.
    pub fn finish(self, source: [u8; 6], p: &[u8]) -> Result<(Keys, Vec<u8>), Error> {
        if source != self.ap {
            return Err(Error::Peer);
        }
        let replay = envelope(p, 0x13ca)?;
        if replay <= self.replay {
            return Err(Error::Replay);
        }
        if p[0] != self.version || p[17..49] != self.nonce || p[71..73] != [0; 2] {
            return Err(Error::Frame);
        }
        if !bool::from(mic(&self.ptk[..16], p).ct_eq(&p[81..97])) {
            return Err(Error::Mic);
        }
        // Only accept the negotiated RSNE followed by a single 16-byte GTK
        // KDE, then standard dd/zero padding to the AES-wrap boundary.
        if p.len() != 99 + 56 {
            return Err(Error::KeyData);
        }
        let mut plain = Zeroizing::new([0; 256]);
        let kek = KwAes128::new_from_slice(&self.ptk[16..32]).unwrap();
        let plain = kek
            .unwrap_key(&p[99..], &mut plain[..])
            .map_err(|_| Error::KeyData)?;
        let kde = plain.strip_prefix(RSNE).ok_or(Error::Policy)?;
        if kde.len() != 26
            || kde[..6] != [221, 22, 0, 15, 172, 1]
            || kde[6] > 3
            || kde[7] != 0
            || kde[24..] != [221, 0]
        {
            return Err(Error::KeyData);
        }
        let keys = Keys {
            pairwise: Zeroizing::new(self.ptk[32..48].try_into().unwrap()),
            group: Zeroizing::new(kde[8..24].try_into().unwrap()),
            group_id: kde[6],
            group_rsc: p[65..71].try_into().unwrap(),
        };
        Ok((
            keys,
            response(self.version, 0x030a, replay, &[0; 32], &[], &self.ptk[..16]),
        ))
    }
}
