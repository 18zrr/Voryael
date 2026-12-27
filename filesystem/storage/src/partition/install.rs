//! Pulsar's ext4 installation layout. All lengths are in 512-byte sectors.
//! Keep the BIOS boot area and receipts fixed; slide the FAT ESP and root
//! together. Only the two GPTs are buffered, even for the largest disk.
use super::{crc_update, quad, scan, word, BlockDevice, FsError, Vec};

const MIB: usize = 2048;
pub const TEMPLATE: usize = 192 * MIB;
// Keep every possible profile within the ext4 recovery and audit budget.
pub const MAX_SECTORS: usize = voryael_ext4::MAX_PROFILE_BLOCKS as usize * (4096 / 512);
const ESP: usize = 34 * MIB;
const BACKUP: usize = TEMPLATE - 33;

/// Partition-relative sectors checked by the offline installer. The same
/// ranges become the write allowlist until the new profile is cold-mounted.
pub struct ProfilePlan {
    start: usize,
    count: usize,
    ranges: Vec<core::ops::Range<usize>>,
}

/// A consumed blank check. Bound to a partition and used only on the same
/// exclusively held target; sector selection is never delegated to the UI.
pub struct CheckedProfile(ProfilePlan);

impl ProfilePlan {
    /// Number of sectors this check will actually read.
    pub fn work(&self) -> usize {
        self.ranges.iter().map(|r| r.len()).sum()
    }

    /// Check all ranges, including the end of partial groups, before writes.
    pub fn check<E>(
        self,
        mut blank: impl FnMut(usize, usize) -> Result<(), E>,
    ) -> Result<CheckedProfile, E> {
        for r in &self.ranges {
            blank(self.start + r.start, r.len())?;
        }
        Ok(CheckedProfile(self))
    }
}

impl CheckedProfile {
    /// Cross-check against the GPT read back from disk.
    pub fn partition(&self) -> (usize, usize) {
        (self.0.start, self.0.count)
    }

    pub(crate) fn permits(&self, first: usize, end: usize) -> bool {
        self.0
            .ranges
            .iter()
            .any(|r| r.start <= first && end <= r.end)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    sectors: usize,
    entries: [(usize, usize); 6],
}

impl Layout {
    pub fn new(sectors: usize, two_users: bool) -> Result<Self, FsError> {
        if !(TEMPLATE..=MAX_SECTORS).contains(&sectors) {
            return Err(FsError::InvalidBlockNumber);
        }
        // Keep all filesystems MiB-aligned, including on decimal-GB disks.
        // A disabled second slot stays blank at its original minimum size.
        let extra = (sectors - TEMPLATE) / MIB;
        let second = if two_users { extra / 2 } else { 0 };
        Self::with_second(sectors, 16 + second)
    }

    /// Constrained manual split. Never move the ESP, receipts or system root.
    pub fn with_second(sectors: usize, second_mib: usize) -> Result<Self, FsError> {
        if !(TEMPLATE..=MAX_SECTORS).contains(&sectors) {
            return Err(FsError::InvalidBlockNumber);
        }
        let extra = (sectors - TEMPLATE) / MIB;
        if !(16..=16 + extra).contains(&second_mib) {
            return Err(FsError::InvalidBlockNumber);
        }
        let split = (34 + extra - second_mib) * MIB;
        let esp = ESP + extra * MIB;
        Ok(Self {
            sectors,
            entries: [
                (34, 2014),
                (2048, 2048),
                (4096, split - 4096),
                (split, esp - split),
                (esp, 141 * MIB),
                (esp + 141 * MIB, 16 * MIB),
            ],
        })
    }

    pub fn partitions(&self) -> &[(usize, usize); 6] {
        &self.entries
    }

    pub fn profile(&self, slot: usize) -> Result<(usize, usize), FsError> {
        self.entries[2..4]
            .get(slot)
            .copied()
            .ok_or(FsError::InvalidPath)
    }

    /// The full policy also covers every free data sector. The short policy
    /// is for explicitly confirmed new media only.
    pub fn profile_plan(&self, slot: usize, full: bool) -> Result<ProfilePlan, FsError> {
        let (start, count) = self.profile(slot)?;
        let ranges = if full {
            vec![0..count]
        } else {
            voryael_ext4::mkfs::profile_areas(count)?
        };
        Ok(ProfilePlan {
            start,
            count,
            ranges,
        })
    }

    pub fn root(&self) -> (usize, usize) {
        self.entries[5]
    }

    /// Validate both complete GPT copies before granting partition-relative writes.
    /// Until the accounts file is open, either legal split has the same root.
    pub fn validate(dev: &mut impl BlockDevice, users: Option<bool>) -> Result<Self, FsError> {
        let expected = users
            .map(|dual| Self::new(dev.block_count(), dual))
            .transpose()?;
        Self::validate_plan(dev, expected)
    }

    /// Only the root mount may discover the split. Profile writes require
    /// the exact layout selected or bound to the account record.
    pub fn validate_plan(
        dev: &mut impl BlockDevice,
        expected: Option<Self>,
    ) -> Result<Self, FsError> {
        Self::new(dev.block_count(), false)?;
        let mut actual = [(0, 0); 6];
        scan(dev, 6, |number, entry, range| {
            // GPT GUID fields are little-endian for the first three components.
            let kind = match number {
                1 => 0x48616821_4964_6f6e_744e_656564454649u128, // BIOS boot
                2..=4 | 6 => 0xaf3dc60f_8384_7247_8e79_3d69d8477de4, // filesystem
                5 => 0x28732ac1_1ff8_d211_ba4b_00a0c93ec93b,     // ESP
                _ => return Err(FsError::InvalidBlockNumber),
            };
            if entry[..16] != kind.to_be_bytes() || quad(entry, 48) != 0 {
                return Err(FsError::InvalidMagicNumber);
            }
            actual[number - 1] = range;
            Ok(())
        })?;
        let mut sector = [0; 512];
        dev.read_block(0, &mut sector)?;
        if word(&sector, 458) as usize != dev.block_count() - 1 {
            return Err(FsError::InvalidMagicNumber);
        }
        dev.read_block(1, &mut sector)?;
        if quad(&sector, 72) != 2
            || word(&sector, 80) != 128
            || quad(&sector, 40) != 34
            || quad(&sector, 48) != (dev.block_count() - 34) as u64
        {
            return Err(FsError::InvalidMagicNumber);
        }
        let layout = Self::with_second(dev.block_count(), actual[3].1 / MIB)?;
        if actual != layout.entries || expected.is_some_and(|plan| plan != layout) {
            return Err(FsError::InvalidBlockNumber);
        }
        Ok(layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_media_limits_writes_to_checked_ranges() {
        for size in [
            TEMPLATE,
            605 * MIB,
            65537 * MIB,
            2_000_000_000_000 / 512,
            MAX_SECTORS,
        ] {
            let l = Layout::new(size, false).unwrap();
            for slot in 0..2 {
                let (base, count) = l.profile(slot).unwrap();
                let full = l.profile_plan(slot, true).unwrap();
                assert_eq!(full.work(), count);
                let plan = l.profile_plan(slot, false).unwrap();
                assert!(plan.work() <= 40 * MIB);
                let mut last = base;
                let checked = plan
                    .check(|at, n| {
                        assert!(at >= last && n > 0 && at + n <= base + count);
                        last = at + n;
                        Ok::<_, ()>(())
                    })
                    .unwrap();
                assert_eq!(last, base + count);
                assert!(checked.permits(0, 16 * MIB));
                assert!(!checked.permits(count, count + 1));
                if count > 64 * MIB {
                    assert!(!checked.permits(16 * MIB - 1, 16 * MIB + 1));
                    assert!(!checked.permits(32 * MIB, 32 * MIB + 1));
                }
                assert!(l
                    .profile_plan(slot, false)
                    .unwrap()
                    .check(|_, _| Err(()))
                    .is_err());
            }
        }
    }

    #[test]
    fn installed_capacity_is_bounded_aligned_and_reaches_the_last_whole_mib() {
        assert!(Layout::new(TEMPLATE - 1, false).is_err());
        assert!(Layout::new(MAX_SECTORS + 1, true).is_err());
        for sectors in [
            TEMPLATE,
            TEMPLATE + 1,
            1024 * MIB,
            5_000_000_000 / 512,
            5121 * MIB,
            16_000_000_000 / 512,
            16385 * MIB,
            50_000_000_000 / 512,
            64_000_000_000 / 512,
            256_000_000_000 / 512,
            512_000_000_000 / 512,
            1_000_000_000_000 / 512,
            2_000_000_000_000 / 512,
            MAX_SECTORS - 1,
            MAX_SECTORS,
        ] {
            for dual in [false, true] {
                let layout = Layout::new(sectors, dual).unwrap();
                let (a, first) = layout.profile(0).unwrap();
                let (b, second) = layout.profile(1).unwrap();
                assert_eq!(a + first, b);
                assert_eq!(b + second + 141 * MIB, layout.root().0);
                assert_eq!(layout.root().0 + layout.root().1 + MIB, sectors / MIB * MIB);
                assert_eq!(first % MIB + second % MIB, 0);
                assert!(first >= second && second >= 16 * MIB);
                if dual {
                    assert!(first - second <= MIB);
                } else {
                    assert_eq!(second, 16 * MIB);
                }
            }
        }
        let single = Layout::new(16384 * MIB, false).unwrap();
        assert_eq!(single.profile(0).unwrap(), (4096, 16208 * MIB));
        let dual = Layout::new(16384 * MIB, true).unwrap();
        assert_eq!(dual.profile(1).unwrap(), (8114 * MIB, 8112 * MIB));
        assert_eq!(MAX_SECTORS, 1usize << 32);
        let single = Layout::new(MAX_SECTORS, false).unwrap();
        assert_eq!(single.profile(0).unwrap(), (4096, 2_096_976 * MIB));
        let dual = Layout::new(MAX_SECTORS, true).unwrap();
        assert_eq!(dual.profile(1).unwrap(), (1_048_498 * MIB, 1_048_496 * MIB));
        let custom = Layout::with_second(1024 * MIB, 256).unwrap();
        assert_eq!(custom.profile(0).unwrap().1, 608 * MIB);
        assert_eq!(custom.root(), Layout::new(1024 * MIB, true).unwrap().root());
        assert!(Layout::with_second(1024 * MIB, 849).is_err());
        assert!(Layout::with_second(MAX_SECTORS, 15).is_err());
    }
}

struct Template<'a>(&'a [[u8; 512]]);
impl BlockDevice for Template<'_> {
    fn block_count(&self) -> usize {
        self.0.len()
    }
    fn read_block(&mut self, n: usize, out: &mut [u8; 512]) -> Result<(), FsError> {
        *out = *self.0.get(n).ok_or(FsError::InvalidBlockNumber)?;
        Ok(())
    }
    fn write_block(&mut self, _: usize, _: &[u8; 512]) -> Result<(), FsError> {
        Err(FsError::PermissionDenied)
    }
}

pub struct Payload<'a> {
    source: &'a [[u8; 512]],
    primary: Vec<[u8; 512]>,
    backup: Vec<[u8; 512]>,
    layout: Layout,
}

impl<'a> Payload<'a> {
    pub fn new(bytes: &'a [u8], layout: Layout) -> Result<Self, FsError> {
        let (source, tail) = bytes.as_chunks::<512>();
        if !tail.is_empty() || source.len() != TEMPLATE {
            return Err(FsError::InvalidBlockNumber);
        }
        Layout::validate(&mut Template(source), Some(false))?;
        if quad(&source[TEMPLATE - 1], 72) != BACKUP as u64
            || source[2048] != [0; 512]
            || source[4032] != [0; 512]
            || source[4096..ESP]
                .iter()
                .chain(&source[175 * MIB..BACKUP])
                .any(|s| *s != [0; 512])
        {
            return Err(FsError::InvalidMagicNumber);
        }
        let mut primary = source[..34].to_vec();
        let mut backup = source[BACKUP..].to_vec();
        let last = layout.sectors - 1;
        primary[0][458..462].copy_from_slice(&(last as u32).to_le_bytes());
        let table = primary[2..].as_flattened_mut();
        for (entry, (start, count)) in table.chunks_exact_mut(128).zip(layout.entries) {
            entry[32..40].copy_from_slice(&(start as u64).to_le_bytes());
            entry[40..48].copy_from_slice(&((start + count - 1) as u64).to_le_bytes());
        }
        let crc = !crc_update(!0, table);
        backup[..32].copy_from_slice(&primary[2..]);
        for (h, here, peer, entries) in [
            (&mut primary[1], 1, last, 2),
            (&mut backup[32], last, 1, last - 32),
        ] {
            for (off, value) in [(24, here), (32, peer), (48, last - 33), (72, entries)] {
                h[off..off + 8].copy_from_slice(&(value as u64).to_le_bytes());
            }
            h[88..92].copy_from_slice(&crc.to_le_bytes());
            h[16..20].fill(0);
            let checksum = !crc_update(!0, &h[..92]);
            h[16..20].copy_from_slice(&checksum.to_le_bytes());
        }
        Ok(Self {
            source,
            primary,
            backup,
            layout,
        })
    }

    /// Convert a byte offset inside the template ESP to a partition offset.
    pub fn esp_offset(&self, byte: usize) -> Option<usize> {
        byte.checked_sub(ESP * 512)
            .filter(|&n| n < self.layout.entries[4].1 * 512)
    }

    /// Relocated image without the two empty profile slots. Profiles use
    /// separate checks; the gap before the backup GPT is also checked.
    pub fn runs(&self) -> [(usize, &[[u8; 512]]); 4] {
        [
            (0, &self.primary),
            (34, &self.source[34..2 * MIB]),
            (self.layout.entries[4].0, &self.source[ESP..BACKUP]),
            (self.layout.sectors - 33, &self.backup),
        ]
    }

    /// Complete template mapping for callers inspecting the empty slots too.
    pub fn sectors(&self) -> impl Iterator<Item = (usize, &[u8; 512])> {
        let esp = self.layout.entries[4].0;
        self.primary
            .iter()
            .enumerate()
            .chain((34..ESP).zip(&self.source[34..ESP]))
            .chain((esp..).zip(&self.source[ESP..BACKUP]))
            .chain((self.layout.sectors - 33..).zip(&self.backup))
    }
}
