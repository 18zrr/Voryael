//! Decoder layout for qualified Ethernet and chipset endpoints.
//! Never infer geometry from a vendor ID alone.
pub(crate) type Bars = [u32; 6];
pub(crate) const STRIDE: u32 = 512 << 10;

/// Check a port claim without disabling or sizing a live peer. A BAR is
/// naturally aligned to its power-of-two extent, so the lowest set address
/// bit bounds even an unknown device's possible decode. Skip wide BAR tails.
pub(crate) fn port_conflict(ids: u32, class: u32, subsystem: u32, bars: Bars, base: u16, len: u16) -> bool {
    let start = u32::from(base);
    let end = start + u32::from(len);
    let model = Model::identify(ids, class, subsystem);
    let mut i = 0;
    while i < bars.len() {
        let value = bars[i];
        if value & 1 != 0 {
            let addr = value & !3;
            if addr != 0 && addr < end {
                let upper = addr & addr.wrapping_neg();
                let size = match (ids, class >> 8, i) {
                    (0x7020_8086 | 0x7112_8086, 0x0c0300, 4) => 32, // UHCI
                    (0x2922_8086, 0x010601, 4) => 32, // ICH9 AHCI index/data bank
                    (0x2930_8086, 0x0c0500, 4) => 64, // Q35 SMBus decoder
                    (0x7010_8086, 0x010180, 4) => 16, // PIIX3 IDE
                    // OVMF's transitional VirtIO SCSI boot controller.
                    // Legacy transport + SCSI configuration fit in 64 bytes.
                    (0x1004_1af4, 0x010000, 0)
                        if class as u8 == 0 && subsystem == 0x0008_1af4 => 64,
                    _ => model.map(|m| m.masks()[i]).filter(|mask| mask & 3 == 1)
                        .map_or(upper, |mask| (mask & !3).wrapping_neg()),
                };
                if size > upper || addr + size > start { return true; }
            }
        }
        i += if value & 7 == 4 { 2 } else { 1 };
    }
    false
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Model { E1000, E1000e, Transitional, Modern }

impl Model {
    pub(crate) fn identify(ids: u32, class: u32, subsystem: u32) -> Option<Self> {
        Some(match (ids, class, subsystem) {
            (0x100e_8086, 0x0200_0003, 0x1100_1af4) => Self::E1000,
            (0x10d3_8086, 0x0200_0000, 0x0000_8086) => Self::E1000e,
            (0x1000_1af4, 0x0200_0000, 0x0001_1af4) => Self::Transitional,
            (0x1041_1af4, 0x0200_0001, 0x1100_1af4) => Self::Modern,
            _ => return None,
        })
    }

    pub(crate) fn masks(self) -> Bars {
        match self {
            Self::E1000 => [0xfffe0000, 0xffffffc1, 0, 0, 0, 0],
            Self::E1000e => [0xfffe0000, 0xfffe0000, 0xffffffe1, 0xffffc000, 0, 0],
            Self::Transitional => [0xffffffe1, 0xfffff000, 0, 0, 0xffffc00c, !0],
            Self::Modern => [0, 0xfffff000, 0, 0, 0xffffc00c, !0],
        }
    }

    /// Only memory decode is needed. Leave the legacy I/O BAR unassigned
    /// on a new adapter, and its command bit clear throughout its lifetime.
    pub(crate) fn at(self, base: u32) -> Bars {
        match self {
            Self::E1000 => [base, 1, 0, 0, 0, 0],
            Self::E1000e => [base, base + 0x20000, 1, base + 0x40000, 0, 0],
            Self::Transitional | Self::Modern =>
                [u32::from(self == Self::Transitional), base + 0x4000, 0, 0, base | 12, 0],
        }
    }

    pub(crate) fn blank(self) -> Bars {
        match self {
            Self::E1000 => [0, 1, 0, 0, 0, 0],
            Self::E1000e => [0, 0, 1, 0, 0, 0],
            Self::Transitional => [1, 0, 0, 0, 12, 0],
            Self::Modern => [0, 0, 0, 0, 12, 0],
        }
    }

    /// Validate even a returning firmware assignment before enabling it.
    /// The caller also checks it against the saved owner's exact values.
    pub(crate) fn permits(self, bars: Bars, mut accepted: impl FnMut(u8, u64, u64) -> bool) -> bool {
        let masks = self.masks();
        let mut i = 0;
        let mut ranges = [(0u64, 0u64); 6];
        while i < 6 {
            let mask = masks[i];
            let value = bars[i];
            if mask == 0 {
                if value != 0 { return false; }
            } else if mask & 1 != 0 {
                if value & !mask != 0 || value & 1 == 0 || value > 0xffff { return false; }
            } else {
                if value & 15 != mask & 15 { return false; }
                let bar = i as u8;
                let mut start = (value & !15) as u64;
                let size = (mask & !15).wrapping_neg() as u64;
                if mask & 4 != 0 {
                    i += 1;
                    start |= (bars[i] as u64) << 32;
                }
                let Some(end) = start.checked_add(size) else { return false };
                if start < 0x1000000 || end > 1 << 52 || !start.is_multiple_of(size)
                    || ranges.iter().any(|&(a, b)| a < end && b > start)
                    || !accepted(bar, start, size) { return false; }
                ranges[i] = (start, end);
            }
            i += 1;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;
    use super::*;
    impl Model {
        fn valid(self, bars: Bars) -> bool { self.permits(bars, |_, _, _| true) }
    }

    #[test]
    fn port_claims_include_lower_decoders_and_skip_wide_tails() {
        let conflict = |bars| port_conflict(0, 0, 0, bars, 0xc060, 32);
        assert!(conflict([0xc041,0,0,0,0,0])); // possible 64-byte peer
        assert!(conflict([0,0,0,0,0,0xc07d]));
        assert!(!conflict([0xc021,0xc081,4,0xc061,0,0]));
        let nic = [0xfeb60000,0xfeb80000,0xc041,0xfeb74000,0,0];
        assert!(!port_conflict(0x10d3_8086,0x0200_0000,0x8086,nic,0xc060,32));
        assert!(port_conflict(0x10d3_8086,0x0200_0001,0x8086,nic,0xc060,32));
        assert!(port_conflict(0x100e_8086,0x0200_0003,0x1100_1af4,
            [0xfeb60000,0xc041,0,0,0,0],0xc060,32));
        let scsi = [0x6001,0x81011000,0,0,12,0x60];
        let overlaps = |sub, base| port_conflict(0x1004_1af4,0x0100_0000,sub,scsi,base,32);
        assert!(overlaps(0x0008_1af4, 0x6020));
        assert!(!overlaps(0x0008_1af4, 0x6080));
        assert!(overlaps(0, 0x6080));
        assert!(port_conflict(0x2930_8086,0x0c05_0000,0,[0,0,0,0,0x6001,0],0x6020,32));
    }

    #[test]
    fn reject_collisions_on_secondary_decoders_and_preserve_wide_indices() {
        let bars = Model::E1000e.at(0x40000000);
        for conflict in [0, 1, 3] {
            assert!(!Model::E1000e.permits(bars, |i, _, _| i != conflict));
        }
        let mut decoders = Vec::new();
        assert!(Model::Modern.permits([0,0xfebf0000,0,0,12,0x60], |i, start, size| {
            decoders.push((i, start, size));
            true
        }));
        assert_eq!(decoders, [(1, 0xfebf0000, 4096), (4, 0x6000000000, 16384)]);
    }
    #[test]
    fn new_and_returning_decoder_geometry() {
        for model in [Model::E1000, Model::E1000e, Model::Transitional, Model::Modern] {
            assert!(!model.valid(model.blank()));
            for slot in 3..32 {
                let base = 0x40000000 + slot * STRIDE;
                let mut bars = model.at(base);
                assert!(model.valid(bars));
                for i in 0..6 {
                    if model.masks()[i] != !0 {
                        bars[i] ^= 2;
                        assert!(!model.valid(bars));
                        bars[i] ^= 2;
                    }
                }
            }
        }
        assert!(Model::E1000e.valid([0xfeb60000,0xfeb80000,0xc001,0xfebf0000,0,0]));
        assert!(!Model::E1000e.valid([0xfeb60000,0xfeb60000,0xc001,0xfebf0000,0,0]));
        assert!(!Model::E1000e.valid([0xfeb60000,0xfeb80000,0xc001,0xfeb74000,0,0]));
        assert!(!Model::Modern.valid([0,0xfebf0000,0,0,0xffffc00c,0xffffffff]));
        assert!(Model::Modern.valid([0,0xfebf0000,0,0,12,0x60]));
        assert_eq!(Model::identify(0x10d38086, 0x02000000, 0x8086), Some(Model::E1000e));
        assert_eq!(Model::identify(0x10d38086, 0x02000001, 0x8086), None);
    }
}
