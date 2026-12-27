//! Physical MMIO ownership. Reserve the complete decoder even when the
//! driver needs only its first page. Published virtual addresses never move.
use alloc::vec::Vec;

const PAGE: usize = 4096;
const WINDOW: usize = 1 << 30;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Owner {
    Hpet,
    IoApic,
    Iommu,
    IntelDisplay,
    Bar(u16, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Claim {
    owner: Owner,
    first: u64,
    end: u64,
    pub(crate) offset: usize,
    pub(crate) len: usize,
}

impl Claim {
    pub(crate) fn new(owner: Owner, base: u64, size: u64, limit: usize, bits: u32)
        -> Result<Self, &'static str>
    {
        let end = base.checked_add(size).ok_or("MMIO overflow")?;
        let len = limit.min(size as usize);
        if !(32..=52).contains(&bits) || base == 0 || end > 1u64 << bits || len == 0
            || (base | size | len as u64) & (PAGE as u64 - 1) != 0
        {
            return Err("invalid MMIO extent");
        }
        Ok(Self { owner, first: base, end, len, offset: 0 })
    }

    /// Only reserved entries and holes can contain MMIO. Never alias RAM,
    /// the boot image, framebuffer, boot services or ACPI tables as registers.
    pub(crate) fn permits(self, start: u64, length: u64, kind: u64) -> bool {
        start.checked_add(length).is_some_and(|end|
            length == 0 || kind == 1 || start >= self.end || end <= self.first)
    }
}

pub(crate) struct Claims {
    ranges: Vec<Claim>,
    used: usize,
}

impl Claims {
    pub(crate) const fn new() -> Self {
        Self { ranges: Vec::new(), used: 0 }
    }

    pub(crate) fn find(&self, owner: Owner, base: u64) -> Option<Claim> {
        let i = self.ranges.binary_search_by_key(&base, |c| c.first).ok()?;
        let old = self.ranges[i];
        (old.owner == owner).then_some(old)
    }

    /// Validate the complete physical decoder even if its registers will
    /// never be mapped. Some Ethernet cards enable multiple BARs together.
    pub(crate) fn check(&self, c: Claim) -> Result<Option<Claim>, &'static str> {
        let index = self.ranges.partition_point(|old| old.end <= c.first);
        if let Some(old) = self.ranges.get(index).filter(|old| old.first < c.end) {
            if old.owner == c.owner && old.first == c.first && old.end == c.end {
                return Ok(Some(*old));
            }
            return Err("overlapping MMIO aperture");
        }
        if matches!(c.owner, Owner::Bar(..)) && self.ranges.iter().any(|old| old.owner == c.owner) {
            return Err("BAR moved while assigned");
        }
        Ok(None)
    }

    /// Reserve all metadata, then ask the page-table owner to prepare the
    /// mapping. A failed operation consumes neither address space nor a claim.
    pub(crate) fn install(&mut self, mut c: Claim, map: impl FnOnce(usize, usize) -> Result<(), &'static str>)
        -> Result<usize, &'static str>
    {
        if let Some(old) = self.check(c)? {
            return if c.len <= old.len { Ok(old.offset) } else { Err("cannot grow live MMIO mapping") };
        }
        if c.len > WINDOW - self.used { return Err("MMIO window exhausted"); }
        self.ranges.try_reserve(1).map_err(|_| "no MMIO metadata")?;
        c.offset = self.used;
        map(self.used, c.len)?;
        let index = self.ranges.partition_point(|old| old.end <= c.first);
        self.ranges.insert(index, c);
        self.used += c.len;
        Ok(c.offset)
    }

    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.ranges.len(), self.used / PAGE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decoder_extent_excludes_ram_and_guards_prefixes() {
        let owner = Owner::Bar(24, 0);
        let c = Claim::new(owner, 0xc0000000, 0x400000, PAGE, 36).unwrap();
        assert!(c.permits(0, 0xc0000000, 0) && c.permits(0xc0400000, 1, 0));
        assert!(c.permits(0xc0000000, 0x400000, 1));
        for kind in [0, 2, 3, 4, 5, 6, 7, 8, u64::MAX] {
            assert!(!c.permits(0xbfffffff, 2, kind));
            assert!(!c.permits(0xc03fffff, 4, kind));
        }
        assert!(!c.permits(u64::MAX, 1, 1));
        for (address, size, limit, bits) in [
            (0, 4096, PAGE, 36), (4097, 4096, PAGE, 36), (4096, 4095, PAGE, 36),
            (4096, 4096, 0, 36), (4096, 4096, 2048, 36), (4096, 4096, PAGE, 64),
            (1 << 36, 4096, PAGE, 36), (u64::MAX - 4095, 4096, PAGE, 52),
        ] {
            assert!(Claim::new(owner, address, size, limit, bits).is_err());
        }
        let mut m = Claims::new();
        assert_eq!(m.install(c, |_, _| Err("no table")), Err("no table"));
        assert_eq!(m.counts(), (0, 0));
        assert_eq!(m.install(c, |_, _| Ok(())), Ok(0));
        assert_eq!(m.install(c, |_, _| unreachable!()), Ok(0));
        assert_eq!(m.find(owner, 0xc0000000), Some(c));
        let full = Claim::new(owner, 0xc0000000, 0x400000, 0x400000, 36).unwrap();
        assert_eq!(m.check(full), Ok(Some(c)));
        for other in [
            Claim::new(Owner::Hpet, 0xc0200000, 4096, PAGE, 36),
            Claim::new(Owner::IoApic, 0xbffff000, 8192, 8192, 36),
            Claim::new(Owner::Bar(25, 0), 0xc0000000, 0x400000, PAGE, 36),
            Claim::new(owner, 0xd0000000, 0x400000, PAGE, 36),
            Claim::new(owner, 0xc0000000, 0x400000, 2 * PAGE, 36),
        ] {
            assert!(m.install(other.unwrap(), |_, _| unreachable!()).is_err());
        }
        assert_eq!(m.counts(), (1, 1));
    }

    #[test]
    fn virtual_window_is_bounded_and_independent_of_physical_order() {
        let mut m = Claims::new();
        let half = WINDOW / 2;
        for i in [3, 1, 2] {
            let c = Claim::new(Owner::Bar(i, 0), i as u64 * half as u64, half as u64, half, 36).unwrap();
            let result = m.install(c, |_, _| Ok(()));
            if i == 2 { assert_eq!(result, Err("MMIO window exhausted")); }
            else { assert_eq!(result.unwrap(), if i == 3 { 0 } else { half }); }
        }
        assert_eq!(m.counts(), (2, WINDOW / PAGE));
    }
}
