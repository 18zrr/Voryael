//! iwlwifi firmware image (`.ucode`) and platform NVM (`.pnvm`) parsing.
//!
//! Both files are TLV streams. The ucode carries the image loader (IML),
//! the runtime sections for the LMAC, UMAC and paging CPUs (separated by
//! marker sections), capability/API bitmaps and the command version table.

use alloc::vec::Vec;

const MAGIC: u32 = 0x0a4c_5749; // "IWL\n"
const HEADER_LEN: usize = 4 + 4 + 64 + 4 + 4 + 8;

const TLV_PHY_SKU: u32 = 23;
const TLV_SEC_RT: u32 = 19;
const TLV_API_CHANGES: u32 = 29;
const TLV_ENABLED_CAPABILITIES: u32 = 30;
const TLV_CMD_VERSIONS: u32 = 48;
const TLV_IML: u32 = 52;
const TLV_HW_TYPE: u32 = 58;
const TLV_PNVM_VERSION: u32 = 62;
const TLV_PNVM_SKU: u32 = 64;

const CPU1_CPU2_SEPARATOR: u32 = 0xFFFF_CCCC;
const PAGING_SEPARATOR: u32 = 0xAAAA_BBBB;

/// PCI identifies the platform power timings. The runtime still requires
/// an independent match against the MAC and RF registers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Ty,
    So,
    SoLongLatency,
}

impl Platform {
    pub fn from_pci(vendor: u16, device: u16) -> Option<Self> {
        match (vendor, device) {
            (0x8086, 0x2725) => Some(Self::Ty),
            (0x8086, 0x7af0 | 0x7f70) => Some(Self::So),
            (0x8086, 0x51f0 | 0x51f1 | 0x54f0 | 0x7a70) => Some(Self::SoLongLatency),
            _ => None,
        }
    }

    pub fn integrated(self) -> bool {
        self != Self::Ty
    }
}

/// Only RF combinations for which we ship a matching runtime. In particular
/// an unknown CNVi RF must never fall back to the AX211 image.
pub fn family(integrated: bool, rev: u32, rf: u32) -> Option<&'static str> {
    // The concurrent dual-band variant (e.g. AX411) shares the GF type
    // with AX211 but requires separate platform qualification.
    if rf & (1 << 28) != 0 {
        return None;
    }
    match (integrated, (rev >> 4) & 0xfff, (rf >> 12) & 0xfff) {
        (true, 0x37 | 0x43, 0x10d) => Some("so-a0-gf-a0"),
        (true, 0x37, 0x10a | 0x10c) => Some("so-a0-hr-b0"),
        (false, 0x42, 0x10d) => Some("ty-a0-gf-a0"),
        _ => None,
    }
}

macro_rules! blob {
    ($name:literal) => {
        include_bytes!(concat!("../../../../boot/firmware/iwlwifi-", $name))
    };
}

pub fn runtime(family: &str) -> Option<&'static [u8]> {
    Some(match family {
        "so-a0-gf-a0" => blob!("so-a0-gf-a0-72.ucode"),
        "so-a0-hr-b0" => blob!("so-a0-hr-b0-72.ucode"),
        "ty-a0-gf-a0" => blob!("ty-a0-gf-a0-72.ucode"),
        _ => return None,
    })
}

pub fn pnvm(family: &str) -> Option<&'static [u8]> {
    Some(match family {
        "so-a0-gf-a0" => blob!("so-a0-gf-a0-72.pnvm"),
        "ty-a0-gf-a0" => blob!("ty-a0-gf-a0-72.pnvm"),
        _ => return None,
    })
}

fn complete(mut bytes: &[u8]) -> bool {
    for _ in 0..4096 {
        if bytes.is_empty() {
            return true;
        }
        if bytes.len() < 8 {
            return false;
        }
        let size = le32(bytes, 4) as usize;
        let Some(rest) = bytes.get(8 + size.next_multiple_of(4)..) else {
            return false;
        };
        bytes = rest;
    }
    false
}

pub struct Section<'a> {
    pub data: &'a [u8],
}

pub struct Firmware<'a> {
    pub version: &'a str,
    pub iml: &'a [u8],
    pub lmac: Vec<Section<'a>>,
    pub umac: Vec<Section<'a>>,
    pub paging: Vec<Section<'a>>,
    pub phy_sku: u32,
    band_in_rx: bool,
    capa: [u32; 8],
    cmd_versions: &'a [u8],
}

fn tlvs(mut d: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    core::iter::from_fn(move || {
        if d.len() < 8 {
            return None;
        }
        let t = u32::from_le_bytes(d[0..4].try_into().unwrap());
        let l = u32::from_le_bytes(d[4..8].try_into().unwrap()) as usize;
        if d.len() - 8 < l {
            return None;
        }
        let v = &d[8..8 + l];
        d = &d[(8 + l.next_multiple_of(4)).min(d.len())..];
        Some((t, v))
    })
}

fn le32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(b[off..off + 4].try_into().unwrap())
}

impl<'a> Firmware<'a> {
    pub fn parse(d: &'a [u8]) -> Result<Self, &'static str> {
        if d.len() < HEADER_LEN || le32(d, 0) != 0 || le32(d, 4) != MAGIC {
            return Err("not an iwlwifi TLV firmware file");
        }
        if d.len() > 4 << 20 || le32(d, 72) != 72 || !complete(&d[HEADER_LEN..]) {
            return Err("unsupported or truncated Intel runtime");
        }
        let human = &d[8..72];
        let end = human.iter().position(|&c| c == 0).unwrap_or(64);
        let mut fw = Firmware {
            version: core::str::from_utf8(&human[..end]).map_err(|_| "invalid firmware name")?,
            iml: &[],
            lmac: Vec::new(),
            umac: Vec::new(),
            paging: Vec::new(),
            phy_sku: 0,
            band_in_rx: false,
            capa: [0; 8],
            cmd_versions: &[],
        };
        // 0 = LMAC, 1 = UMAC, 2 = paging.
        let mut part = 0;
        for (t, v) in tlvs(&d[HEADER_LEN..]) {
            match t {
                TLV_SEC_RT if v.len() >= 4 => {
                    let offset = le32(v, 0);
                    match offset {
                        CPU1_CPU2_SEPARATOR => part = 1,
                        PAGING_SEPARATOR => part = 2,
                        _ => {
                            let sections = match part {
                                0 => &mut fw.lmac,
                                1 => &mut fw.umac,
                                _ => &mut fw.paging,
                            };
                            if sections.len() >= 64 || v.len() == 4 {
                                return Err("invalid firmware section count or length");
                            }
                            sections
                                .try_reserve(1)
                                .map_err(|_| "no memory for firmware index")?;
                            sections.push(Section { data: &v[4..] });
                        }
                    }
                }
                TLV_SEC_RT => return Err("short firmware section"),
                TLV_IML if fw.iml.is_empty() && !v.is_empty() => fw.iml = v,
                TLV_IML => return Err("invalid image loader"),
                TLV_PHY_SKU if v.len() >= 4 => fw.phy_sku = le32(v, 0),
                TLV_API_CHANGES if v.len() == 8 && le32(v, 0) == 1 => {
                    fw.band_in_rx = le32(v, 4) & (1 << 27) != 0;
                }
                TLV_ENABLED_CAPABILITIES if v.len() >= 8 => {
                    let idx = le32(v, 0) as usize;
                    if idx < fw.capa.len() {
                        fw.capa[idx] = le32(v, 4);
                    }
                }
                TLV_CMD_VERSIONS => {
                    if !fw.cmd_versions.is_empty() || v.is_empty() || v.len() % 4 != 0 {
                        return Err("invalid command table");
                    }
                    fw.cmd_versions = v;
                }
                _ => {}
            }
        }
        if fw.iml.is_empty() || fw.lmac.is_empty() || fw.umac.is_empty() {
            return Err("firmware has no image loader or runtime sections");
        }
        Ok(fw)
    }

    /// Layouts implemented by the Gen3 transport. Reject incompatible
    /// tables before enabling the image loader, even for the same API.
    pub fn compatible(&self) -> bool {
        use crate::mvm::*;
        self.band_in_rx
            && self.has_capa(1)
            && self.has_capa(37)
            && self.cmd_version(SYSTEM, SOC_CONFIGURATION) == Some(2)
            && self.has_capa(89)
            && !self.has_capa(32)
            && self.notif_version(LEGACY, ALIVE) == Some(6)
            && self.notif_version(LEGACY, RX_MPDU) == Some(5)
            && self.notif_version(REGULATORY_NVM, NVM_GET_INFO) == Some(4)
            && self.cmd_version(MAC_CONF, SESSION_PROTECTION) == Some(1)
            && self.notif_version(MAC_CONF, SESSION_PROTECTION_NOTIF) == Some(2)
            && matches!(self.notif_version(LONG, MCC_UPDATE), Some(5 | 6))
            && [
                (ADD_STA, 12),
                (ADD_STA_KEY, 3),
                (SCAN_CFG, 5),
                (SCAN_REQ_UMAC, 15),
                (TX_CMD, 10),
                (SCD_QUEUE_CFG, 2),
                (PHY_CONTEXT, 3),
            ]
            .into_iter()
            .all(|(c, v)| self.cmd_version(LEGACY, c) == Some(v))
    }

    pub fn has_capa(&self, bit: usize) -> bool {
        self.capa
            .get(bit / 32)
            .is_some_and(|w| w & (1 << (bit % 32)) != 0)
    }

    // The pinned images repeat a command ID. Preserve the last record
    // convention of the old map without allocating one node per group.
    fn versions(&self, group: u8, cmd: u8) -> Option<&[u8]> {
        self.cmd_versions
            .rchunks_exact(4)
            .find(|e| e[..2] == [cmd, group])
    }

    /// Command version the firmware implements (group 0 and 1 are the
    /// same "legacy" namespace).
    pub fn cmd_version(&self, group: u8, cmd: u8) -> Option<u8> {
        let v = self.versions(group, cmd).or_else(|| {
            if group <= 1 {
                self.versions(group ^ 1, cmd)
            } else {
                None
            }
        })?[2];
        (v != 99 && v != 0).then_some(v)
    }

    /// Notification version the firmware sends.
    pub fn notif_version(&self, group: u8, cmd: u8) -> Option<u8> {
        let v = self.versions(group, cmd)?[3];
        (v != 99 && v != 0).then_some(v)
    }

    /// Valid TX/RX antenna masks from the PHY SKU.
    pub fn valid_tx_ant(&self) -> u32 {
        match (self.phy_sku >> 16) & 0xF {
            0 => 3,
            a => a,
        }
    }
    pub fn valid_rx_ant(&self) -> u32 {
        match (self.phy_sku >> 20) & 0xF {
            0 => 3,
            a => a,
        }
    }
}

/// Find the PNVM payload for this device: the SKU section matching the
/// ALIVE-reported `sku` whose HW_TYPE matches the MAC/RF type. The
/// payload chunks are concatenated into one DRAM block.
pub fn pnvm_payload(d: &[u8], sku: [u32; 3], mac_type: u16, rf_id: u16) -> Option<(u32, Vec<u8>)> {
    if d.len() > 1 << 20 || !complete(d) || sku == [0; 3] {
        return None;
    }
    let mut it = tlvs(d).peekable();
    while let Some((t, v)) = it.next() {
        if t != TLV_PNVM_SKU || v.len() < 12 {
            continue;
        }
        let this = [le32(v, 0), le32(v, 4), le32(v, 8)];
        let mut hw_match = false;
        let mut version = 0;
        let mut payload = Vec::new();
        while let Some(&(t2, v2)) = it.peek() {
            if t2 == TLV_PNVM_SKU {
                break;
            }
            it.next();
            match t2 {
                TLV_PNVM_VERSION if v2.len() >= 4 => version = le32(v2, 0),
                TLV_HW_TYPE if v2.len() >= 4 => {
                    let mt = u16::from_le_bytes([v2[0], v2[1]]);
                    let rf = u16::from_le_bytes([v2[2], v2[3]]);
                    if mt == mac_type && rf == rf_id {
                        hw_match = true;
                    }
                }
                TLV_SEC_RT if this == sku && v2.len() >= 4 && le32(v2, 0) != 0xddddeeee => {
                    payload.try_reserve(v2.len() - 4).ok()?;
                    payload.extend_from_slice(&v2[4..]);
                }
                _ => {}
            }
        }
        if this == sku && hw_match && !payload.is_empty() {
            return Some((version, payload));
        }
    }
    None
}

#[test]
fn pinned_families_require_intact_images_and_matching_sku() {
    use crate::mvm::*;
    for (soc, rf, mac, sku) in [
        (true, 0x10d, 0x37, 0x610d1),
        (false, 0x10d, 0x42, 0x610d0),
        (true, 0x10a, 0x37, 0),
    ] {
        let name = family(soc, (mac as u32) << 4, rf << 12).unwrap();
        let d = runtime(name).unwrap();
        let fw = Firmware::parse(d).unwrap();
        assert!(fw.compatible());
        for bytes in fw
            .lmac
            .iter()
            .chain(&fw.umac)
            .chain(&fw.paging)
            .map(|s| s.data)
            .chain([fw.iml, fw.cmd_versions])
        {
            assert!(!bytes.is_empty());
            assert!(d.as_ptr_range().contains(&bytes.as_ptr()));
            assert!(bytes.as_ptr_range().end <= d.as_ptr_range().end);
        }
        assert_eq!(fw.notif_version(LEGACY, ALIVE), Some(6));
        for (c, v) in [
            (ADD_STA, 12),
            (SCAN_REQ_UMAC, 15),
            (TX_CMD, 10),
            (SCD_QUEUE_CFG, 2),
            (PHY_CONTEXT, 3),
        ] {
            assert_eq!(fw.cmd_version(LEGACY, c), Some(v));
        }
        assert!(Firmware::parse(&d[..d.len() - 1]).is_err());
        if sku != 0 {
            let p = pnvm(name).unwrap();
            assert!(pnvm_payload(p, [sku, 0, 0], mac, rf as u16).is_some());
            assert!(pnvm_payload(p, [sku, 0, 0], 0, rf as u16).is_none());
            assert!(pnvm_payload(&p[..p.len() - 1], [sku, 0, 0], mac, rf as u16).is_none());
        }
    }
    assert!(family(true, 0, 0).is_none());
    assert!(family(true, 0x370, 0x105000).is_none());
    assert!(family(true, 0x420, 0x10d000).is_none());
    assert!(family(true, 0x370, 0x10e000).is_none());
    assert!(family(true, 0x370, 0x1010d000).is_none());
}
