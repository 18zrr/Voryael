//! Station (client) connection state machine.
//!
//! Drivers feed received management and EAPOL frames plus a periodic tick;
//! the station answers with frames to transmit and keys to install. It
//! handles open, WPA2-PSK (incl. PSK-SHA256) and WPA3-SAE (H2E or
//! hunting-and-pecking) networks, PMF negotiation, retries and timeouts.

use crate::eapol::{self, Supplicant};
use crate::frame::{self, BssInfo};
use crate::ie::{self, Akm, Cipher, Rsn, Security};
use crate::sae::{self, Sae};
use crate::{Mac, caps, crypto};
use alloc::vec::Vec;
use arrayvec::ArrayVec;
use zeroize::{Zeroize, Zeroizing};

const RETRY_MS: u64 = 1000;
const MAX_RETRIES: u32 = 3;
const HANDSHAKE_MS: u64 = 8000;
const NO_MEMORY: &str = "insufficient memory for station";

/// RSNXE capability bit: SAE hash-to-element.
const RSNX_SAE_H2E: u8 = 1 << 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    /// Transmit an 802.11 management frame.
    TxMgmt(Vec<u8>),
    /// Transmit an EAPOL frame (ethertype 0x888E) to the AP, unencrypted
    /// until the pairwise key is installed.
    TxEapol(Vec<u8>),
    InstallPairwise {
        cipher: Cipher,
        key: eapol::Key,
    },
    InstallGroup {
        idx: u8,
        cipher: Cipher,
        key: eapol::Key,
        rsc: [u8; 8],
    },
    InstallIgtk {
        idx: u16,
        key: eapol::Key,
        ipn: [u8; 6],
    },
    /// Association succeeded (the driver adds the station to firmware).
    /// `ies` are the AP's elements from the association response.
    Associated {
        aid: u16,
        qos: bool,
        ies: Vec<u8>,
    },
    /// Data traffic may flow.
    Connected,
    /// Lost or failed; `reason` is for the log.
    Disconnected(&'static str),
}

/// The largest transition forwards all five EAPOL actions once.
pub type Outputs = ArrayVec<Output, 5>;

fn single(item: Output) -> Outputs {
    Outputs::from_iter([item])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Authenticating,
    SaeConfirming,
    Associating,
    Handshake,
    Connected,
    Failed,
}

pub struct Station {
    pub own: Mac,
    pub bss: BssInfo,
    pub security: Security,
    pub state: State,
    akm: Akm,
    pairwise: Cipher,
    group: Cipher,
    pmf: bool,
    pmf_required: bool,
    h2e: bool,
    pmk: Zeroizing<[u8; 32]>,
    sae: Option<Sae>,
    supplicant: Option<Supplicant>,
    own_rsne: Vec<u8>,
    ap_rsne: Vec<u8>,
    last_tx: Option<Vec<u8>>,
    deadline: u64,
    retries: u32,
    pub aid: u16,
    /// Capabilities advertised in the association request.
    pub profile: caps::Profile,
}

fn band_2g(bss: &BssInfo) -> bool {
    bss.band == crate::chan::Band::B2G
}

impl Station {
    /// Start connecting to `bss`. `passphrase` is ignored for open networks.
    pub fn connect(
        own: Mac,
        bss: BssInfo,
        passphrase: &[u8],
        now: u64,
        rng: &mut dyn FnMut(&mut [u8]),
    ) -> Result<(Station, Outputs), &'static str> {
        fn one<T>(value: T) -> Result<Vec<T>, &'static str> {
            let mut list = Vec::new();
            list.try_reserve_exact(1).map_err(|_| NO_MEMORY)?;
            list.push(value);
            Ok(list)
        }
        if !(1..=32).contains(&bss.ssid.len()) {
            return Err("invalid SSID length");
        }
        let (security, rsn) = ie::security_info(bss.capability, &bss.ies);
        let mut ap_rsne = Vec::new();
        if let Some(b) = ie::find(&bss.ies, ie::RSN) {
            ap_rsne
                .try_reserve_exact(2 + b.len())
                .map_err(|_| NO_MEMORY)?;
            ie::push(&mut ap_rsne, ie::RSN, b);
        }
        // A 6 GHz Personal AP must advertise SAE H2E and require PMF.
        // Do not infer either from the frequency, or accept PSK transition mode.
        let h2e = ie::find(&bss.ies, ie::RSNX)
            .is_some_and(|x| x.first().is_some_and(|b| b & RSNX_SAE_H2E != 0));
        if bss.band == crate::chan::Band::B6G
            && (security != Security::Wpa3Sae
                || !h2e
                || rsn.as_ref().is_none_or(|r| {
                    r.caps & ie::RSN_CAP_MFPR == 0
                        || r.akms
                            .iter()
                            .any(|a| matches!(a, Akm::Psk | Akm::PskSha256 | Akm::FtPsk))
                }))
        {
            return Err("6 GHz requires WPA3-SAE H2E and mandatory PMF");
        }
        let (akm, pairwise, group, pmf, pmf_required) = match (security, &rsn) {
            (Security::Open, _) => (
                Akm::Unknown(0),
                Cipher::Ccmp128,
                Cipher::Ccmp128,
                false,
                false,
            ),
            (Security::Wpa2Psk | Security::Wpa3Sae, Some(r)) => {
                if passphrase.is_empty() {
                    return Err("this network needs a passphrase");
                }
                if security == Security::Wpa3Sae && passphrase.len() > 63 {
                    return Err("SAE passphrase exceeds 63 bytes");
                }
                if !r.pairwise.contains(&Cipher::Ccmp128) {
                    return Err("AP does not offer CCMP");
                }
                let akm = if security == Security::Wpa3Sae {
                    Akm::Sae
                } else if r.akms.contains(&Akm::PskSha256) {
                    Akm::PskSha256
                } else {
                    Akm::Psk
                };
                let pmf_capable = r.caps & ie::RSN_CAP_MFPC != 0;
                let pmf_required = r.caps & ie::RSN_CAP_MFPR != 0 || akm == Akm::Sae;
                if !r.akms.contains(&akm)
                    || !matches!(r.group, Cipher::Ccmp128 | Cipher::Gcmp128 | Cipher::Gcmp256)
                    || (pmf_capable && !matches!(r.group_mgmt, None | Some(Cipher::BipCmac128)))
                {
                    return Err("unsupported AKM or group cipher");
                }
                if pmf_required && !pmf_capable {
                    return Err("missing required PMF support");
                }
                (akm, Cipher::Ccmp128, r.group, pmf_capable, pmf_required)
            }
            (Security::Wpa2Psk | Security::Wpa3Sae, None) => return Err("missing RSN element"),
            (s, _) => {
                let _ = s;
                return Err("unsupported security (WEP/WPA1/Enterprise)");
            }
        };
        let mut own_rsne = if security == Security::Open {
            Vec::new()
        } else {
            let mut caps = 0;
            if pmf {
                caps |= ie::RSN_CAP_MFPC;
            }
            if pmf_required {
                caps |= ie::RSN_CAP_MFPR;
            }
            Rsn {
                group,
                pairwise: one(pairwise)?,
                akms: one(akm)?,
                caps,
                pmkids: Vec::new(),
                group_mgmt: if pmf {
                    rsn.as_ref()
                        .and_then(|r| r.group_mgmt)
                        .or(Some(Cipher::BipCmac128))
                } else {
                    None
                },
            }
            .element()
            .ok_or(NO_MEMORY)?
        };
        // Use the same security elements in the association and EAPOL M2.
        // The low RSNXE nibble is the field length *minus one*.
        if h2e && akm == Akm::Sae {
            own_rsne.try_reserve_exact(3).map_err(|_| NO_MEMORY)?;
            ie::push(&mut own_rsne, ie::RSNX, &[RSNX_SAE_H2E]);
        }
        let mut pmk = Zeroizing::new([0; 32]);
        if matches!(akm, Akm::Psk | Akm::PskSha256) {
            if passphrase.len() == 64 && passphrase.iter().all(|c| c.is_ascii_hexdigit()) {
                for (byte, pair) in pmk.iter_mut().zip(passphrase.chunks_exact(2)) {
                    *byte = u8::from_str_radix(core::str::from_utf8(pair).unwrap(), 16).unwrap();
                }
            } else if (8..=63).contains(&passphrase.len()) {
                *pmk = crypto::wpa_psk(passphrase, &bss.ssid);
            } else {
                return Err("WPA2 passphrase must be 8-63 characters");
            }
        }
        let mut sta = Station {
            own,
            security,
            state: State::Authenticating,
            akm,
            pairwise,
            group,
            pmf,
            pmf_required,
            h2e: h2e && akm == Akm::Sae,
            pmk,
            sae: None,
            supplicant: None,
            own_rsne,
            ap_rsne,
            last_tx: None,
            deadline: now.saturating_add(RETRY_MS),
            retries: 0,
            aid: 0,
            profile: caps::Profile::LEGACY,
            bss,
        };
        let out = sta.start_auth(passphrase, now, rng)?;
        Ok((sta, out))
    }

    fn prepare_tx(&mut self, frame: Option<Vec<u8>>, now: u64) -> Result<Outputs, &'static str> {
        let f = frame.ok_or(NO_MEMORY)?;
        self.last_tx = Some(frame::copy_bytes(&f).ok_or(NO_MEMORY)?);
        self.deadline = now.saturating_add(RETRY_MS);
        Ok(single(Output::TxMgmt(f)))
    }

    fn send(&mut self, frame: Option<Vec<u8>>, now: u64) -> Outputs {
        self.prepare_tx(frame, now)
            .unwrap_or_else(|why| self.fail(why))
    }

    fn start_auth(
        &mut self,
        passphrase: &[u8],
        now: u64,
        rng: &mut dyn FnMut(&mut [u8]),
    ) -> Result<Outputs, &'static str> {
        let bssid = self.bss.bssid;
        if self.akm == Akm::Sae {
            let s = if self.h2e {
                let pt = sae::h2e_pt(&self.bss.ssid, passphrase, None);
                Sae::new_h2e(&pt, self.own, bssid, rng)
            } else {
                Sae::new(passphrase, self.own, bssid, rng)
                    .map_err(|_| "SAE: no password element")?
            };
            let f = frame::auth(
                self.own,
                bssid,
                frame::AUTH_SAE,
                1,
                s.commit_status(),
                &s.commit(),
            );
            self.sae = Some(s);
            self.prepare_tx(f, now)
        } else {
            let f = frame::auth(self.own, bssid, frame::AUTH_OPEN, 1, 0, &[]);
            self.prepare_tx(f, now)
        }
    }

    fn assoc(&mut self, now: u64) -> Outputs {
        let mut extra = ArrayVec::<u8, 79>::new(); // WMM plus the HT/VHT/HE elements
        // Advertise WMM so QoS data is used (required for 802.11n+ rates).
        let wmm_ap = ie::iter(&self.bss.ies)
            .any(|(id, b)| id == ie::VENDOR && b.starts_with(&[0x00, 0x50, 0xF2, 0x02]));
        if wmm_ap {
            ie::push(
                &mut extra,
                ie::VENDOR,
                &[0x00, 0x50, 0xF2, 0x02, 0x00, 0x01, 0x00],
            );
        }
        extra.extend(caps::assoc_elements_band(
            &self.profile,
            &self.bss.ies,
            self.bss.band,
        ));
        let f = frame::assoc_request(
            self.own,
            self.bss.bssid,
            self.bss.capability & 0x0431,
            &self.bss.ssid,
            band_2g(&self.bss),
            &self.own_rsne,
            &extra,
        );
        self.state = State::Associating;
        self.retries = 0;
        self.send(f, now)
    }

    fn fail(&mut self, why: &'static str) -> Outputs {
        self.state = State::Failed;
        self.aid = 0;
        self.last_tx = None;
        self.sae = None;
        self.supplicant = None;
        self.pmk.zeroize();
        single(Output::Disconnected(why))
    }

    /// Process a received management frame addressed to us.
    pub fn rx_mgmt(&mut self, f: &[u8], now: u64, rng: &mut dyn FnMut(&mut [u8])) -> Outputs {
        let Some(h) = frame::Header::parse(f) else {
            return Outputs::new();
        };
        if h.addr2 != self.bss.bssid || h.addr3 != self.bss.bssid || h.addr1 != self.own {
            return Outputs::new();
        }
        if let Some(reason) = frame::parse_deauth(f) {
            let _ = reason;
            return self.fail("deauthenticated or disassociated by the AP");
        }
        match self.state {
            State::Authenticating | State::SaeConfirming => {
                let Some((algo, seq, status, body)) = frame::parse_auth(f) else {
                    return Outputs::new();
                };
                if algo == frame::AUTH_OPEN && self.akm != Akm::Sae {
                    if seq != 2 {
                        return Outputs::new();
                    }
                    if status != 0 {
                        return self.fail("open authentication rejected");
                    }
                    return self.assoc(now);
                }
                if algo != frame::AUTH_SAE {
                    return Outputs::new();
                }
                let Some(sae) = self.sae.as_mut() else {
                    return Outputs::new();
                };
                match (seq, status) {
                    (1, frame::STATUS_ANTI_CLOGGING) => {
                        if self.state != State::Authenticating || self.retries >= MAX_RETRIES {
                            return self.fail("SAE: unexpected anti-clogging request");
                        }
                        self.retries += 1;
                        if sae.set_token_from(body).is_err() {
                            return self.fail("SAE: bad anti-clogging request");
                        }
                        let c = frame::auth(
                            self.own,
                            self.bss.bssid,
                            frame::AUTH_SAE,
                            1,
                            sae.commit_status(),
                            &sae.commit(),
                        );
                        self.send(c, now)
                    }
                    (1, 0) | (1, frame::STATUS_SAE_HASH_TO_ELEMENT) => {
                        if self.state != State::Authenticating {
                            return Outputs::new();
                        }
                        if status != sae.commit_status() {
                            return self.fail("SAE method mismatch");
                        }
                        if sae.process_commit(body).is_err() {
                            return self.fail("SAE: invalid commit from AP");
                        }
                        let conf = sae.confirm();
                        let c = frame::auth(self.own, self.bss.bssid, frame::AUTH_SAE, 2, 0, &conf);
                        self.state = State::SaeConfirming;
                        self.retries = 0;
                        self.send(c, now)
                    }
                    (2, 0) => {
                        if self.state != State::SaeConfirming {
                            return Outputs::new();
                        }
                        if sae.process_confirm(body).is_err() {
                            return self.fail("SAE: confirm mismatch (wrong password?)");
                        }
                        *self.pmk = sae.pmk();
                        self.sae = None;
                        self.assoc(now)
                    }
                    (_, frame::STATUS_UNSUPPORTED_GROUP) => {
                        self.fail("SAE: AP does not support group 19")
                    }
                    _ => self.fail("SAE authentication rejected"),
                }
            }
            State::Associating => {
                let Some((status, aid, ies)) = frame::parse_assoc_response(f) else {
                    return Outputs::new();
                };
                if status != 0 || !(1..=2007).contains(&aid) {
                    return self.fail("association rejected");
                }
                let qos = ie::iter(ies)
                    .any(|(id, b)| id == ie::VENDOR && b.starts_with(&[0x00, 0x50, 0xF2, 0x02]))
                    || ie::find(ies, ie::HT_CAPS).is_some();
                let Some(ies) = frame::copy_bytes(ies) else {
                    return self.fail(NO_MEMORY);
                };
                self.aid = aid;
                let mut out = single(Output::Associated { aid, qos, ies });
                self.last_tx = None;
                if self.security == Security::Open {
                    self.state = State::Connected;
                    out.push(Output::Connected);
                } else {
                    self.state = State::Handshake;
                    self.deadline = now.saturating_add(HANDSHAKE_MS);
                    self.supplicant = Some(Supplicant::new(
                        self.akm,
                        self.pairwise,
                        self.group,
                        &self.pmk,
                        self.bss.bssid,
                        self.own,
                        core::mem::take(&mut self.own_rsne),
                        core::mem::take(&mut self.ap_rsne),
                        rng,
                    ));
                    self.pmk.zeroize();
                }
                out
            }
            _ => Outputs::new(),
        }
    }

    /// Process an EAPOL frame from the AP.
    pub fn rx_eapol(&mut self, body: &[u8], _now: u64) -> Outputs {
        let Some(s) = self.supplicant.as_mut() else {
            return Outputs::new();
        };
        let mut out = Outputs::new();
        for a in s.rx(body) {
            match a {
                eapol::Action::Send(f) => out.push(Output::TxEapol(f)),
                eapol::Action::InstallPairwise { cipher, key } => {
                    out.push(Output::InstallPairwise { cipher, key })
                }
                eapol::Action::InstallGroup {
                    idx,
                    cipher,
                    key,
                    rsc,
                } => out.push(Output::InstallGroup {
                    idx,
                    cipher,
                    key,
                    rsc,
                }),
                eapol::Action::InstallIgtk { idx, key, ipn } => {
                    if self.pmf {
                        out.push(Output::InstallIgtk { idx, key, ipn })
                    }
                }
                eapol::Action::Connected => {
                    self.state = State::Connected;
                    out.push(Output::Connected);
                }
                eapol::Action::Failed(why) => return self.fail(why),
            }
        }
        out
    }

    /// Retransmissions and timeouts; call every ~100 ms.
    pub fn tick(&mut self, now: u64) -> Outputs {
        match self.state {
            State::Authenticating | State::SaeConfirming | State::Associating
                if now >= self.deadline =>
            {
                self.retries += 1;
                if self.retries > MAX_RETRIES {
                    return self.fail(match self.state {
                        State::Associating => "association timed out",
                        _ => "authentication timed out",
                    });
                }
                self.deadline = now.saturating_add(RETRY_MS);
                match self.last_tx.as_deref().and_then(frame::copy_bytes) {
                    Some(f) => single(Output::TxMgmt(f)),
                    None => self.fail(NO_MEMORY),
                }
            }
            State::Handshake if now >= self.deadline => {
                self.fail("4-way handshake timed out (wrong password?)")
            }
            _ => Outputs::new(),
        }
    }

    /// Deauthenticate (user disconnect).
    pub fn disconnect(&mut self) -> Outputs {
        let mut out = self.fail("disconnected by user");
        if let Some(f) = frame::deauth(self.own, self.bss.bssid, 3) {
            out.insert(0, Output::TxMgmt(f));
        }
        out
    }

    /// Management frame protection negotiated with the AP.
    pub fn pmf(&self) -> bool {
        self.pmf
    }
    pub fn pmf_required(&self) -> bool {
        self.pmf_required
    }
    pub fn akm(&self) -> Akm {
        self.akm
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eapol::tests::{Authenticator, rng};
    use crate::sae::Sae;

    const ME: Mac = [0x02, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE];
    const AP: Mac = [0x02, 0x11, 0x22, 0x33, 0x44, 0x55];

    fn bss(security: Security, h2e: bool) -> BssInfo {
        let mut ies = Vec::new();
        ie::push(&mut ies, ie::SSID, b"home");
        ie::push(&mut ies, ie::DS_PARAMS, &[6]);
        let akms = match security {
            Security::Wpa2Psk => alloc::vec![Akm::Psk],
            Security::Wpa3Sae => alloc::vec![Akm::Psk, Akm::Sae],
            _ => Vec::new(),
        };
        if !akms.is_empty() {
            let r = Rsn {
                group: Cipher::Ccmp128,
                pairwise: alloc::vec![Cipher::Ccmp128],
                akms,
                caps: ie::RSN_CAP_MFPC,
                pmkids: Vec::new(),
                group_mgmt: Some(Cipher::BipCmac128),
            };
            ies.extend_from_slice(&r.element().unwrap());
        }
        if h2e {
            ie::push(&mut ies, ie::RSNX, &[RSNX_SAE_H2E]);
        }
        BssInfo {
            bssid: AP,
            ssid: b"home".to_vec(),
            capability: if akms_present(security) {
                0x0411
            } else {
                0x0401
            },
            beacon_interval: 100,
            channel: Some(6),
            band: crate::chan::Band::B2G,
            ies,
        }
    }

    fn akms_present(s: Security) -> bool {
        !matches!(s, Security::Open)
    }

    /// Rewrite a frame we sent as the AP's reply header (AP -> ME).
    fn from_ap(mut f: Vec<u8>) -> Vec<u8> {
        f[4..10].copy_from_slice(&ME);
        f[10..16].copy_from_slice(&AP);
        f[16..22].copy_from_slice(&AP);
        f
    }

    fn assoc_resp() -> Vec<u8> {
        let mut f = frame::auth(AP, AP, 0, 0, 0, &[]).unwrap();
        f[0..2].copy_from_slice(&frame::fc(frame::TYPE_MGMT, frame::ST_ASSOC_RESP).to_le_bytes());
        f.truncate(24);
        f.extend_from_slice(&[0x11, 0x04, 0, 0, 0x01, 0xC0]);
        from_ap(f)
    }

    fn tx(out: &[Output]) -> Vec<u8> {
        out.iter()
            .find_map(|o| {
                if let Output::TxMgmt(f) = o {
                    Some(f.clone())
                } else {
                    None
                }
            })
            .expect("no frame sent")
    }

    #[test]
    fn six_ghz_requires_sae_only_h2e_and_mandatory_pmf() {
        let mut r = rng();
        let mut ap = bss(Security::Wpa3Sae, true);
        ap.band = crate::chan::Band::B6G;
        ap.channel = Some(37);
        let mut rsn = Rsn::parse(ie::find(&ap.ies, ie::RSN).unwrap()).unwrap();
        for (mandatory, psk, h2e) in [
            (true, true, true),
            (false, false, true),
            (true, false, false),
            (true, false, true),
        ] {
            rsn.caps = ie::RSN_CAP_MFPC | if mandatory { ie::RSN_CAP_MFPR } else { 0 };
            rsn.akms = alloc::vec![Akm::Sae];
            if psk {
                rsn.akms.push(Akm::Psk);
            }
            ap.ies = rsn.element().unwrap();
            if h2e {
                ie::push(&mut ap.ies, ie::RSNX, &[RSNX_SAE_H2E]);
            }
            let result = Station::connect(ME, ap.clone(), b"sae password", 0, &mut r);
            assert_eq!(result.is_ok(), mandatory && !psk && h2e);
        }
    }

    #[test]
    fn wrong_transaction_or_bssid_does_not_authorize_association() {
        let mut r = rng();
        let (mut s, _) = Station::connect(ME, bss(Security::Open, false), b"", 0, &mut r).unwrap();
        let mut reply = from_ap(frame::auth(ME, AP, 0, 1, 0, &[]).unwrap());
        assert!(s.rx_mgmt(&reply, 1, &mut r).is_empty());
        reply[26] = 2;
        reply[16] ^= 2;
        assert!(s.rx_mgmt(&reply, 2, &mut r).is_empty());
        assert_eq!(s.state, State::Authenticating);
        reply[16] ^= 2;
        s.rx_mgmt(&reply, 3, &mut r);
        let mut assoc = assoc_resp();
        assoc[28] = 0;
        assert!(matches!(
            s.rx_mgmt(&assoc, 4, &mut r).as_slice(),
            [Output::Disconnected(_)]
        ));
    }

    #[test]
    fn open_network() {
        let mut r = rng();
        let (mut s, out) =
            Station::connect(ME, bss(Security::Open, false), b"", 0, &mut r).unwrap();
        let auth = tx(&out);
        assert_eq!(frame::parse_auth(&auth).unwrap().0, frame::AUTH_OPEN);
        let out = s.rx_mgmt(
            &from_ap(frame::auth(ME, AP, 0, 2, 0, &[]).unwrap()),
            10,
            &mut r,
        );
        assert_eq!(
            frame::Header::parse(&tx(&out)).unwrap().subtype(),
            frame::ST_ASSOC_REQ
        );
        let out = s.rx_mgmt(&assoc_resp(), 20, &mut r);
        assert!(out.contains(&Output::Connected));
        assert_eq!(s.aid, 1);
    }

    #[test]
    fn assoc_request_carries_ht_caps() {
        let mut r = rng();
        let mut b = bss(Security::Open, false);
        ie::push(
            &mut b.ies,
            caps::HT_CAPS,
            &caps::ht_caps(&caps::Profile::AX210),
        );
        let (mut s, _) = Station::connect(ME, b, b"", 0, &mut r).unwrap();
        s.profile = caps::Profile::AX210;
        let out = s.rx_mgmt(
            &from_ap(frame::auth(ME, AP, 0, 2, 0, &[]).unwrap()),
            10,
            &mut r,
        );
        let req = tx(&out);
        assert!(ie::find(&req[28..], caps::HT_CAPS).is_some());
        assert!(ie::find(&req[28..], caps::VHT_CAPS).is_none()); // 2.4 GHz
    }

    /// Full 4-way handshake against the test authenticator (whose
    /// addresses AA/SPA equal AP/ME here).
    fn handshake(s: &mut Station, pmk: &[u8], rsne: Vec<u8>) {
        let mut ap = Authenticator::new(s.akm, pmk, rsne);
        let out = s.rx_eapol(&ap.msg1(), 30);
        let Some(Output::TxEapol(m2)) = out.first() else {
            panic!("no msg2: {:?}", out)
        };
        let m3 = ap.msg3(m2).expect("AP rejected msg2");
        let out = s.rx_eapol(&m3, 40);
        let Some(Output::TxEapol(m4)) = out.first() else {
            panic!("no msg4: {:?}", out)
        };
        assert!(ap.check_msg4(m4));
        assert!(out.contains(&Output::InstallPairwise {
            cipher: Cipher::Ccmp128,
            key: ap.tk()
        }));
        assert!(out.iter().any(|o| matches!(o, Output::InstallGroup { .. })));
        assert!(out.contains(&Output::Connected));
        assert_eq!(s.state, State::Connected);
    }

    #[test]
    fn wpa2_network() {
        let mut r = rng();
        let b = bss(Security::Wpa2Psk, false);
        let (mut s, _) = Station::connect(ME, b.clone(), b"correct horse", 0, &mut r).unwrap();
        s.rx_mgmt(
            &from_ap(frame::auth(ME, AP, 0, 2, 0, &[]).unwrap()),
            10,
            &mut r,
        );
        let out = s.rx_mgmt(&assoc_resp(), 20, &mut r);
        assert!(matches!(out[0], Output::Associated { aid: 1, .. }));
        assert_eq!(s.state, State::Handshake);
        // Addresses here differ from the eapol tests' AA/SPA, so run the
        // authenticator directly against the supplicant keys.
        let pmk = crypto::wpa_psk(b"correct horse", b"home");
        assert_eq!(*s.pmk, [0; 32]);
        let rsne = ie::find(&b.ies, ie::RSN).map(|x| {
            let mut e = Vec::new();
            ie::push(&mut e, ie::RSN, x);
            e
        });
        handshake(&mut s, &pmk, rsne.unwrap());
        assert!(s.tick(20 + HANDSHAKE_MS + 1).is_empty());
    }

    #[test]
    fn wpa3_sae_network() {
        for h2e in [false, true] {
            let mut r = rng();
            let b = bss(Security::Wpa3Sae, h2e);
            let (mut s, out) = Station::connect(ME, b, b"sae password", 0, &mut r).unwrap();
            let commit = tx(&out);
            let (algo, seq, status, body) = frame::parse_auth(&commit).unwrap();
            assert_eq!((algo, seq), (frame::AUTH_SAE, 1));
            assert_eq!(status == frame::STATUS_SAE_HASH_TO_ELEMENT, h2e);
            // The AP side.
            let mut ap = if h2e {
                Sae::new_h2e(&sae::h2e_pt(b"home", b"sae password", None), AP, ME, &mut r)
            } else {
                Sae::new(b"sae password", AP, ME, &mut r).unwrap()
            };
            ap.process_commit(body).unwrap();
            let out = s.rx_mgmt(
                &from_ap(
                    frame::auth(ME, AP, frame::AUTH_SAE, 1, ap.commit_status(), &ap.commit())
                        .unwrap(),
                ),
                10,
                &mut r,
            );
            let conf = tx(&out);
            let (_, seq, _, cbody) = frame::parse_auth(&conf).unwrap();
            assert_eq!(seq, 2);
            ap.process_confirm(cbody).unwrap();
            let out = s.rx_mgmt(
                &from_ap(frame::auth(ME, AP, frame::AUTH_SAE, 2, 0, &ap.confirm()).unwrap()),
                20,
                &mut r,
            );
            let areq = tx(&out);
            assert_eq!(
                frame::Header::parse(&areq).unwrap().subtype(),
                frame::ST_ASSOC_REQ
            );
            let rsn = Rsn::parse(ie::find(&areq[28..], ie::RSN).unwrap()).unwrap();
            assert_eq!(rsn.akms, alloc::vec![Akm::Sae]);
            assert!(rsn.caps & ie::RSN_CAP_MFPR != 0);
            assert_eq!(ie::find(&areq[28..], ie::RSNX), h2e.then_some(&[0x20][..]));
            assert_eq!(*s.pmk, ap.pmk());
            assert!(s.sae.is_none());
            s.rx_mgmt(&assoc_resp(), 30, &mut r);
            assert_eq!(*s.pmk, [0; 32]);
            let mut e = Vec::new();
            ie::push(&mut e, ie::RSN, ie::find(&s.bss.ies, ie::RSN).unwrap());
            let pmk = ap.pmk();
            handshake(&mut s, &pmk, e);
        }
    }

    #[test]
    fn retries_then_timeout() {
        let mut r = rng();
        let (mut s, _) = Station::connect(ME, bss(Security::Open, false), b"", 0, &mut r).unwrap();
        for i in 1..=MAX_RETRIES as u64 {
            assert!(matches!(s.tick(i * RETRY_MS + 1)[0], Output::TxMgmt(_)));
        }
        assert_eq!(
            s.tick(10 * RETRY_MS),
            single(Output::Disconnected("authentication timed out"))
        );
    }

    #[test]
    fn rejects_short_passphrase_and_enterprise() {
        let mut r = rng();
        assert!(Station::connect(ME, bss(Security::Wpa2Psk, false), b"short", 0, &mut r).is_err());
        assert!(Station::connect(ME, bss(Security::Wpa2Psk, false), b"", 0, &mut r).is_err());
    }
}
