//! UHCI addresses are 32-bit bus addresses, including the frame list.
//! Keep the complete hardware layout in a single pair of dedicated pages.
pub(crate) const MAX_DEVICES: usize = 4;
pub(crate) const MAX_DATA: usize = 256;
pub(crate) const MAX_TDS: usize = 40;
pub(crate) const HID_DEPTH: usize = 16;
const HID_SLOTS: usize = MAX_DEVICES * HID_DEPTH;
pub(crate) const BYTES: usize = 8192;
pub(crate) const CONTROL: usize = 4096;
const INTERRUPTS: usize = CONTROL + 16;
const DESCRIPTORS: usize = INTERRUPTS + MAX_DEVICES * 16;
const REPORTS: usize = (DESCRIPTORS + (MAX_TDS + HID_SLOTS) * 16).next_multiple_of(64);
pub(crate) const SETUP: usize = REPORTS + HID_SLOTS * 16;
pub(crate) const STATUS: usize = SETUP + 64;
pub(crate) const DATA: usize = STATUS + 64;
const _: () = assert!(DATA + MAX_DATA <= BYTES && MAX_DATA.div_ceil(8) + 2 <= MAX_TDS);

pub(crate) fn head(i: usize) -> usize {
    assert!(i < MAX_DEVICES);
    INTERRUPTS + i * 16
}

pub(crate) fn report(i: usize, n: usize) -> usize {
    assert!(i < MAX_DEVICES && n < HID_DEPTH);
    REPORTS + (i * HID_DEPTH + n) * 16
}

pub(crate) fn transfer(i: usize) -> usize {
    assert!(i < MAX_TDS);
    DESCRIPTORS + i * 16
}

pub(crate) fn interrupt(i: usize, n: usize) -> usize {
    assert!(i < MAX_DEVICES && n < HID_DEPTH);
    DESCRIPTORS + (MAX_TDS + i * HID_DEPTH + n) * 16
}

pub(crate) struct Schedule(u32);

impl Schedule {
    pub(crate) fn new(base: u64) -> Option<Self> {
        let b = u32::try_from(base).ok()?;
        b.checked_add((BYTES - 1) as u32)?;
        (b != 0 && b & 4095 == 0).then_some(Self(b))
    }

    pub(crate) fn address(&self, offset: usize) -> u32 {
        assert!(offset < BYTES);
        self.0 + offset as u32
    }
}

/// Require a firmware assignment, an I/O BAR and the UHCI 32-byte mask.
/// A function may implement only the bottom 16 bits of port space.
pub(crate) fn window(bar: u32, mask: u32) -> Option<u16> {
    if bar & 31 != 1 || !matches!(mask, 0xffff_ffe1 | 0x0000_ffe1) {
        return None;
    }
    let base = u16::try_from(bar & !31).ok()?;
    (base >= 0x1000 && !matches!(base, 0xae00 | 0xafe0)).then_some(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entire_schedule_must_fit_the_dma_mask() {
        for invalid in [0, 0x1001, 0xffff_f000, 0x1_0000_0000, u64::MAX] {
            assert!(Schedule::new(invalid).is_none());
        }
        let s = Schedule::new(0xffff_e000).unwrap();
        let mut last = s.address(CONTROL) + 16;
        for offset in (0..MAX_DEVICES)
            .map(head)
            .chain((0..MAX_TDS).map(transfer))
            .chain((0..MAX_DEVICES).flat_map(|i| (0..HID_DEPTH).map(move |n| interrupt(i, n))))
            .chain((0..MAX_DEVICES).flat_map(|i| (0..HID_DEPTH).map(move |n| report(i, n))))
            .chain([SETUP, STATUS, DATA])
        {
            let current = s.address(offset);
            assert!(current >= last && current & 15 == 0);
            last = current + 16;
        }
        assert_eq!(s.address(BYTES - 1), u32::MAX);
    }

    #[test]
    fn refuse_truncated_misaligned_or_aliased_register_windows() {
        for mask in [0x0000_ffe1, 0xffff_ffe1] {
            assert_eq!(window(0xc041, mask), Some(0xc040));
            for bar in [
                0,
                1,
                0x601,
                0xce1,
                0xae01,
                0xafe1,
                0x1_c001,
                0xc011,
                0xc000,
                u32::MAX,
            ] {
                assert_eq!(window(bar, mask), None);
            }
        }
        for mask in [0, 0xffff_ffc1, 0xffff_fff1, u32::MAX] {
            assert_eq!(window(0xc041, mask), None);
        }
    }
}
