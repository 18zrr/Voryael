//! Information elements, including RSN negotiation.

use alloc::vec::Vec;

pub const SSID: u8 = 0;
pub const SUPP_RATES: u8 = 1;
pub const DS_PARAMS: u8 = 3;
pub const TIM: u8 = 5;
pub const COUNTRY: u8 = 7;
pub const HT_CAPS: u8 = 45;
pub const RSN: u8 = 48;
pub const EXT_RATES: u8 = 50;
pub const HT_OP: u8 = 61;
pub const EXT_CAPS: u8 = 127;
pub const VHT_CAPS: u8 = 191;
pub const VENDOR: u8 = 221;
pub const RSNX: u8 = 244;
pub const EXTENSION: u8 = 255;

/// Iterate over (id, body) pairs; stops at the first malformed element.
pub fn iter(mut ies: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    core::iter::from_fn(move || {
        if ies.len() < 2 {
            return None;
        }
        let (id, len) = (ies[0], ies[1] as usize);
        if ies.len() < 2 + len {
            return None;
        }
        let body = &ies[2..2 + len];
        ies = &ies[2 + len..];
        Some((id, body))
    })
}

pub fn find(ies: &[u8], id: u8) -> Option<&[u8]> {
    iter(ies).find(|(i, _)| *i == id).map(|(_, b)| b)
}

pub fn push(out: &mut impl Extend<u8>, id: u8, body: &[u8]) {
    out.extend([id, body.len() as u8]);
    out.extend(body.iter().copied());
}

/// Cipher suites (OUI 00-0F-AC).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cipher {
    Wep40,
    Tkip,
    Ccmp128,
    Wep104,
    BipCmac128,
    Gcmp128,
    Gcmp256,
    Ccmp256,
    BipGmac128,
    BipGmac256,
    BipCmac256,
    Unknown(u32),
}

impl Cipher {
    pub fn from_suite(s: u32) -> Cipher {
        match s {
            0x000FAC01 => Cipher::Wep40,
            0x000FAC02 => Cipher::Tkip,
            0x000FAC04 => Cipher::Ccmp128,
            0x000FAC05 => Cipher::Wep104,
            0x000FAC06 => Cipher::BipCmac128,
            0x000FAC08 => Cipher::Gcmp128,
            0x000FAC09 => Cipher::Gcmp256,
            0x000FAC0A => Cipher::Ccmp256,
            0x000FAC0B => Cipher::BipGmac128,
            0x000FAC0C => Cipher::BipGmac256,
            0x000FAC0D => Cipher::BipCmac256,
            s => Cipher::Unknown(s),
        }
    }
    pub fn suite(self) -> u32 {
        match self {
            Cipher::Wep40 => 0x000FAC01,
            Cipher::Tkip => 0x000FAC02,
            Cipher::Ccmp128 => 0x000FAC04,
            Cipher::Wep104 => 0x000FAC05,
            Cipher::BipCmac128 => 0x000FAC06,
            Cipher::Gcmp128 => 0x000FAC08,
            Cipher::Gcmp256 => 0x000FAC09,
            Cipher::Ccmp256 => 0x000FAC0A,
            Cipher::BipGmac128 => 0x000FAC0B,
            Cipher::BipGmac256 => 0x000FAC0C,
            Cipher::BipCmac256 => 0x000FAC0D,
            Cipher::Unknown(s) => s,
        }
    }
    /// Temporal key length in bytes.
    pub fn key_len(self) -> usize {
        match self {
            Cipher::Gcmp256 | Cipher::Ccmp256 | Cipher::BipGmac256 | Cipher::BipCmac256 => 32,
            Cipher::Tkip => 32,
            Cipher::Wep40 => 5,
            Cipher::Wep104 => 13,
            _ => 16,
        }
    }
}

/// Authentication and key management suites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Akm {
    Ieee8021x,
    Psk,
    FtPsk,
    PskSha256,
    Sae,
    FtSae,
    SaeExt,
    Owe,
    Unknown(u32),
}

impl Akm {
    pub fn from_suite(s: u32) -> Akm {
        match s {
            0x000FAC01 => Akm::Ieee8021x,
            0x000FAC02 => Akm::Psk,
            0x000FAC04 => Akm::FtPsk,
            0x000FAC06 => Akm::PskSha256,
            0x000FAC08 => Akm::Sae,
            0x000FAC09 => Akm::FtSae,
            0x000FAC18 => Akm::SaeExt,
            0x000FAC12 => Akm::Owe,
            s => Akm::Unknown(s),
        }
    }
    pub fn suite(self) -> u32 {
        match self {
            Akm::Ieee8021x => 0x000FAC01,
            Akm::Psk => 0x000FAC02,
            Akm::FtPsk => 0x000FAC04,
            Akm::PskSha256 => 0x000FAC06,
            Akm::Sae => 0x000FAC08,
            Akm::FtSae => 0x000FAC09,
            Akm::SaeExt => 0x000FAC18,
            Akm::Owe => 0x000FAC12,
            Akm::Unknown(s) => s,
        }
    }
    /// Uses the SHA-256 KDF and AES-CMAC MIC (key descriptor version 3 or
    /// AKM-defined) instead of PRF-SHA1 / HMAC-SHA1.
    pub fn sha256(self) -> bool {
        matches!(self, Akm::PskSha256 | Akm::Sae | Akm::FtSae | Akm::FtPsk)
    }
}

pub const RSN_CAP_MFPR: u16 = 1 << 6;
pub const RSN_CAP_MFPC: u16 = 1 << 7;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rsn {
    pub group: Cipher,
    pub pairwise: Vec<Cipher>,
    pub akms: Vec<Akm>,
    pub caps: u16,
    pub pmkids: Vec<[u8; 16]>,
    pub group_mgmt: Option<Cipher>,
}

fn suite_at(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

impl Rsn {
    /// Parse an RSN element body.
    pub fn parse(b: &[u8]) -> Option<Rsn> {
        fn default_list<T>(item: T) -> Option<Vec<T>> {
            let mut list = Vec::new();
            list.try_reserve_exact(1).ok()?;
            list.push(item);
            Some(list)
        }
        fn list<T>(b: &[u8], o: &mut usize, decode: fn(u32) -> T) -> Option<Vec<T>> {
            let n = u16::from_le_bytes([*b.get(*o)?, *b.get(*o + 1)?]) as usize;
            *o += 2;
            // Validate the entire count against the element before any
            // reservation. An allocation failure rejects the element.
            if n == 0 || n > (b.len() - *o) / 4 {
                return None;
            }
            let mut v = Vec::new();
            v.try_reserve_exact(n).ok()?;
            for _ in 0..n {
                v.push(decode(suite_at(b, *o)?));
                *o += 4;
            }
            Some(v)
        }
        if !(2..=255).contains(&b.len()) || u16::from_le_bytes([b[0], b[1]]) != 1 {
            return None;
        }
        let mut o = 2;
        let group = if b.len() == o {
            Cipher::Ccmp128
        } else {
            let suite = suite_at(b, o)?;
            o += 4;
            Cipher::from_suite(suite)
        };
        let mut rsn = Rsn {
            group,
            pairwise: if o == b.len() {
                default_list(Cipher::Ccmp128)?
            } else {
                list(b, &mut o, Cipher::from_suite)?
            },
            akms: if o == b.len() {
                default_list(Akm::Ieee8021x)?
            } else {
                list(b, &mut o, Akm::from_suite)?
            },
            caps: 0,
            pmkids: Vec::new(),
            group_mgmt: None,
        };
        if o + 2 <= b.len() {
            rsn.caps = u16::from_le_bytes([b[o], b[o + 1]]);
            o += 2;
        }
        if o + 2 <= b.len() {
            let n = u16::from_le_bytes([b[o], b[o + 1]]) as usize;
            o += 2;
            if n > (b.len() - o) / 16 {
                return None;
            }
            rsn.pmkids.try_reserve_exact(n).ok()?;
            for _ in 0..n {
                let id: [u8; 16] = b.get(o..o + 16)?.try_into().ok()?;
                rsn.pmkids.push(id);
                o += 16;
            }
        }
        if o != b.len() {
            if b.len() - o != 4 {
                return None;
            }
            rsn.group_mgmt = Some(Cipher::from_suite(suite_at(b, o)?));
        }
        Some(rsn)
    }

    /// Encode as an RSN element body (for the association request).
    fn encoded(&self, header: bool) -> Option<Vec<u8>> {
        if self.pairwise.is_empty() || self.akms.is_empty() {
            return None;
        }
        let suites = self.pairwise.len().checked_add(self.akms.len())?;
        let pmkids = !self.pmkids.is_empty() || self.group_mgmt.is_some();
        let size = 12usize
            .checked_add(suites.checked_mul(4)?)?
            .checked_add(self.pmkids.len().checked_mul(16)?)?
            .checked_add(2 * usize::from(pmkids) + 4 * usize::from(self.group_mgmt.is_some()))?;
        let length = u8::try_from(size).ok()?;
        let mut b = Vec::new();
        b.try_reserve_exact(size + 2 * usize::from(header)).ok()?;
        if header {
            b.extend_from_slice(&[RSN, length]);
        }
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&self.group.suite().to_be_bytes());
        b.extend_from_slice(&(self.pairwise.len() as u16).to_le_bytes());
        for p in &self.pairwise {
            b.extend_from_slice(&p.suite().to_be_bytes());
        }
        b.extend_from_slice(&(self.akms.len() as u16).to_le_bytes());
        for a in &self.akms {
            b.extend_from_slice(&a.suite().to_be_bytes());
        }
        b.extend_from_slice(&self.caps.to_le_bytes());
        if !self.pmkids.is_empty() || self.group_mgmt.is_some() {
            b.extend_from_slice(&(self.pmkids.len() as u16).to_le_bytes());
            for p in &self.pmkids {
                b.extend_from_slice(p);
            }
        }
        if let Some(g) = self.group_mgmt {
            b.extend_from_slice(&g.suite().to_be_bytes());
        }
        Some(b)
    }

    pub fn encode(&self) -> Option<Vec<u8>> {
        self.encoded(false)
    }

    /// Full element (id + length + body).
    pub fn element(&self) -> Option<Vec<u8>> {
        self.encoded(true)
    }
}

/// Security offered by a BSS, in order of our preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Security {
    Invalid,
    Open,
    Wep,
    Wpa1,
    Wpa2Psk,
    Wpa3Sae,
    Enterprise,
}

impl Security {
    pub fn name(self) -> &'static str {
        match self {
            Security::Invalid => "invalid security",
            Security::Open => "open",
            Security::Wep => "WEP",
            Security::Wpa1 => "WPA1",
            Security::Wpa2Psk => "WPA2-PSK",
            Security::Wpa3Sae => "WPA3-SAE",
            Security::Enterprise => "WPA-Enterprise",
        }
    }
}

/// Classify a BSS from its capability field privacy bit and elements.
/// Transition-mode networks (PSK + SAE) report WPA3.
pub fn security(capability: u16, ies: &[u8]) -> Security {
    security_info(capability, ies).0
}

/// Reuse the validated suites for negotiation. A missing allocation must
/// reject the BSS, even if its beacon has the Privacy bit cleared.
pub(crate) fn security_info(capability: u16, ies: &[u8]) -> (Security, Option<Rsn>) {
    // Never classify malformed or conflicting security elements as open.
    let mut rsn = None;
    let mut rsnxe = false;
    let mut used = 0;
    for (id, body) in iter(ies) {
        used += 2 + body.len();
        if id == RSN {
            if rsn.is_some() {
                return (Security::Invalid, None);
            }
            let Some(r) = Rsn::parse(body) else {
                return (Security::Invalid, None);
            };
            rsn = Some(r);
        } else if id == RSNX {
            if rsnxe || body.is_empty() || usize::from(body[0] & 15) + 1 != body.len() {
                return (Security::Invalid, None);
            }
            rsnxe = true;
        }
    }
    if used != ies.len() || (rsnxe && rsn.is_none()) {
        return (Security::Invalid, None);
    }
    if let Some(rsn) = rsn {
        if rsn
            .akms
            .iter()
            .any(|a| matches!(a, Akm::Sae | Akm::FtSae | Akm::SaeExt))
        {
            return (Security::Wpa3Sae, Some(rsn));
        }
        if rsn
            .akms
            .iter()
            .any(|a| matches!(a, Akm::Psk | Akm::PskSha256 | Akm::FtPsk))
        {
            return (Security::Wpa2Psk, Some(rsn));
        }
        return (Security::Enterprise, Some(rsn));
    }
    let wpa1 = iter(ies).any(|(id, b)| id == VENDOR && b.starts_with(&[0x00, 0x50, 0xF2, 0x01]));
    if wpa1 {
        (Security::Wpa1, None)
    } else if capability & 0x10 != 0 {
        (Security::Wep, None)
    } else {
        (Security::Open, None)
    }
}
#[test]
fn malformed_security_is_never_open() {
    for body in [
        &[RSN, 9, 1][..],
        &[RSN, 0],
        &[SSID, 0, RSN],
        &[RSN, 3, 1, 0, 0],
        &[RSN, 8, 1, 0, 0, 15, 172, 4, 255, 255],
        &[RSN, 14, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 255, 255],
        &[RSNX, 1, 0x20],
    ] {
        assert_eq!(security(0, body), Security::Invalid);
    }
}

/// Supported rates element bodies for 2.4 GHz (11b + 11g) or 5/6 GHz.
pub fn rates(band_2g: bool) -> (&'static [u8], &'static [u8]) {
    if band_2g {
        (
            &[0x82, 0x84, 0x8b, 0x96, 0x0c, 0x12, 0x18, 0x24],
            &[0x30, 0x48, 0x60, 0x6c],
        )
    } else {
        (&[0x8c, 0x12, 0x98, 0x24, 0xb0, 0x48, 0x60, 0x6c], &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rsn_round_trip() {
        // WPA2/WPA3 transition mode AP, PMF capable.
        let r = Rsn {
            group: Cipher::Ccmp128,
            pairwise: alloc::vec![Cipher::Ccmp128],
            akms: alloc::vec![Akm::Psk, Akm::Sae],
            caps: RSN_CAP_MFPC,
            pmkids: Vec::new(),
            group_mgmt: Some(Cipher::BipCmac128),
        };
        let e = r.element().unwrap();
        assert_eq!(e[0], RSN);
        assert_eq!(e[1] as usize, e.len() - 2);
        assert_eq!(r.encode().unwrap(), &e[2..]);
        let mut long = r.clone();
        long.pmkids.resize(16, [0; 16]);
        assert!(long.element().is_none());
        let p = Rsn::parse(&e[2..]).unwrap();
        assert_eq!(p, r);
        assert_eq!(security(0x11, &e), Security::Wpa3Sae);
        assert!(Rsn::parse(&e[2..e.len() - 1]).is_none());
        let mut extended = e;
        push(&mut extended, RSNX, &[0x21]);
        assert_eq!(security(0x11, &extended), Security::Invalid);
        *extended.last_mut().unwrap() = 0x20;
        assert_eq!(security(0x11, &extended), Security::Wpa3Sae);
        push(&mut extended, RSNX, &[0x20]);
        assert_eq!(security(0x11, &extended), Security::Invalid);
    }

    #[test]
    fn classic_wpa2_ie() {
        // Common WPA2-PSK CCMP element as broadcast by most APs.
        let body = [
            1, 0, 0x00, 0x0f, 0xac, 4, 1, 0, 0x00, 0x0f, 0xac, 4, 1, 0, 0x00, 0x0f, 0xac, 2, 0x0c,
            0,
        ];
        let r = Rsn::parse(&body).unwrap();
        assert_eq!(r.akms, alloc::vec![Akm::Psk]);
        assert_eq!(r.caps, 0x000c);
        assert_eq!(r.group_mgmt, None);
        let mut ies = Vec::new();
        push(&mut ies, SSID, b"home");
        push(&mut ies, RSN, &body);
        assert_eq!(security(0x411, &ies), Security::Wpa2Psk);
        assert_eq!(find(&ies, SSID), Some(&b"home"[..]));
    }

    #[test]
    fn open_and_wep() {
        assert_eq!(security(0x01, &[]), Security::Open);
        assert_eq!(security(0x11, &[]), Security::Wep);
    }
}
