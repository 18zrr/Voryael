//! Strict ACPI IVRS subset: the two descriptions of a single segment-zero
//! unit must describe the same requester set. Only direct root-bus Select
//! entries are supported. Reject aliases, reserved regions and interrupt
//! remapping topologies before touching any registers.
#[derive(Debug, PartialEq)]
pub(crate) struct Description {
    pub base: u64,
    pub device: u8,
    pub capability: u8,
    pub features: u64,
    endpoints: [u64; 4],
}

impl Description {
    pub fn covers(&self, bus: u8, slot: u8, function: u8) -> bool {
        if bus != 0 || slot >= 32 || function >= 8 { return false; }
        let n = 8 * slot as usize + function as usize;
        self.endpoints[n / 64] & (1 << (n % 64)) != 0
    }
}

fn word(data: &[u8], offset: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(offset..offset + 2)?.try_into().ok()?) as usize)
}

pub(crate) fn unit(table: &[u8]) -> Option<Description> {
    // Checksums are verified in the ACPI reader. Require EFR support and
    // widths compatible with the 4-level guest DMA tables.
    let info = u32::from_le_bytes(table.get(36..40)?.try_into().ok()?);
    if info & 1 == 0 || (info >> 8) & 127 != 52 || (info >> 15) & 127 < 48 {
        return None;
    }
    let blocks = table.get(48..)?;
    let len = word(blocks, 2)?;
    let legacy = blocks.get(..len)?;
    let extended = blocks.get(len..)?;
    if legacy.len() < 28 || legacy[0] != 0x10 || extended.len() != len + 16
        || extended[0] != 0x11 || word(extended, 2)? != extended.len()
        || legacy[4..20] != extended[4..20] || legacy[24..] != extended[40..]
        || word(extended, 16)? != 0 || extended[20] & 1 != 0 {
        return None;
    }
    let device = u8::try_from(word(extended, 4)?).ok()?;
    let capability = u8::try_from(word(extended, 6)?).ok()?;
    let base = u64::from_le_bytes(extended[8..16].try_into().ok()?);
    let features = u64::from_le_bytes(extended[24..32].try_into().ok()?);
    if !(0x40..=0xe8).contains(&capability) || capability & 3 != 0
        || base == 0 || base & 0x3fff != 0 || base >= 1 << 52
        || features & (1 << 6) == 0 || (features >> 10) & 3 == 3 {
        return None;
    }
    let mut endpoints = [0u64; 4];
    let mut entries = extended[40..].chunks_exact(4);
    for row in &mut entries {
        if row[0] != 2 || row[2..] != [0, 0] { return None; }
        let n = row[1] as usize;
        let bit = 1 << (n % 64);
        if endpoints[n / 64] & bit != 0 { return None; }
        endpoints[n / 64] |= bit;
    }
    let result = Description { device, capability, base, features, endpoints };
    (entries.remainder().is_empty() && result.covers(0, device >> 3, device & 7)).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_units_cover_only_named_root_functions() {
        let mut table = [0u8; 128];
        table[36..40].copy_from_slice(&0x203441u32.to_le_bytes());
        for (start, tag, len) in [(48, 0x10, 32u8), (80, 0x11, 48)] {
            table[start..start + 8].copy_from_slice(&[tag, 0, len, 0, 16, 0, 64, 0]);
            table[start + 8..start + 16].copy_from_slice(&0xfed80000u64.to_le_bytes());
            let end = start + len as usize;
            table[end - 8..end].copy_from_slice(&[2, 16, 0, 0, 2, 255, 0, 0]);
        }
        table[104..112].copy_from_slice(&0x28d1u64.to_le_bytes());
        let d = unit(&table).unwrap();
        assert_eq!((d.base, d.device, d.capability), (0xfed80000, 16, 64));
        assert!(d.covers(0, 31, 7) && !d.covers(1, 31, 7) && !d.covers(0, 2, 1));
        for n in 0..table.len() { assert_eq!(unit(&table[..n]), None); }
        for (offset, value) in [(36, 0), (50, 0), (80, 0x20), (82, 47), (84, 18),
                                (100, 1), (104, 0), (121, 17), (124, 0x42)] {
            let mut bad = table;
            bad[offset] = value;
            assert_eq!(unit(&bad), None);
        }
        for (offset, value) in [(4, 17), (6, 65), (8, 1), (16, 1)] {
            let mut bad = table;
            for start in [48, 80] { bad[start + offset] = value; }
            assert_eq!(unit(&bad), None);
        }
        for (offset, value) in [(0, 1), (1, 16), (2, 1), (3, 1)] {
            let mut bad = table;
            for start in [76, 124] { bad[start + offset] = value; }
            assert_eq!(unit(&bad), None);
        }
    }
}
