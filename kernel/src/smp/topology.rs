//! Decode CPUID on the owning processor. The APIC ID used for routing
//! comes from the local controller; CPUID supplies only grouping hints.
use crate::scheduler::Topology;

pub(super) const INTEL: (u32, u32, u32) = (0x756e6547, 0x49656e69, 0x6c65746e);
const AMD: (u32, u32, u32) = (0x68747541, 0x69746e65, 0x444d4163);

#[derive(Clone, Copy, Debug)]
pub(crate) struct Description {
    pub(crate) groups: Topology,
    pub(crate) logical: u32,
    pub(crate) threads: u32,
    pub(crate) source: u32,
}

impl Description {
    pub(crate) const fn unknown(id: u32) -> Self {
        Self { groups: Topology { core: id, package: 0, kind: 0 }, logical: 1, threads: 1, source: 0 }
    }

    fn new(id: u32, source: u32, smt: u32, package: u32, threads: u32, logical: u32) -> Option<Self> {
        if smt > package || package > 31 || threads == 0 || logical < threads
            || threads > 1 << smt || logical > 1 << package
        {
            return None;
        }
        Some(Self { groups: Topology { core: id >> smt, package: id >> package, kind: 0 },
                    threads, logical, source })
    }
}

type Read<'a> = &'a mut dyn FnMut(u32, u32) -> [u32; 4];

/// A leaf with just SMT, a changing ID, missing terminator, shrinking
/// count or invalid width must not hide a valid lower-priority source.
fn structured(id: u32, leaf: u32, read: Read<'_>) -> Option<Description> {
    let (mut smt, mut threads, mut shift, mut count) = (0, 0, 0, 0);
    let mut seen = 0u32;
    for level in 0..8 {
        let [a, b, c, apic] = read(leaf, level);
        let n = b & 0xffff;
        let ty = (c >> 8) & 255;
        if n == 0 {
            if ty != 0 || seen & 6 != 6 { return None; }
            return Description::new(id, leaf, smt, shift, threads, count);
        }
        if apic != id || c & 255 != level || !(1..=6).contains(&ty)
            || seen & (1 << ty) != 0 || (level == 0) != (ty == 1)
            || level == 1 && ty != 2 || a > 31 || a < shift || n < count || n > 1 << a
        {
            return None;
        }
        seen |= 1 << ty;
        if ty == 1 { (smt, threads) = (a, n); }
        (shift, count) = (a, n);
    }
    None
}

fn width(n: u32) -> u32 { u32::BITS - n.saturating_sub(1).leading_zeros() }

fn legacy(id: u32, maximum: u32, vendor: (u32, u32, u32), read: Read<'_>) -> Option<Description> {
    let [signature, b, _, d] = read(1, 0);
    if vendor == AMD && read(0x80000000, 0)[0] >= 0x80000008 {
        let features = read(0x80000008, 0)[2];
        let count = (features & 255) + 1;
        let mut package = (features >> 12) & 15;
        if package == 0 { package = width(count); }
        let family = (signature >> 8) & 15;
        if family == 15 && ((signature >> 20) & 255) + family >= 0x17 {
            // Fam 17h and later: 80000008H.NC counts logical processors.
            // 8000001EH.EBX[15:8] is threads per core minus one.
            if read(0x80000000, 0)[0] < 0x8000001e || read(0x80000001, 0)[2] & (1 << 22) == 0 {
                return None;
            }
            let [apic, core, _, _] = read(0x8000001e, 0);
            let threads = ((core >> 8) & 255) + 1;
            if apic != id || count % threads != 0 { return None; }
            return Description::new(id, 0x8000001e, width(threads), package, threads, count);
        }
        if b >> 24 == id {
            return Description::new(id, 0x80000008, 0, package, 1, count);
        }
    }
    if vendor == INTEL && maximum >= 4 && b >> 24 == id && d & (1 << 28) != 0 {
        let cache = read(4, 0)[0];
        let cores = (cache >> 26) + 1;
        let logical = (b >> 16) & 255;
        if cache & 31 == 0 || logical == 0 || logical % cores != 0 { return None; }
        let threads = logical / cores;
        return Description::new(id, 4, width(threads), width(logical), threads, logical);
    }
    None
}

fn decode(id: u32, read: Read<'_>) -> Description {
    let [maximum, b, c, d] = read(0, 0);
    let vendor = (b, d, c);
    if maximum == 0 || maximum >= 0x40000000 { return Description::unknown(id); }
    let mut info = [0x1f, 0xb].into_iter().filter(|&leaf| leaf <= maximum)
        .find_map(|leaf| structured(id, leaf, read))
        .or_else(|| legacy(id, maximum, vendor, read))
        .unwrap_or(Description::unknown(id));
    if vendor == INTEL && maximum >= 0x1a && read(7, 0)[3] & (1 << 15) != 0 {
        if let kind @ (0x20 | 0x40) = (read(0x1a, 0)[0] >> 24) as u8 {
            info.groups.kind = kind;
        }
    }
    info
}

pub(crate) fn local(id: u32) -> Description {
    decode(id, &mut |leaf, sub| {
        let r = core::arch::x86_64::__cpuid_count(leaf, sub);
        [r.eax, r.ebx, r.ecx, r.edx]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_levels_validate_ids_widths_and_precedence() {
        let id = 0x45;
        let query = |bad: Option<[u32; 4]>| decode(id, &mut |leaf, sub| match (leaf, sub) {
            (0, _) => [0x1f, INTEL.0, INTEL.2, INTEL.1],
            (7, _) => [0, 0, 0, 1 << 15],
            (0x1a, _) => [0x20000000, 0, 0, 0],
            (0x1f | 0xb, 0) => [1, 2, 0x100, id],
            (0x1f | 0xb, 1) => [3, 6, 0x201, id],
            (0x1f, 2) => bad.unwrap_or([5, 24, 0x502, id]),
            _ => [0; 4],
        });
        let t = query(None);
        assert_eq!((t.source, t.logical, t.threads), (0x1f, 24, 2));
        assert_eq!((t.groups.core, t.groups.package, t.groups.kind), (34, 2, 0x20));
        for data in [[5, 24, 0x502, 0], [5, 33, 0x502, id], [2, 4, 0x502, id],
                     [32, 24, 0x502, id], [5, 4, 0x502, id], [5, 24, 0x102, id],
                     [5, 24, 0x503, id], [5, 24, 0, id], [0, 0, 0x502, id]] {
            let t = query(Some(data));
            assert_eq!((t.source, t.groups.package, t.logical), (0xb, 8, 6));
        }
    }

    #[test]
    fn amd_extended_threads_and_legacy_cache_fallback() {
        let amd = |id, cap| decode(id, &mut |leaf, _| match leaf {
            0 => [0xd, AMD.0, AMD.2, AMD.1],
            1 => [0x00800f00, 0, 0, 0],
            0x80000000 => [0x8000001e, 0, 0, 0],
            0x80000008 => [0, 0, 0x400b, 0],
            0x80000001 => [0, 0, cap, 0],
            0x8000001e => [0x13, 0x101, 0, 0],
            _ => [0; 4],
        });
        let t = amd(0x13, 1 << 22);
        assert_eq!((t.source, t.logical, t.threads), (0x8000001e, 12, 2));
        assert_eq!((t.groups.package, t.groups.core), (1, 9));
        assert_eq!(amd(0x12, 1 << 22).source, 0);
        assert_eq!(amd(0x13, 0).source, 0);
        let old = decode(10, &mut |leaf, _| match leaf {
            0 => [4, INTEL.0, INTEL.2, INTEL.1],
            1 => [0, 0x0a080000, 0, 1 << 28],
            4 => [(3 << 26) | 1, 0, 0, 0],
            _ => panic!("read past maximum"),
        });
        assert_eq!((old.source, old.threads, old.groups.package, old.groups.core), (4, 2, 1, 5));
    }
}
