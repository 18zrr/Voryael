//! Bounded, read-only AML subset (ACPI 6.5, chapters 19 and 20).
//! Build declarations before looking up objects. A method, buffer or
//! package is never searched for declarations. Unrecognized term-list
//! opcodes reject the definition block; evaluation cannot perform I/O.
use alloc::vec::Vec;
#[path = "aml/pci.rs"]
mod pci;
#[path = "aml/sensors.rs"]
pub(crate) mod sensors;
pub(crate) use pci::Hotplug;

const DEPTH: usize = 16;
const MAX_OBJECTS: usize = 4096;
const MAX_TERMS: usize = 16384;
const MAX_STEPS: usize = 256;
type Seg = [u8; 4];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Path {
    parts: [Seg; DEPTH],
    len: u8,
}

impl Path {
    const ROOT: Self = Self { parts: [[0; 4]; DEPTH], len: 0 };

    fn child(mut self, name: &Seg) -> Option<Self> {
        *self.parts.get_mut(self.len as usize)? = *name;
        self.len += 1;
        Some(self)
    }

    fn parent(mut self) -> Option<Self> {
        self.len = self.len.checked_sub(1)?;
        self.parts[self.len as usize] = [0; 4];
        Some(self)
    }
}

#[derive(Clone, Copy)]
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(part)
    }

    fn byte(&mut self) -> Option<u8> { Some(self.take(1)?[0]) }
    fn peek(&self) -> Option<u8> { self.0.first().copied() }

    fn length(&mut self) -> Option<usize> {
        let lead = self.byte()?;
        let extra = (lead >> 6) as usize;
        if extra == 0 { return Some((lead & 63) as usize); }
        if lead & 0x30 != 0 { return None; }
        let mut size = (lead & 15) as usize;
        for i in 0..extra {
            size |= (self.byte()? as usize) << (4 + 8 * i);
        }
        Some(size)
    }

    fn package(&mut self) -> Option<Self> {
        // PkgLength includes its own encoding but excludes the opcode.
        let before = self.0.len();
        let n = self.length()?;
        Some(Self(self.take(n.checked_sub(before - self.0.len())?)?))
    }

    fn segment(&mut self) -> Option<Seg> {
        let bytes: Seg = self.take(4)?.try_into().ok()?;
        if bytes[0].is_ascii_digit()
            || !bytes.iter().all(|b| *b == b'_' || b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            return None;
        }
        Some(bytes)
    }

    fn name(&mut self, mut scope: Path, allow_root: bool) -> Option<Path> {
        if self.peek()? == b'\\' {
            self.byte()?;
            scope = Path::ROOT;
        } else {
            while self.peek()? == b'^' {
                self.byte()?;
                scope = scope.parent()?;
            }
        }
        let count = match self.peek()? {
            0 if allow_root && scope == Path::ROOT => { self.byte()?; return Some(scope); }
            0x2e => { self.byte()?; 2 }
            0x2f => { self.byte()?; self.byte()? as usize }
            _ => 1,
        };
        if count == 0 || count > DEPTH { return None; }
        for _ in 0..count { scope = scope.child(&self.segment()?)?; }
        Some(scope)
    }

    fn number(&mut self) -> Option<u64> {
        match self.byte()? {
            n @ (0 | 1) => Some(n as u64),
            0xff => Some(u64::MAX),
            0x0a => Some(self.byte()? as u64),
            0x0b => Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?) as u64),
            0x0c => Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?) as u64),
            0x0e => Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?)),
            _ => None,
        }
    }

    fn string(&mut self) -> Option<&'a [u8]> {
        let n = self.0.iter().position(|&b| b == 0)?;
        let bytes = self.take(n + 1)?;
        bytes.is_ascii().then_some(&bytes[..n])
    }

    fn data(&mut self, scope: Path) -> Option<&'a [u8]> {
        let start = self.0;
        match self.peek()? {
            0x0d => { self.byte()?; self.string()?; }
            0x11..=0x13 => { self.byte()?; self.package()?; }
            0 | 1 | 0xff | 0x0a..=0x0c | 0x0e => { self.number()?; }
            _ => { self.name(scope, false)?; }
        }
        Some(&start[..start.len() - self.0.len()])
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Object<'a> {
    Device,
    Thermal,
    Processor,
    Power,
    Mutex(u8),
    Event,
    Method(u8, &'a [u8]),
    Data(&'a [u8]),
    Alias(Path),
    Region(u8, u64, u64),
    Field(Path, u8, usize, usize),
}

struct Block<'a> {
    objects: Vec<(Path, Object<'a>)>,
    remaining: usize,
}

impl<'a> Block<'a> {
    fn add(&mut self, path: Path, object: Object<'a>) -> Option<()> {
        if self.objects.len() >= MAX_OBJECTS { return None; }
        self.objects.try_reserve(1).ok()?;
        self.objects.push((path, object));
        Some(())
    }

    fn fields(&mut self, scope: Path, mut body: Cursor<'a>) -> Option<()> {
        let region = body.name(scope, false)?;
        let flags = body.byte()?;
        if flags & 0x80 != 0 || flags & 0x60 == 0x60 || flags & 15 > 5 { return None; }
        let mut at = 0usize;
        while let Some(op) = body.peek() {
            self.remaining = self.remaining.checked_sub(1)?;
            let name = if op == 0 { body.byte()?; None } else { Some(body.segment()?) };
            let bits = body.length()?;
            if bits == 0 { return None; }
            if let Some(name) = name {
                self.add(scope.child(&name)?, Object::Field(region, flags, at, bits))?;
            }
            at = at.checked_add(bits)?;
        }
        Some(())
    }

    fn terms(&mut self, scope: Path, mut bytes: Cursor<'a>, depth: usize) -> Option<()> {
        if depth > DEPTH { return None; }
        while !bytes.0.is_empty() {
            self.remaining = self.remaining.checked_sub(1)?;
            let op = match bytes.byte()? {
                0x5b => 0x5b00 | bytes.byte()? as u16,
                byte => byte as u16,
            };
            match op {
                0x06 => {
                    let source = bytes.name(scope, false)?;
                    self.add(bytes.name(scope, false)?, Object::Alias(source))?;
                }
                0x08 => {
                    let path = bytes.name(scope, false)?;
                    self.add(path, Object::Data(bytes.data(scope)?))?;
                }
                0x10 | 0x5b82..=0x5b85 => {
                    let mut body = bytes.package()?;
                    let name = body.name(scope, op == 0x10)?;
                    match op {
                        0x10 => {}
                        0x5b82 => self.add(name, Object::Device)?,
                        0x5b83 => { body.take(6)?; self.add(name, Object::Processor)?; }
                        0x5b84 => { body.take(3)?; self.add(name, Object::Power)?; }
                        _ => self.add(name, Object::Thermal)?,
                    }
                    self.terms(name, body, depth + 1)?;
                }
                0x14 => {
                    let mut body = bytes.package()?;
                    let name = body.name(scope, false)?;
                    self.add(name, Object::Method(body.byte()?, body.0))?;
                }
                0x15 => { bytes.name(scope, false)?; bytes.take(2)?; }
                0x5b01 => {
                    let name = bytes.name(scope, false)?;
                    let sync = bytes.byte()?;
                    if sync > 15 { return None; }
                    self.add(name, Object::Mutex(sync))?;
                }
                0x5b02 => self.add(bytes.name(scope, false)?, Object::Event)?,
                0x5b80 => {
                    let name = bytes.name(scope, false)?;
                    let (space, base, size) = (bytes.byte()?, bytes.number()?, bytes.number()?);
                    base.checked_add(size)?;
                    if size == 0 { return None; }
                    self.add(name, Object::Region(space, base, size))?;
                }
                0x5b81 => self.fields(scope, bytes.package()?)?,
                0xa3 => {} // Noop
                _ => return None,
            }
        }
        Some(())
    }
}

#[derive(Clone, Copy)]
enum Value<'a> {
    Integer(u64),
    // A validated EC field is symbolic. It cannot provide an integer to a
    // sleep object, resource descriptor, package length or hardware ID.
    Sample(sensors::Field),
    String(&'a [u8]),
    Buffer(&'a [u8]),
    Package(Path, usize, &'a [u8]),
}

struct Evaluation<'a> {
    steps: usize,
    controller: Option<&'a Path>,
}

impl<'a> Evaluation<'a> {
    fn new(controller: Option<&'a Path>) -> Self { Self { steps: MAX_STEPS, controller } }
}

impl Value<'_> {
    fn number(self) -> Option<u64> {
        if let Self::Integer(n) = self { Some(n) } else { None }
    }
}

pub(super) struct Namespace<'a> {
    objects: Vec<(Path, Object<'a>)>,
    mask: u64,
    bytes: usize,
    blocks: usize,
}

impl<'a> Namespace<'a> {
    pub(super) fn new(revision: u8, dsdt: &'a [u8]) -> Option<Self> {
        let mut result = Self {
            objects: Vec::new(), bytes: 0, blocks: 0,
            mask: if revision < 2 { u32::MAX as u64 } else { u64::MAX },
        };
        result.load(dsdt)?;
        Some(result)
    }

    /// Validate each definition block in isolation. No partial SSDT or
    /// attempted replacement can change the previously accepted namespace.
    pub(super) fn load(&mut self, data: &'a [u8]) -> Option<()> {
        if data.is_empty() || data.len() > 1 << 20 || self.blocks >= 17
            || data.len() + self.bytes > 2 << 20 { return None; }
        let mut block = Block { objects: Vec::new(), remaining: MAX_TERMS };
        block.terms(Path::ROOT, Cursor(data), 0)?;
        let mut items = block.objects;
        if items.len() + self.objects.len() > MAX_OBJECTS { return None; }
        items.sort_unstable_by_key(|item| item.0);
        if items.windows(2).any(|w| w[0].0 == w[1].0)
            || items.iter().any(|(name, _)| self.get(*name).is_some()) { return None; }
        if self.objects.is_empty() {
            self.objects = items;
        } else {
            self.objects.try_reserve(items.len()).ok()?;
            self.objects.append(&mut items);
            self.objects.sort_unstable_by_key(|item| item.0);
        }
        self.bytes += data.len();
        self.blocks += 1;
        Some(())
    }

    pub(super) fn counts(&self) -> (usize, usize) { (self.blocks, self.objects.len()) }

    fn get(&self, name: Path) -> Option<Object<'a>> {
        let i = self.objects.binary_search_by_key(&name, |item| item.0).ok()?;
        Some(self.objects[i].1)
    }

    fn eval(&self, name: Path, budget: &mut Evaluation<'_>, depth: usize) -> Option<Value<'a>> {
        if depth > DEPTH { return None; }
        budget.steps = budget.steps.checked_sub(1)?;
        let mut data = match self.get(name)? {
            Object::Data(bytes) => Cursor(bytes),
            Object::Method(flags, [0xa4, tail @ ..]) if flags & 7 == 0 => Cursor(tail),
            Object::Alias(other) => return self.eval(other, budget, depth + 1),
            Object::Field(region, flags, at, bits) => {
                let controller = *budget.controller?;
                if region.parent()? != controller { return None; }
                let Object::Region(3, base, size) = self.get(region)? else { return None };
                return sensors::Field::new(base, size, flags, at, bits).map(Value::Sample);
            }
            _ => return None,
        };
        let value = self.expr(name.parent()?, &mut data, budget, depth + 1)?;
        data.0.is_empty().then_some(value)
    }

    /// Only pure expressions are evaluated. Arithmetic targets must be
    /// NullName; stores, I/O fields, arguments and loops have no execution
    /// path here. The budget is shared by recursive name lookups.
    fn expr(&self, scope: Path, data: &mut Cursor<'a>, budget: &mut Evaluation<'_>, depth: usize)
        -> Option<Value<'a>>
    {
        if depth > DEPTH { return None; }
        budget.steps = budget.steps.checked_sub(1)?;
        let op = data.peek()?;
        let value = match op {
            0 | 1 | 0xff | 0x0a..=0x0c | 0x0e => data.number()?,
            0x0d => { data.byte()?; return Some(Value::String(data.string()?)); }
            0x11..=0x13 => {
                data.byte()?;
                let mut body = data.package()?;
                let n = if op == 0x12 {
                    body.byte()? as usize
                } else {
                    self.expr(scope, &mut body, budget, depth + 1)?.number()? as usize
                };
                return if op == 0x11 {
                    (n == body.0.len()).then_some(Value::Buffer(body.0))
                } else {
                    (n <= 255).then_some(Value::Package(scope, n, body.0))
                };
            }
            0x72 | 0x74 | 0x77 | 0x79..=0x80 | 0x85 | 0x90..=0x95 => {
                data.byte()?;
                let left = self.expr(scope, data, budget, depth + 1)?;
                let b = if matches!(op, 0x80 | 0x92) { 0 }
                    else { self.expr(scope, data, budget, depth + 1)?.number()? };
                if op < 0x90 && data.byte()? != 0 { return None; }
                if let Value::Sample(field) = left {
                    return field.transform(op, b).map(Value::Sample);
                }
                let a = left.number()?;
                let truth = |x| if x { self.mask } else { 0 };
                match op {
                    0x72 => a.wrapping_add(b),
                    0x74 => a.wrapping_sub(b),
                    0x77 => a.wrapping_mul(b),
                    0x79 => if b < 64 { a << b } else { 0 },
                    0x7a => if b < 64 { a >> b } else { 0 },
                    0x7b => a & b,
                    0x7c => !(a & b),
                    0x7d => a | b,
                    0x7e => !(a | b),
                    0x7f => a ^ b,
                    0x80 => !a,
                    0x85 => a.checked_rem(b)?,
                    0x90 => truth(a != 0 && b != 0),
                    0x91 => truth(a != 0 || b != 0),
                    0x92 => truth(a == 0),
                    0x93 => truth(a == b),
                    0x94 => truth(a > b),
                    _ => truth(a < b),
                }
            }
            _ => {
                let mut name = data.name(scope, false)?;
                // Only an unprefixed, single NameSeg searches ancestors.
                if op == b'_' || op.is_ascii_uppercase() {
                    let mut parent = scope;
                    let leaf = name.parts[scope.len as usize];
                    while self.get(name).is_none() {
                        parent = parent.parent()?;
                        name = parent.child(&leaf)?;
                    }
                }
                return self.eval(name, budget, depth + 1);
            }
        };
        Some(Value::Integer(value & self.mask))
    }

    fn value(&self, scope: Path, field: &Seg) -> Option<Value<'a>> {
        self.eval(scope.child(field)?, &mut Evaluation::new(None), 0)
    }

    fn number(&self, scope: Path, field: &Seg) -> Option<u64> {
        self.value(scope, field)?.number()
    }

    fn buffer(&self, scope: Path, field: &Seg) -> Option<&'a [u8]> {
        let Value::Buffer(bytes) = self.value(scope, field)? else { return None };
        Some(bytes)
    }

    fn hardware_id(&self, path: Path, text: &[u8], eisa: Option<u64>) -> bool {
        match self.value(path, b"_HID") {
            Some(Value::String(s)) => s == text,
            Some(Value::Integer(n)) => Some(n) == eisa,
            _ => false,
        }
    }

    fn elements(&self, object: Value<'a>, budget: &mut Evaluation<'_>,
                mut visit: impl FnMut(usize, Value<'a>) -> Option<()>)
        -> Option<usize>
    {
        let Value::Package(scope, count, bytes) = object else { return None };
        let mut body = Cursor(bytes);
        for i in 0..count {
            visit(i, self.expr(scope, &mut body, budget, 0)?)?;
        }
        body.0.is_empty().then_some(count)
    }

    pub(super) fn sleep(&self, name: &Seg) -> Option<[u16; 2]> {
        let mut types = [0u16; 2];
        let mut budget = Evaluation::new(None);
        let pkg = self.eval(Path::ROOT.child(name)?, &mut budget, 0)?;
        let n = self.elements(pkg, &mut budget, |i, value| {
            let n = value.number()?;
            if i < 2 {
                if n > 7 { return None; }
                types[i] = (n as u16) << 10;
            }
            Some(())
        })?;
        matches!(n, 2 | 4).then_some(types)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use super::*;

    const S5: &[u8] = b"\x08_S5_\x12\x06\x04\x00\x01\x00\x00";

    fn package(op: u8, body: &[u8]) -> Vec<u8> {
        assert!(body.len() < 4094);
        let n = body.len() + 2;
        let mut bytes = vec![op, 0x40 | (n as u8 & 15), (n >> 4) as u8];
        bytes.extend_from_slice(body);
        bytes
    }

    #[test]
    fn namespace_ignores_nested_data_and_rejects_malformed_sleep_objects() {
        let mut data = b"\x08BLOB".to_vec();
        data.extend(package(0x11, &[&[0x0a, S5.len() as u8], S5].concat()));
        data.extend(package(0x14, &[b"FUNC\x00".as_slice(), S5].concat()));
        data.extend(package(0x10, &[b"_SB_".as_slice(), S5].concat()));
        let mut ns = Namespace::new(1, &data).unwrap();
        assert_eq!(ns.counts(), (1, 3));
        assert!(ns.sleep(b"_S5_").is_none());
        ns.load(S5).unwrap();
        assert_eq!(ns.sleep(b"_S5_"), Some([0, 1024]));
        assert!(ns.load(b"\x08NEW_\x00\x08\\_S5_\x01").is_none());
        assert!(ns.number(Path::ROOT, b"NEW_").is_none());
        assert_eq!(ns.counts(), (2, 4));
        assert!(Namespace::new(2, &[S5, S5].concat()).is_none());
        for n in 0..S5.len() { assert!(Namespace::new(1, &S5[..n]).is_none()); }
        for bad in [
            b"\x08_S5_\x12\x06\x02\x00\x01\x00\x00".as_slice(),
            b"\x08_S5_\x12\x04\x04\x00\x01",
            b"\x08_S5_\x12\x05\x02\x00\x0a\x08",
            b"\x08_S5_\x12\x04\x02\xff\x00",
            b"\x08_S5_\x12\x04\x02\x00\x0b",
            b"\x08_S5_\x12\x74\x00\x02\x00\x00",
            b"\x08_S5_\x12\x40\x00",
            b"\x08_S5_\x12\xc0\x00\x00\x80",
            b"\x08_S5_\x12\x05\x02\x01\x0d\x00",
            b"\x08_S5_\x12\x04\x02\x01\x01\xa0",
            b"\x08^_S5_\x01",
            b"\x08\\^_S5_\x01",
            b"\x08\\\x2f\x00_S5_\x01",
            b"\x08aS5_\x01",
            b"\x08_S5_\x0dmissing-terminator",
        ] {
            assert!(Namespace::new(2, bad).and_then(|ns| ns.sleep(b"_S5_")).is_none());
        }
    }

    #[test]
    fn rooted_names_pure_methods_and_finite_evaluation() {
        let mut data = b"\x08VAL_\x0b\x02\x00\x06VAL_ALIA".to_vec();
        data.extend(package(0x14, b"ADD_\x00\xa4\x72ALIA\x01\x00"));
        let body = package(0x13, b"\x0a\x02ADD_\x0c\x04\0\0\0");
        data.extend(package(0x10, &[b"_SB_\x08^_S5_".as_slice(), &body].concat()));
        let ns = Namespace::new(1, &data).unwrap();
        assert_eq!(ns.sleep(b"_S5_"), Some([3072, 4096]));
        for revision in [1, 2] {
            let data = package(0x14, b"CALC\0\xa4\x74\0\x01\0");
            let ns = Namespace::new(revision, &data).unwrap();
            assert_eq!(ns.number(Path::ROOT, b"CALC"), Some(ns.mask));
        }
        for body in [
            b"CALC\0\xa4\x85\x01\0\0".as_slice(), // modulo zero
            b"CALC\0\xa4\x72\x01\x01REG_", // Store target
            b"CALC\0\xa4\x01\xa3", // executable suffix
            b"CALC\0\xa4CALC", // recursion
            b"CALC\x01\xa4\x01", // requires arguments
            b"CALC\0\xa2\x03\x01\xa3", // loop
        ] {
            let data = package(0x14, body);
            assert_eq!(Namespace::new(2, &data).unwrap().number(Path::ROOT, b"CALC"), None);
        }
        let cycle = Namespace::new(2, b"\x06AAAABBBB\x06BBBBAAAA").unwrap();
        assert_eq!(cycle.number(Path::ROOT, b"AAAA"), None);
        let mut data = S5.to_vec();
        for _ in 0..=DEPTH {
            data = package(0x10, &[b"\\\0".as_slice(), &data].concat());
        }
        assert!(Namespace::new(2, &data).is_none());
        assert!(Namespace::new(2, &[0xa3; MAX_TERMS + 1]).is_none());
        assert!(Namespace::new(2, b"\x08\x2f\xff").is_none());
        let mut ns = Namespace::new(2, S5).unwrap();
        for _ in 0..16 { ns.load(b"\xa3").unwrap(); }
        assert!(ns.load(b"\xa3").is_none());
    }
}
