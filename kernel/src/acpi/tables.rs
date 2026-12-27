//! Firmware data is bounded independently of the addressable direct map.
//! Keep the parser free of physical dereferences so hostile input can be
//! exercised by the host tests.
use alloc::vec::Vec;
use core::ops::Range;

const HEADER: usize = 36;
const MAX_TABLE: usize = 1 << 20;
const LIMIT: u64 = 1 << 32;

pub(super) struct Regions(Vec<Range<u64>>);

impl Regions {
    /// Accept sorted, non-overlapping Limine memory descriptors. A narrow
    /// exception for legacy reserved RAM is needed for SeaBIOS ACPI tables
    /// and for SMBIOS on both SeaBIOS and OVMF. A reserved PCI hole by
    /// itself conveys no permission to read device registers as table data.
    pub(super) fn parse(entries: impl Iterator<Item = Option<(u64, u64, u64)>>) -> Option<Self> {
        let mut regions = Vec::new();
        let mut previous = 0;
        let mut ram = false;
        for (i, entry) in entries.enumerate() {
            if i >= 65536 { return None; }
            let (base, size, kind) = entry?;
            let end = base.checked_add(size)?;
            if size == 0 || base < previous { return None; }
            let bios = (base >= 0x80000 && end <= 0xa0000)
                || (base >= 0xe0000 && end <= 0x100000);
            let adjacent = ram && base == previous && base >= 0x100000
                && end <= 0xf000_0000 && size <= 16 << 20;
            if end <= LIMIT && (matches!(kind, 2 | 3) || kind == 1 && (bios || adjacent)) {
                regions.try_reserve(1).ok()?;
                regions.push(base..end);
            }
            ram = matches!(kind, 0 | 2 | 3 | 5 | 6);
            previous = end;
        }
        (!regions.is_empty()).then_some(Self(regions))
    }

    /// PVH v1 and Multiboot2 supply E820 types, not Limine types.
    pub(super) fn e820(bytes: &[u8], stride: usize) -> Option<Self> {
        if !(24..=4096).contains(&stride) || !bytes.len().is_multiple_of(stride) { return None; }
        Self::parse(bytes.chunks_exact(stride).map(|e| {
            let kind = match word(e, 16)? {
                1 => 0, 2 => 1, 3 => 2, 4 => 3, _ => 4,
            };
            Some((quad(e, 0)?, quad(e, 8)?, kind))
        }))
    }

    /// The complete input, including a variable-length body, must lie
    /// inside one descriptor. Never cross into a different memory type.
    pub(super) fn allows(&self, base: u64, len: usize) -> bool {
        if base < 4096 || len == 0 || len > MAX_TABLE { return false; }
        let i = self.0.partition_point(|r| r.end <= base);
        self.0.get(i).is_some_and(|r| r.start <= base && r.end - base >= len as u64)
    }

    pub(super) fn spans(&self) -> impl Iterator<Item = &Range<u64>> { self.0.iter() }
}

pub(super) fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..)?.get(..4)?.try_into().ok()?))
}

pub(super) fn quad(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..)?.get(..8)?.try_into().ok()?))
}

pub(super) fn checksum(bytes: &[u8]) -> bool {
    bytes.iter().fold(0u8, |sum, &b| sum.wrapping_add(b)) == 0
}

#[derive(Debug, PartialEq)]
pub(super) struct Root {
    pub(super) revision: u8,
    address: u64,
    width: usize,
}

impl Root {
    pub(super) fn parse(data: &[u8]) -> Option<Self> {
        let first = data.get(..20)?;
        if !first.starts_with(b"RSD PTR ") || !checksum(first) { return None; }
        let revision = first[15];
        let mut address = word(first, 16)? as u64;
        let mut width = 4;
        if revision == 2 {
            if word(data, 20)? != 36 || !checksum(data.get(..36)?) { return None; }
            let extended = quad(data, 24)?;
            if extended != 0 {
                address = extended;
                width = 8;
            }
        } else if revision != 0 {
            return None;
        }
        (address != 0).then_some(Self { revision, address, width })
    }

    pub(super) fn directory<'a>(&self, read: impl Fn(u64, usize) -> Option<&'a [u8]>)
        -> Option<Directory<'a>>
    {
        let name = if self.width == 8 { b"XSDT" } else { b"RSDT" };
        let items = table(self.address, name, &read)?.get(HEADER..)?;
        if items.is_empty() || !items.len().is_multiple_of(self.width)
            || items.len() / self.width > 256 { return None; }
        Some(Directory { items, width: self.width })
    }
}

pub(super) fn table<'a>(address: u64, name: &[u8; 4],
    read: impl Fn(u64, usize) -> Option<&'a [u8]>) -> Option<&'a [u8]>
{
    let header = read(address, HEADER)?;
    if !header.starts_with(name) { return None; }
    let len = word(header, 4)? as usize;
    if !(HEADER..=MAX_TABLE).contains(&len) { return None; }
    let data = read(address, len)?;
    (data.len() == len && data.starts_with(header) && checksum(data)).then_some(data)
}

pub(super) struct Directory<'a> {
    items: &'a [u8],
    width: usize,
}

impl<'a> Directory<'a> {
    fn addresses(&self) -> impl Iterator<Item = u64> + '_ {
        self.items.chunks_exact(self.width).map(|item| {
            // Width and the complete extent of each element are checked
            // before constructing Directory.
            if self.width == 8 { quad(item, 0).unwrap() } else { word(item, 0).unwrap() as u64 }
        })
    }

    /// All secondary definitions participate in the namespace. Never
    /// accept a partial set when the next block is malformed or ambiguous.
    pub(super) fn extensions(&self, read: impl Fn(u64, usize) -> Option<&'a [u8]>,
        mut load: impl FnMut(&'a [u8]) -> Option<()>) -> Option<()>
    {
        let mut addresses = [0; 16];
        let mut count = 0;
        for p in self.addresses() {
            let header = read(p, HEADER)?;
            if !header.starts_with(b"SSDT") { continue; }
            if count == addresses.len() || addresses[..count].contains(&p) { return None; }
            addresses[count] = p;
            count += 1;
            let body = table(p, b"SSDT", &read)?.get(HEADER..)?;
            load(body)?;
        }
        Some(())
    }

    /// Each supported controller table is a singleton. Check candidate
    /// headers first, so repeated addresses cannot amplify checksum work.
    pub(super) fn find(&self, name: &[u8; 4], read: impl Fn(u64, usize) -> Option<&'a [u8]>)
        -> Option<&'a [u8]>
    {
        let mut candidate = None;
        for p in self.addresses() {
            if read(p, HEADER).is_some_and(|h| h.starts_with(name)) && candidate.replace(p).is_some() {
                return None;
            }
        }
        table(candidate?, name, read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firmware_memory_rejects_addressable_holes_devices_and_live_owners() {
        let map = [
            (0x1000, 0x9e000, 0), (0xf0000, 0x10000, 1),
            (0x100000, 0x200000, 6), (0x300000, 0x1000, 5),
            (0x301000, 0x20000, 1), (0x323000, 0x1000, 2), (0x324000, 0x1000, 3),
            (0x326000, 0x1000, 4), (0x327000, 0x1000, 7), (0xe0000000, 0x10000000, 1),
            (0xfed00000, 0x1000, 1), (1 << 32, 0x1000, 2),
        ];
        let regions = Regions::parse(map.into_iter().map(Some)).unwrap();
        assert_eq!(regions.spans().count(), 4);
        for p in [0xf0000, 0xffff0, 0x301000, 0x320ff0, 0x323000, 0x324000] {
            assert!(regions.allows(p, 16));
        }
        for p in [0, 0x1000, 0xaffff, 0xffff1, 0x100000, 0x300000, 0x320ff1, 0x323ff1,
                  0x326000, 0x327000, 0xe0000000, 0xfed00000, 1 << 32, u64::MAX] {
            assert!(!regions.allows(p, 16));
        }
        assert!(!regions.allows(0xf0000, 0) && !regions.allows(0xf0000, usize::MAX));
        for entry in [None, Some((4, 1, 2)), Some((1 << 34, 0, 1)), Some((u64::MAX, 1, 2))] {
            assert!(Regions::parse(map.into_iter().map(Some).chain([entry])).is_none());
        }
        let mut map = [0; 48];
        map[8..16].copy_from_slice(&0x100000u64.to_le_bytes());
        map[16] = 1;
        map[24..32].copy_from_slice(&0x100000u64.to_le_bytes());
        map[32..40].copy_from_slice(&0x1000u64.to_le_bytes());
        map[40] = 2;
        assert!(Regions::e820(&map, 24).unwrap().allows(0x100000, 36));
        for n in [0, 16, 23, 25, usize::MAX] { assert!(Regions::e820(&map, n).is_none()); }
    }

    fn fix(bytes: &mut [u8], field: usize) {
        bytes[field] = 0;
        bytes[field] = bytes.iter().fold(0u8, |s, &b| s.wrapping_sub(b));
    }

    #[test]
    fn both_rsdp_checksums_and_exact_root_entries_are_required() {
        let mut data = [0u8; 36];
        data[..8].copy_from_slice(b"RSD PTR ");
        data[15] = 2;
        data[16..20].copy_from_slice(&0x2000u32.to_le_bytes());
        data[20] = 36;
        data[24..32].copy_from_slice(&0x3000u64.to_le_bytes());
        fix(&mut data[..20], 8);
        fix(&mut data, 32);
        let root = Root::parse(&data).unwrap();
        for n in 0..data.len() { assert!(Root::parse(&data[..n]).is_none()); }
        for i in [8, 24, 32] {
            data[i] ^= 1;
            assert!(Root::parse(&data).is_none());
            data[i] ^= 1;
        }
        let mut bytes = [0u8; 52];
        bytes[..4].copy_from_slice(b"XSDT");
        bytes[36..44].copy_from_slice(&0x4000u64.to_le_bytes());
        bytes[44..52].copy_from_slice(&0x4000u64.to_le_bytes());
        let mut fadt = [0u8; HEADER];
        fadt[..4].copy_from_slice(b"FACP");
        fadt[4] = HEADER as u8;
        fix(&mut fadt, 9);
        for n in [36, 37, 43, 44, 52] {
            bytes[4] = n as u8;
            fix(&mut bytes[..n], 9);
            let read = |p, len| match p {
                0x3000 => bytes.get(..len),
                0x4000 => fadt.get(..len),
                _ => None,
            };
            let dir = root.directory(read);
            assert_eq!(dir.is_some(), matches!(n, 44 | 52));
            assert_eq!(dir.as_ref().and_then(|d| d.find(b"FACP", read)).is_some(), n == 44);
            if let Some(d) = dir {
                let mut ssdt = fadt;
                ssdt[..4].copy_from_slice(b"SSDT");
                fix(&mut ssdt, 9);
                let mut count = 0;
                let ok = d.extensions(|_, len| ssdt.get(..len), |_| { count += 1; Some(()) });
                assert_eq!(ok.is_some(), n == 44);
                assert_eq!(count, 1);
                ssdt[9] ^= 1;
                assert!(d.extensions(|_, len| ssdt.get(..len), |_| unreachable!()).is_none());
            }
        }
        bytes[9] ^= 1;
        assert!(root.directory(|_, n| bytes.get(..n)).is_none());
        assert!(table(0x4000, b"APIC", |_, n| fadt.get(..n)).is_none());
        data[15] = 0;
        fix(&mut data[..20], 8);
        assert_eq!(Root::parse(&data[..20]).unwrap().address, 0x2000);
    }
}
