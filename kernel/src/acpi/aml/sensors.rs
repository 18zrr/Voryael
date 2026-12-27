//! Compile ACPI power and thermal objects into a bounded sampling plan.
//! The interpreter never accesses hardware. Only a separate, qualified
//! RD_EC owner can supply bytes for symbolic fields in a completed plan.
use super::{Cursor, Evaluation, Namespace, Object, Path, Seg, Value};
use alloc::vec::Vec;

const LIMIT: usize = 32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Field {
    offset: u8,
    shift: u8,
    bits: u8,
    factor: u32,
    add: u32,
}

impl Field {
    pub(super) fn new(base: u64, size: u64, flags: u8, at: usize, bits: usize) -> Option<Self> {
        // ByteAcc, NoLock, Preserve. An unaligned field must fit one byte.
        if flags != 1 || base.checked_add(size)? > 256 || at.checked_add(bits)? > size as usize * 8
            || !(matches!(bits, 1..=8) && at % 8 + bits <= 8
                || matches!(bits, 16 | 32) && at.is_multiple_of(8)) { return None; }
        Some(Self { offset: (base as usize + at / 8) as u8, shift: (at % 8) as u8,
                    bits: bits as u8, factor: 1, add: 0 })
    }

    /// Common temperature conversion: Add(Multiply(TEMP, 10), 2732).
    /// Reject expressions that could overflow even a revision-one integer.
    pub(super) fn transform(mut self, op: u8, n: u64) -> Option<Self> {
        let n = u32::try_from(n).ok()?;
        match op {
            0x72 => self.add = self.add.checked_add(n)?,
            0x77 if n != 0 => {
                self.factor = self.factor.checked_mul(n)?;
                self.add = self.add.checked_mul(n)?;
            }
            _ => return None,
        }
        self.mask().checked_mul(self.factor)?.checked_add(self.add)?;
        Some(self)
    }

    fn mask(self) -> u32 { u32::MAX >> (32 - self.bits) }

    fn sample(self, read: &mut dyn FnMut(u8) -> Option<u8>) -> Option<u32> {
        let width = self.bits.div_ceil(8);
        let mut word = || {
            let mut value = 0u32;
            for byte in 0..width {
                value |= u32::from(read(self.offset + byte)?) << (byte * 8);
            }
            Some(value)
        };
        let value = word()?;
        if width > 1 && word()? != value { return None; } // torn or changing value
        Some(((value >> self.shift) & self.mask()) * self.factor + self.add)
    }
}

#[derive(Clone, Copy, Debug)]
enum Input {
    Fixed(u32),
    Dynamic(Field),
}

impl Input {
    fn parse(value: Value<'_>) -> Option<Self> {
        match value {
            Value::Integer(n) => Some(Self::Fixed(n.try_into().ok()?)),
            Value::Sample(f) => Some(Self::Dynamic(f)),
            _ => None,
        }
    }
}

/// Only normalized measurements leave the sampler. Firmware strings and
/// arbitrary addresses never enter diagnostics or application output.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Reading {
    Unavailable,
    Absent,
    Supply(bool),
    Thermal { deci_c: i32, critical: Option<i32> },
    Battery {
        state: u32,
        mah: Option<bool>,
        design: Option<u32>,
        full: Option<u32>,
        remaining: Option<u32>,
        percent: Option<u32>,
        rate: Option<u32>,
        millivolts: Option<u32>,
    },
}

#[derive(Clone, Copy)]
struct Capacity {
    mah: bool,
    design: u32,
    full: u32,
}

#[derive(Clone, Copy)]
enum Kind {
    Thermal(Option<Input>, Option<Input>),
    Battery(Option<Capacity>, Option<[Input; 4]>),
    Supply(Option<Input>),
}

pub(crate) struct Probe {
    name: Seg,
    status: Option<Input>,
    kind: Kind,
    pub(crate) reading: Reading,
    pub(crate) dynamic: bool,
}

impl Probe {
    pub(crate) fn label(&self) -> &'static str {
        match self.kind {
            Kind::Battery(..) => "battery",
            Kind::Supply(..) => "supply",
            Kind::Thermal(..) => "thermal",
        }
    }

    pub(crate) fn name(&self) -> &str { core::str::from_utf8(&self.name).unwrap_or("????") }

    fn measure(&self, get: &mut dyn FnMut(Input) -> Option<u32>) -> Option<Reading> {
        let status = get(self.status?)?;
        if status & !31 != 0 { return None; }
        if status & 1 == 0 { return Some(Reading::Absent); }
        if status & 11 != 11 { return None; }
        Some(match self.kind {
            Kind::Supply(input) => Reading::Supply(match get(input?)? {
                0 => false,
                1 => true,
                _ => return None,
            }),
            Kind::Thermal(input, trip) => {
                let temperature = |n: u32| (1..=65534).contains(&n).then(|| n as i32 - 2732);
                Reading::Thermal {
                    deci_c: temperature(get(input?)?)?,
                    critical: trip.and_then(get).and_then(temperature),
                }
            }
            Kind::Battery(info, fields) => {
                if status & 16 == 0 { return Some(Reading::Absent); }
                let [state, rate, remaining, millivolts] = fields?;
                let state = get(state)?;
                if state & !15 != 0 || state & 3 == 3 { return None; }
                let known = |n: u32| (n != u32::MAX).then_some(n);
                let usable = |n| known(n).filter(|&v| v != 0);
                let rate = known(get(rate)?);
                let remaining = known(get(remaining)?);
                let millivolts = usable(get(millivolts)?);
                let full = info.and_then(|m| usable(m.full));
                let percent = remaining.zip(full).and_then(|(now, max)| {
                    (now <= max).then(|| (u64::from(now) * 100 / u64::from(max)) as u32)
                });
                Reading::Battery {
                    state, mah: info.map(|m| m.mah), design: info.and_then(|m| usable(m.design)),
                    full, remaining, percent, rate, millivolts,
                }
            }
        })
    }

    /// A failed transaction invalidates the reading for this cycle. Do
    /// not silently keep a stale temperature, charging state or percentage.
    pub(crate) fn refresh(&mut self, read: &mut dyn FnMut(u8) -> Option<u8>) {
        let mut dynamic = false;
        self.reading = self.measure(&mut |input| match input {
            Input::Fixed(n) => Some(n),
            Input::Dynamic(field) => {
                dynamic = true;
                field.sample(read)
            }
        }).unwrap_or(Reading::Unavailable);
        self.dynamic = dynamic;
    }
}

fn ec_path(bytes: &[u8]) -> Option<Path> {
    let text = bytes.strip_prefix(b"\\")?.strip_suffix(&[0])?;
    let mut path = Path::ROOT;
    for part in text.split(|&v| v == b'.') {
        if !(1..=4).contains(&part.len()) { return None; }
        let mut name = *b"____";
        name[..part.len()].copy_from_slice(part);
        path = path.child(&Cursor(&name).segment()?)?;
    }
    Some(path)
}

fn ports(data: &[u8]) -> Option<()> {
    let mut bytes = Cursor(data);
    for port in [0x62, 0x66] {
        match bytes.byte()? {
            0x47 if bytes.take(7)? == [1, port, 0, port, 0, 1, 1] => {}
            0x4b if bytes.take(3)? == [port, 0, 1] => {}
            _ => return None,
        }
    }
    let [0x79, sum] = bytes.0 else { return None };
    (*sum == 0 || data.iter().fold(0u8, |n, b| n.wrapping_add(*b)) == 0).then_some(())
}

impl Namespace<'_> {
    /// Require agreement of ECDT and the namespace. No guessing legacy
    /// ports, SMI handshakes, global lock, resource activation or _REG calls.
    fn controller(&self, ecdt: &[u8]) -> Option<Path> {
        for (off, port) in [(36, 0x66), (48, 0x62)] {
            let gas = ecdt.get(off..off + 12)?;
            if gas[..3] != [1, 8, 0] || gas[3] > 1
                || u64::from_le_bytes(gas[4..].try_into().ok()?) != port { return None; }
        }
        let path = ec_path(ecdt.get(65..)?)?;
        let uid = u32::from_le_bytes(ecdt[60..64].try_into().ok()?);
        if self.get(path)? != Object::Device || !self.hardware_id(path, b"PNP0C09", Some(0x090c_d041))
            || self.number(path, b"_UID")? != u64::from(uid)
            || self.number(path, b"_GPE")? != u64::from(ecdt[64])
            || self.get(path.child(b"_REG")?).is_some() { return None; }
        let mut scope = Some(path);
        while let Some(p) = scope {
            if self.get(p.child(b"_GLK")?).is_some() && self.number(p, b"_GLK")? != 0 { return None; }
            if self.get(p.child(b"_STA")?).is_some() && !matches!(self.number(p, b"_STA")?, 11 | 15) {
                return None;
            }
            scope = p.parent();
        }
        for &(name, object) in &self.objects {
            match object {
                Object::Device if name != path && self.hardware_id(name, b"PNP0C09", Some(0x090c_d041))
                    => return None,
                Object::Region(1, base, size) if [0x62, 0x66].into_iter()
                    .any(|port| (base..base + size).contains(&port)) => return None,
                _ => {}
            }
        }
        ports(self.buffer(path, b"_CRS")?)?;
        Some(path)
    }

    fn capacity(&self, path: Path) -> Option<Capacity> {
        let extended = self.get(path.child(b"_BIX")?).is_some();
        let field = if extended { b"_BIX" } else { b"_BIF" };
        let mut budget = Evaluation::new(None);
        let package = self.eval(path.child(field)?, &mut budget, 0)?;
        let numbers = if extended { 16 } else { 9 };
        let mut fields = [0u32; 16];
        let count = self.elements(package, &mut budget, |i, value| {
            if i < numbers {
                fields[i] = value.number()?.try_into().ok()?;
            } else if i < numbers + 4 {
                if !matches!(value, Value::String(_)) { return None; }
            } else if i != 20 || value.number()? > 1 { return None; }
            Some(())
        })?;
        let revision = if extended { fields[0] } else { 0 };
        if revision > 1 || count != numbers + 4 + revision as usize { return None; }
        let at = usize::from(extended);
        if fields[at] > 1 || fields[at + 3] > 1 { return None; }
        Some(Capacity { mah: fields[at] == 1, design: fields[at + 1], full: fields[at + 2] })
    }

    fn battery(&self, path: Path, ec: Option<&Path>) -> Option<[Input; 4]> {
        let mut budget = Evaluation::new(ec);
        let object = self.eval(path.child(b"_BST")?, &mut budget, 0)?;
        let mut values = [Input::Fixed(0); 4];
        let count = self.elements(object, &mut budget, |i, v| {
            *values.get_mut(i)? = Input::parse(v)?;
            Some(())
        })?;
        (count == 4).then_some(values)
    }

    /// Discard the full AML namespace after boot. Retain only a small
    /// plan of typed, validated inputs for the relevant devices.
    pub(crate) fn probes(&self, ecdt: Option<&[u8]>) -> Option<Vec<Probe>> {
        let controller = ecdt.and_then(|table| self.controller(table));
        let ec = controller.as_ref();
        let mut probes = Vec::new();
        for &(path, obj) in &self.objects {
            let input = |field| {
                Input::parse(self.eval(path.child(field)?, &mut Evaluation::new(ec), 0)?)
            };
            let kind = match obj {
                Object::Thermal => Kind::Thermal(input(b"_TMP"), input(b"_CRT")),
                Object::Device if self.hardware_id(path, b"PNP0C0A", Some(0x0a0c_d041)) =>
                    Kind::Battery(self.capacity(path), self.battery(path, ec)),
                Object::Device if self.hardware_id(path, b"ACPI0003", None) => Kind::Supply(input(b"_PSR")),
                _ => continue,
            };
            let status = if self.get(path.child(b"_STA")?).is_some() || matches!(kind, Kind::Battery(..)) {
                input(b"_STA")
            } else { Some(Input::Fixed(15)) };
            if probes.len() >= LIMIT { return None; }
            probes.try_reserve(1).ok()?;
            let name = path.parts[path.len as usize - 1];
            let mut probe = Probe { name, kind, status, reading: Reading::Unavailable, dynamic: false };
            probe.refresh(&mut |_| None);
            probes.push(probe);
        }
        Some(probes)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use super::*;

    fn pkg(tag: &[u8], body: &[u8]) -> Vec<u8> {
        let n = body.len() + 2;
        assert!(n < 4096);
        [tag, &[0x40 | (n as u8 & 15), (n >> 4) as u8], body].concat()
    }

    fn controller() -> (Vec<u8>, Vec<u8>) {
        let mut table = vec![0u8; 65];
        for (off, port) in [(36, 0x66), (48, 0x62)] {
            table[off..off+5].copy_from_slice(&[1, 8, 0, 1, port]);
        }
        table[60] = 1;
        table[64] = 7;
        table.extend_from_slice(b"\\EC0\0");
        let mut ec = b"EC0_\x08_HID\x0c\x41\xd0\x0c\x09\x08_UID\x01\x08_GPE\x0a\x07".to_vec();
        ec.extend_from_slice(b"\x08_CRS\x11\x0d\x0a\x0a\x4b\x62\0\x01\x4b\x66\0\x01\x79\0");
        ec.extend_from_slice(b"\x5b\x80REGN\x03\x0a\x20\x0a\x10");
        ec.extend(pkg(b"\x5b\x81", b"REGN\x01TEMP\x08LIFE\x10PRES\x08PLUG\x01"));
        (table, ec)
    }

    fn battery_info(extended: bool, revision: u8, unit: u8) -> Vec<u8> {
        let mut data = vec![if extended { 20 + revision } else { 13 }];
        if extended { data.push(revision); }
        data.extend([0x0a, unit, 0x0b, 0x50, 0xc3, 0x0b, 0x40, 0x9c, 1]);
        data.extend(vec![0; if extended { 11 } else { 5 }]);
        data.extend_from_slice(b"\x0dM\0\x0dS\0\x0dT\0\x0dO\0");
        if revision != 0 { data.push(1); }
        pkg(b"\x12", &data)
    }

    #[test]
    fn qualified_controller_supplies_only_validated_inputs_and_rejects_torn_samples() {
        let (table, ec) = controller();
        let mut data = pkg(b"\x5b\x82", &ec);
        let mut tz = b"TZ00\x08_CRT\x0b\x94\x0e".to_vec();
        tz.extend(pkg(b"\x14", b"_TMP\x00\xa4\x72\x77\\.EC0_TEMP\x0a\x0a\x00\x0b\xac\x0a\x00"));
        data.extend(pkg(b"\x5b\x85", &tz));
        data.extend(pkg(b"\x5b\x82", b"AC00\x08_HID\x0dACPI0003\0\x08_PSR\\.EC0_PLUG"));
        let mut bat = b"BAT0\x08_HID\x0dPNP0C0A\0\x08_STA\\.EC0_PRES\x08_BIX".to_vec();
        bat.extend(battery_info(true, 1, 0));
        bat.extend_from_slice(b"\x08_BST");
        bat.extend(pkg(b"\x12", b"\x04\x01\x0b\x88\x13\\.EC0_LIFE\x0b\xe0\x2e"));
        data.extend(pkg(b"\x5b\x82", &bat));
        let ns = Namespace::new(2, &data).unwrap();
        assert_eq!(ns.controller(&table), Path::ROOT.child(b"EC0_"));
        assert_eq!(ns.number(Path::ROOT.child(b"TZ00").unwrap(), b"_TMP"), None);
        let mut values = [42, 0x20, 0x4e, 31, 0xfd];
        let mut probes = ns.probes(Some(&table)).unwrap();
        assert_eq!(probes.len(), 3);
        for p in &mut probes {
            assert!(p.dynamic && p.reading == Reading::Unavailable);
            p.refresh(&mut |offset| Some(values[usize::from(offset) - 0x20]));
        }
        assert_eq!(probes[0].name(), "AC00");
        assert_eq!(probes[0].reading, Reading::Supply(true));
        assert_eq!(probes[1].reading, Reading::Battery {
            state: 1, mah: Some(false), design: Some(50_000), full: Some(40_000),
            remaining: Some(20_000), percent: Some(50), rate: Some(5000), millivolts: Some(12000),
        });
        assert_eq!(probes[2].reading, Reading::Thermal { deci_c: 420, critical: Some(1000) });
        let mut torn = 0;
        probes[1].refresh(&mut |offset| {
            if offset == 0x21 { torn += 1; return Some(torn); }
            Some(values[usize::from(offset) - 0x20])
        });
        assert_eq!(probes[1].reading, Reading::Unavailable);
        values[3] = 15;
        probes[1].refresh(&mut |offset| { assert_eq!(offset, 0x23); Some(values[3]) });
        assert_eq!(probes[1].reading, Reading::Absent);
        probes[2].refresh(&mut |_| None);
        assert_eq!(probes[2].reading, Reading::Unavailable);
        for i in [36, 37, 38, 40, 48, 49, 50, 52, 60, 64, 65, 66, 69] {
            let mut bad = table.clone();
            bad[i] ^= 1;
            let mut probes = ns.probes(Some(&bad)).unwrap();
            for probe in &mut probes {
                probe.refresh(&mut |_| panic!("unexpected EC access"));
                assert!(!probe.dynamic && probe.reading == Reading::Unavailable, "byte {i}");
            }
        }
    }

    #[test]
    fn reject_shared_ports_invalid_fields_and_global_lock_requirements() {
        let (table, ec) = controller();
        for extra in [
            b"\x08_GLK\x01".as_slice(),
            b"\x14\x06_REG\x02",
            b"\x5b\x80CONF\x01\x0a\x60\x0a\x08",
        ] {
            let data = pkg(b"\x5b\x82", &[&ec[..], extra].concat());
            assert!(Namespace::new(2, &data).unwrap().controller(&table).is_none());
        }
        for i in 0..table.len() {
            let data = pkg(b"\x5b\x82", &ec);
            assert!(Namespace::new(2, &data).unwrap().controller(&table[..i]).is_none());
        }
        for (size, flags, at, bits) in [
            (0,1,0,8), (257,1,0,8), (16,0,0,8), (16,17,0,8), (16,1,127,2),
            (16,1,3,7), (16,1,0,0), (16,1,0,64), (16,1,usize::MAX,1),
        ] {
            assert!(Field::new(0, size, flags, at, bits).is_none());
        }
        let field = Field::new(0, 256, 1, 0, 32).unwrap();
        assert!(field.transform(0x77, 2).is_none());
        assert!(field.transform(0x72, 1).is_none());
        assert!(field.transform(0x74, 1).is_none());
        assert!(ports(b"\x47\x01\x62\0\x62\0\x01\x01\x4b\x66\0\x01\x79\0").is_some());
        assert!(ports(b"\x4b\x66\0\x01\x4b\x62\0\x01\x79\0").is_none());
    }

    #[test]
    fn static_battery_requires_presence_and_consistent_units() {
        for (extended, revision, unit) in [(false,0,1), (true,0,0), (true,1,1), (true,0,2)] {
            let mut bat = b"BAT1\x08_HID\x0c\x41\xd0\x0c\x0a\x08_STA\x0a\x1f\x08".to_vec();
            bat.extend_from_slice(if extended { b"_BIX" } else { b"_BIF" });
            bat.extend(battery_info(extended, revision, unit));
            bat.extend_from_slice(b"\x08_BST");
            bat.extend(pkg(b"\x12", b"\x04\x0a\x02\xff\x0b\x30\x75\xff"));
            let data = pkg(b"\x5b\x82", &bat);
            let ns = Namespace::new(1, &data).unwrap();
            let mut probes = ns.probes(None).unwrap();
            let p = &mut probes[0];
            assert!(!p.dynamic);
            p.refresh(&mut |_| panic!("unexpected EC access"));
            let Reading::Battery { mah, percent, rate, millivolts, .. } = p.reading else { panic!() };
            assert_eq!(mah, (unit <= 1).then_some(unit == 1));
            assert_eq!(percent, (unit <= 1).then_some(75));
            assert_eq!((rate, millivolts), (None, None));
            p.status = None;
            p.refresh(&mut |_| unreachable!());
            assert_eq!(p.reading, Reading::Unavailable);
        }
    }
}
