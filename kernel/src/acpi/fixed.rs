//! Validate the subset of fixed ACPI hardware that can be used with
//! 16-bit System I/O on x86. Parsing a table never reads a device.
use super::tables::{quad, word};

const HW_REDUCED: u32 = 1 << 20;
const CONTROL_METHOD_BUTTON: u32 = 1 << 4;
const RESET_SUPPORTED: u32 = 1 << 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Decoder {
    Piix4(u32, u32),
    Ich9(u32, u32),
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Fixed {
    pub(super) events: [u16; 2],
    pub(super) controls: [u16; 2],
    pub(super) enable: Option<u8>,
    pub(super) button: bool,
    pub(super) decoder: Decoder,
}

/// Never derive an arbitrary output port or byte from a reset descriptor.
/// A separate legacy keyboard-controller path observes its input status.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Reset {
    pub(super) cf9: Option<u8>,
    pub(super) keyboard: bool,
}

fn layout(f: &[u8]) -> Option<u32> {
    // The parent has already checked the complete SDT checksum. Reject
    // a truncated extended register bank instead of falling back to v1.
    if !f.starts_with(b"FACP") || word(f, 4)? as usize != f.len() { return None; }
    let min = match *f.get(8)? {
        1 if f.len() == 116 => 116,
        2..=4 => 244,
        5 => 268,
        6 => 276,
        _ => return None,
    };
    if f.len() < min { return None; }
    word(f, 112)
}

impl Reset {
    pub(super) fn parse(f: &[u8]) -> Self {
        let Some(flags) = layout(f) else { return Self { cf9: None, keyboard: false } };
        let keyboard = f[8] == 1 || f[109] & 2 != 0;
        let cf9 = if f[8] >= 2 && flags & RESET_SUPPORTED != 0 &&
            f[116..119] == [1, 8, 0] && matches!(f[119], 0 | 1) &&
            quad(f, 120) == Some(0xcf9) && matches!(f[128], 0x06 | 0x0e | 0x0f) {
            Some(f[128])
        } else { None };
        Self { cf9, keyboard }
    }
}

/// The legacy and extended descriptions must not disagree. PM1 event
/// blocks consist of two 16-bit registers, not one 32-bit transaction.
fn block(f: &[u8], legacy: usize, gas: usize, bits: u8, access: u8) -> Option<u16> {
    let port = u16::try_from(word(f, legacy)?).ok()?;
    if f[8] == 1 { return Some(port); }
    let g = f.get(gas..gas + 12)?;
    if g == [0; 12] { return Some(port); }
    if g[..3] != [1, bits, 0] || !(g[3] == 0 || g[3] == access) { return None; }
    let extended = u16::try_from(quad(g, 4)?).ok()?;
    (port == 0 || extended == port).then_some(extended)
}

impl Fixed {
    pub(super) fn parse(f: &[u8], decoder: Decoder) -> Option<Self> {
        let flags = layout(f)?;
        if flags & HW_REDUCED != 0 || f[88] != 4 || f[89] != 2 || f[91] != 4 { return None; }
        let a = block(f, 56, 148, 32, 2)?;
        let b = block(f, 60, 160, 32, 2)?;
        let controls = [block(f, 64, 172, 16, 2)?, block(f, 68, 184, 16, 2)?];
        let timer = block(f, 76, 208, 32, 3)?;
        // Only accept the conventional contiguous PM blocks. Keep writes
        // out of legacy devices, CF8/CFC and the top of the port space.
        let base = |p: u16| (0x400..=0xfff0).contains(&p) && p & 15 == 0 && p != 0xcf0;
        if !base(a) || controls[0] != a + 4 || timer != a + 8 { return None; }
        if b == 0 {
            if controls[1] != 0 { return None; }
        } else if b == a || !base(b) || controls[1] != b + 4 {
            return None;
        }
        let smi = word(f, 48)?;
        let enable = match (smi, f[52], f[53]) {
            (0, 0, 0) | (0xb2, 0, 0) => None,
            (0xb2, 0xf1, 0xf0) | (0xb2, 2, 3) | (0xb2, 0xa1, 0xa0) => Some(f[52]),
            _ => return None,
        };
        // Cross-check the live PMBASE and ACPI decode bit on the two
        // supported emulated controllers. No second register bank exists.
        let matches = match decoder {
            Decoder::Piix4(reg, ctl) => b == 0 && a & 63 == 0 && reg == u32::from(a) | 1
                && ctl & 1 != 0 && matches!(enable, None | Some(0xf1)),
            Decoder::Ich9(reg, ctl) => b == 0 && a & 127 == 0 && reg == u32::from(a) | 1
                && ctl & 128 != 0 && matches!(enable, None | Some(2)),
            Decoder::Other => true,
        };
        matches.then_some(Self {
            events: [a, b], controls, enable,
            button: flags & CONTROL_METHOD_BUTTON == 0, decoder,
        })
    }

    /// Keep SLP_EN clear for the first programming pass, and never echo
    /// the write-only global release bit back to the firmware.
    pub(super) fn sleep_word(control: u16, kind: u16) -> Option<u16> {
        if control == u16::MAX || kind & !0x1c00 != 0 { return None; }
        Some((control & !(0x3c00 | 4)) | kind)
    }
}

#[cfg(test)]
mod tests {
    use alloc::{vec, vec::Vec};
    use super::*;

    fn description(extended: bool) -> Vec<u8> {
        let length: u32 = if extended { 244 } else { 116 };
        let mut f = vec![0; length as usize];
        f[..4].copy_from_slice(b"FACP");
        f[4..8].copy_from_slice(&length.to_le_bytes());
        f[8] = if extended { 3 } else { 1 };
        f[48] = 0xb2;
        f[52..54].copy_from_slice(if extended { &[2, 3] } else { &[0xf1, 0xf0] });
        f[88..92].copy_from_slice(&[4, 2, 0, 4]);
        for (off, gas, bits, port) in [(56, 148, 32, 0x600u16), (64, 172, 16, 0x604), (76, 208, 32, 0x608)] {
            f[off..off+2].copy_from_slice(&port.to_le_bytes());
            if extended {
                f[gas..gas+2].copy_from_slice(&[1, bits]);
                f[gas+4..gas+6].copy_from_slice(&port.to_le_bytes());
            }
        }
        if extended {
            f[109] = 2;
            f[113] = 4;
            f[116..118].copy_from_slice(&[1, 8]);
            f[120..122].copy_from_slice(&0xcf9u16.to_le_bytes());
            f[128] = 15;
        }
        f
    }

    #[test]
    fn pm_banks_must_match_firmware_and_the_chipset() {
        let pc = description(false);
        let pci = Decoder::Piix4(0x601, 1);
        let q35 = Decoder::Ich9(0x601, 0x80);
        assert_eq!(Fixed::parse(&pc, pci).unwrap().controls, [0x604, 0]);
        assert!(Fixed::parse(&pc, q35).is_none());
        let ext = description(true);
        assert_eq!(Fixed::parse(&ext, q35).unwrap().events, [0x600, 0]);
        assert!(Fixed::parse(&ext, pci).is_none());
        assert!(Fixed::parse(&ext, Decoder::Ich9(0x681, 0x80)).is_none());
        assert!(Fixed::parse(&ext, Decoder::Ich9(0x601, 0)).is_none());
        let mut only_x = ext.clone();
        only_x[56..80].fill(0);
        assert_eq!(Fixed::parse(&only_x, q35), Fixed::parse(&ext, q35));
        let mut dual = pc.clone();
        dual[61] = 7;
        dual[68..70].copy_from_slice(&0x704u16.to_le_bytes());
        assert!(Fixed::parse(&dual, pci).is_none());
        assert_eq!(Fixed::parse(&dual, Decoder::Other).unwrap().controls[1], 0x704);
        dual[112] |= 16;
        assert!(!Fixed::parse(&dual, Decoder::Other).unwrap().button);
    }

    #[test]
    fn reject_ambiguous_malformed_or_unsafe_ports() {
        let original = description(true);
        for i in 0..original.len() {
            assert!(Fixed::parse(&original[..i], Decoder::Other).is_none());
            assert_eq!(Reset::parse(&original[..i]).cf9, None);
        }
        for (i, v) in [(8, 1), (48, 0x64), (49, 1), (52, 3), (56, 2), (60, 8), (65, 7),
                       (68, 8), (79, 2), (88, 8), (89, 4), (91, 2), (114, 16), (148, 0),
                       (149, 16), (150, 1), (151, 3), (152, 8), (159, 1), (172, 2), (174, 2),
                       (175, 1), (179, 1), (191, 8), (209, 16), (212, 4)] {
            let mut f = original.clone();
            f[i] = v;
            assert!(Fixed::parse(&f, Decoder::Other).is_none(), "{i}");
        }
        for addr in [0u16, 0x60, 0x3f0, 0xcf0, 0xfffc] {
            let mut f = description(false);
            for (off, value) in [(56, addr), (64, addr.wrapping_add(4)), (76, addr.wrapping_add(8))] {
                f[off..off+2].copy_from_slice(&value.to_le_bytes());
            }
            assert!(Fixed::parse(&f, Decoder::Other).is_none());
        }
    }

    #[test]
    fn reset_and_sleep_commands_are_constrained() {
        let original = description(true);
        assert_eq!(Reset::parse(&original), Reset { cf9: Some(15), keyboard: true });
        for (i, value) in [(113, 0), (116, 0), (117, 16), (118, 1), (119, 2), (120, 0xf8),
                           (125, 8), (128, 0), (128, 0xff)] {
            let mut f = original.clone();
            f[i] = value;
            assert_eq!(Reset::parse(&f).cf9, None, "{i}");
        }
        assert_eq!(Fixed::sleep_word(0xffff, 0), None);
        assert_eq!(Fixed::sleep_word(0x3c05, 0x1400), Some(0x1401));
        assert_eq!(Fixed::sleep_word(1, 1 << 13), None);
        assert_eq!(Fixed::sleep_word(1, 0x4001), None);
    }
}
