//! Recognize QEMU's PIIX4 root-bus PCI hotplug protocol. Only hand fixed
//! ports to the driver when all descriptions agree, including the GPE,
//! field layout, bus selector, notification bitmap and slot eject methods.
use super::{Cursor, Namespace, Object, Path, Seg};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Hotplug {
    pub(crate) slots: u32,
    /// Half-open, non-prefetchable 32-bit root bridge memory window.
    pub(crate) first: u32,
    pub(crate) end: u32,
}

fn word(data: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(off..off + 4)?.try_into().ok()?))
}

/// ACPI 6.5 §6.4.3.5. Accept one unambiguous DWordMemory window with
/// fixed bounds, no translation, positive decode and read/write access.
fn root_window(data: &[u8]) -> Option<(u32, u32)> {
    let mut body = Cursor(data);
    let mut memory = None;
    let mut bus = false;
    while let Some(op) = body.peek() {
        body.byte()?;
        if op == 0x79 {
            let sum = body.byte()?;
            if !bus || !body.0.is_empty()
                || sum != 0 && data.iter().fold(0u8, |n, b| n.wrapping_add(*b)) != 0
            {
                return None;
            }
            return memory;
        }
        let len = if op & 0x80 == 0 {
            (op & 7) as usize
        } else {
            u16::from_le_bytes(body.take(2)?.try_into().ok()?) as usize
        };
        let bytes = body.take(len)?;
        match (op, len) {
            (0x88, 13) if bytes[0] == 2 => {
                if bus || bytes != [2, 12, 0, 0, 0, 0, 0, 255, 0, 0, 0, 0, 1] { return None; }
                bus = true;
            }
            (0x47, 7) => {}
            (0x88, 13) if bytes[0] == 1 => {}
            (0x8a, 43) if bytes[0] == 0 && word(bytes, 15)? != 0 => {}
            (0x87, 23) => {
                let first = word(bytes, 7)?;
                let end = word(bytes, 11)?.checked_add(1)?;
                if bytes[..2] != [0, 12] || word(bytes, 3)? != 0 || word(bytes, 15)? != 0
                    || first >= end || end - first != word(bytes, 19)? { return None; }
                if first == 0xa0000 && end == 0xc0000 && bytes[2] == 3 { continue; }
                if bytes[2] != 1 || first < 0x1000000 || end > 0xfec00000
                    || memory.replace((first, end)).is_some() { return None; }
            }
            _ => return None,
        }
    }
    None
}

impl Namespace<'_> {
    fn resource(&self, bus: Path, name: &Seg, port: u16, len: u8) -> Option<()> {
        let path = bus.child(name)?;
        let [lo, hi] = port.to_le_bytes();
        (self.get(path)? == Object::Device && self.hardware_id(path, b"PNP0A06", None)
            && self.number(path, b"_STA")? == 11
            && self.buffer(path, b"_CRS")? == [0x47, 1, lo, hi, lo, hi, 1, len, 0x79, 0])
            .then_some(())
    }

    fn slot_notifications(&self, bus: Path) -> Option<u32> {
        let Object::Method(2, bytes) = self.get(bus.child(b"DVNT")?)? else { return None };
        let mut events = Cursor(bytes);
        let mut mask = 0u32;
        while !events.0.is_empty() {
            // If (And (Arg0, slot_mask, NullName)) { Notify (device, Arg1) }
            if events.byte()? != 0xa0 { return None; }
            let mut item = events.package()?;
            if item.take(2)? != [0x7b, 0x68] { return None; }
            let bit = u32::try_from(item.number()?).ok()?;
            if !bit.is_power_of_two() || bit & mask != 0 || item.take(2)? != [0, 0x86] { return None; }
            let path = bus.child(&item.segment()?)?;
            if item.0 != [0x69] || self.get(path)? != Object::Device { return None; }
            let slot = bit.trailing_zeros() as u64;
            if !(3..=31).contains(&slot) || self.number(path, b"_ADR")? != slot << 16
                || self.number(path, b"_SUN")? != slot
                || self.get(path.child(b"_EJ0")?)? != Object::Method(1, b"PCEJBSEL_SUN")
                || self.get(path.child(b"BSEL")?).is_some()
                || self.get(path.child(b"PCEJ")?).is_some()
            {
                return None;
            }
            mask |= bit;
        }
        (mask != 0).then_some(mask)
    }

    pub(crate) fn pci_hotplug(&self, fadt: &[u8]) -> Option<Hotplug> {
        // The FADT's GPE0 range and the resource device independently
        // describe the same register bank. Never use these ports on Q35.
        if fadt.get(10..24)? != b"BOCHS BXPC    " || fadt.get(46..48)? != [9, 0]
            || word(fadt, 80)? != 0xafe0 || *fadt.get(92)? != 4
            || word(fadt, 112)? & (1 << 20) != 0 { return None; }
        let bus = Path::ROOT.child(b"_SB_")?.child(b"PCI0")?;
        if self.get(bus)? != Object::Device || !self.hardware_id(bus, b"PNP0A03", Some(0x030a_d041))
            || self.number(bus, b"_UID")? != 0 || self.number(bus, b"BSEL")? != 0
            || self.get(bus.child(b"BLCK")?)? != Object::Mutex(0)
        {
            return None;
        }
        for field in [b"_SEG", b"_BBN"] {
            if self.get(bus.child(field)?).is_some() && self.number(bus, field)? != 0 { return None; }
        }
        self.resource(bus, b"PHPR", 0xae00, 24)?;
        self.resource(bus, b"GPE0", 0xafe0, 4)?;
        for (reg, port, first, second) in [
            (b"PCST", 0xae00, b"PCIU", Some(b"PCID")),
            (b"SEJ_", 0xae08, b"B0EJ", None),
            (b"BNMR", 0xae10, b"BNUM", Some(b"PIDX")),
        ] {
            let path = bus.child(reg)?;
            let size = if second.is_some() { 8 } else { 4 };
            if self.get(path)? != Object::Region(1, port, size)
                || self.get(bus.child(first)?)? != Object::Field(path, 0x43, 0, 32) { return None; }
            if let Some(next) = second {
                if self.get(bus.child(next)?)? != Object::Field(path, 0x43, 32, 32) { return None; }
            }
        }
        // Match the exact methods of this protocol. The driver implements
        // the transaction under its own ownership guard; AML never writes
        // to an OperationRegion.
        let gpe = Path::ROOT.child(b"_GPE")?.child(b"_E01")?;
        if self.get(gpe)? != Object::Method(0,
            b"\x5b\x23\\/\x03_SB_PCI0BLCK\xff\xff\\/\x03_SB_PCI0PCNT\x5b\x27\\/\x03_SB_PCI0BLCK")
            || self.get(bus.child(b"PCNT")?)? != Object::Method(0,
                b"\x70\x00BNUMDVNTPCIU\x01DVNTPCID\x0a\x03")
            || self.get(bus.child(b"PCEJ")?)? != Object::Method(2,
                b"\x5b\x23BLCK\xff\xff\x70\x68BNUM\x70\x79\x01\x69\x00B0EJ\x5b\x27BLCK\xa4\x00")
        {
            return None;
        }
        let (first, end) = root_window(self.buffer(bus, b"_CRS")?)?;
        Some(Hotplug { slots: self.slot_notifications(bus)?, first, end })
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use super::*;
    #[test]
    fn slot_notifications_require_unique_slots_and_exact_eject_methods() {
        let notification = b"\xa0\x0c\x7b\x68\x0a\x08\x00\x86S18_\x69";
        let mut ns = Namespace::new(1, b"\xa3").unwrap();
        let bus = Path::ROOT.child(b"PCI0").unwrap();
        let endpoint = bus.child(b"S18_").unwrap();
        let dvnt = bus.child(b"DVNT").unwrap();
        let eject = endpoint.child(b"_EJ0").unwrap();
        let sun = endpoint.child(b"_SUN").unwrap();
        ns.objects.extend([
            (dvnt, Object::Method(2, notification)),
            (endpoint, Object::Device),
            (endpoint.child(b"_ADR").unwrap(), Object::Data(b"\x0c\x00\x00\x03\x00")),
            (sun, Object::Data(b"\x0a\x03")),
            (eject, Object::Method(1, b"PCEJBSEL_SUN")),
        ]);
        ns.objects.sort_unstable_by_key(|x| x.0);
        assert_eq!(ns.slot_notifications(bus), Some(8));
        let duplicate = [notification.as_slice(), notification.as_slice()].concat();
        for (path, replacement) in [
            (dvnt, Object::Method(2, &duplicate)),
            (dvnt, Object::Method(2, &notification[..notification.len() - 1])),
            (dvnt, Object::Method(2, b"\xa0\x0c\x7b\x68\x0a\x0c\x00\x86S18_\x69")),
            (dvnt, Object::Method(2, b"\xa0\x0c\x7b\x68\x0a\x08\x00\x86S18_\x68")),
            (sun, Object::Data(b"\x0a\x04")),
            (eject, Object::Method(2, b"PCEJBSEL_SUN")),
            (eject, Object::Method(1, b"PCEJBSEL_ADR")),
            (eject, Object::Method(1, b"PCEJBSEL_SUN\xa3")),
        ] {
            let i = ns.objects.binary_search_by_key(&path, |x| x.0).unwrap();
            let original = core::mem::replace(&mut ns.objects[i].1, replacement);
            assert!(ns.slot_notifications(bus).is_none());
            ns.objects[i].1 = original;
        }
        ns.objects.push((endpoint.child(b"BSEL").unwrap(), Object::Data(b"\x01")));
        ns.objects.sort_unstable_by_key(|x| x.0);
        assert!(ns.slot_notifications(bus).is_none());
    }

    #[test]
    fn root_resources_require_fixed_nontranslated_unique_memory() {
        let mut data = vec![0x88, 13, 0, 2, 12, 0, 0, 0, 0, 0, 255, 0, 0, 0, 0, 1,
                            0x87, 23, 0, 0, 12, 1];
        for n in [0u32, 0x20000000, 0xfebfffff, 0, 0xdec00000] {
            data.extend(n.to_le_bytes());
        }
        data.extend([0x79, 0]);
        assert_eq!(root_window(&data), Some((0x20000000, 0xfec00000)));
        for n in 0..data.len() { assert_eq!(root_window(&data[..n]), None); }
        for i in [3, 5, 10, 17, 20, 21, 22, 26, 30, 34, 38, 42, 43] {
            data[i] ^= 1;
            assert_eq!(root_window(&data), None, "index {i}");
            data[i] ^= 1;
        }
        data.extend([0x79, 0]);
        assert!(root_window(&data).is_none());
    }
}
