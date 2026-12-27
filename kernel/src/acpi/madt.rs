//! ACPI 6.5 §5.2.12. Only enabled processors are eligible for startup.
use crate::{diagnostics as log, sync::SpinLock};

pub const LIMIT: usize = 64;

#[derive(Clone, Copy)]
pub struct Topology {
    pub base: u64,
    pub io: Option<u32>,
    pub isa: [(u32, u16); 16],
    processors: [(u32, u32); LIMIT],
    count: usize,
}

impl Topology {
    pub(crate) fn count(&self) -> usize { self.count }

    pub fn contains(&self, uid: u32, apic: u32) -> bool {
        self.processors[..self.count].contains(&(uid, apic))
    }
}

pub static TOPOLOGY: SpinLock<Option<Topology>> = SpinLock::new(None);

fn word(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

pub(super) fn parse(table: &[u8]) -> Option<Topology> {
    let mut result = Topology {
        base: word(table, 36)?.into(),
        io: None,
        isa: core::array::from_fn(|irq| (irq as u32, 0)),
        processors: [(0, 0); LIMIT],
        count: 0,
    };
    let mut data = table.get(44..)?;
    let mut valid = true;
    let mut seen = 0u16;
    while !data.is_empty() {
        let length = *data.get(1)? as usize;
        if length < 2 {
            return None;
        }
        let record = data.get(..length)?;
        data = &data[length..];
        let (uid, apic, flags) = match record[0] {
            1 => {
                // Only a single GSI-zero controller is needed for ISA.
                if word(record, 8)? == 0 {
                    valid &= result.io.replace(word(record, 4)?).is_none();
                }
                continue;
            }
            2 => {
                let source = *record.get(3)? as usize;
                let flags = u16::from_le_bytes(record.get(8..10)?.try_into().ok()?);
                if record[2] != 0 || source >= 16 || seen & (1 << source) != 0
                    || flags & !15 != 0 || flags & 3 == 2 || flags & 12 == 8
                {
                    valid = false;
                } else {
                    seen |= 1 << source;
                    result.isa[source] = (word(record, 4)?, flags);
                }
                continue;
            }
            0 => (
                *record.get(2)? as u32,
                *record.get(3)? as u32,
                word(record, 4)?,
            ),
            9 => (word(record, 12)?, word(record, 4)?, word(record, 8)?),
            5 => {
                result.base = u64::from_le_bytes(record.get(4..12)?.try_into().ok()?);
                continue;
            }
            _ => continue,
        };
        if flags & 1 == 0 {
            continue;
        }
        if result.processors[..result.count]
            .iter()
            .any(|&(u, a)| u == uid || a == apic)
        {
            return None;
        }
        *result.processors.get_mut(result.count)? = (uid, apic);
        result.count += 1;
    }
    if !valid { result.io = None; }
    Some(result)
}

pub(super) fn install(topology: Topology) {
    log::serial_puts("[acpi] MADT enabled=");
    log::serial_put_dec(topology.count as u64);
    log::serial_puts("\n");
    *TOPOLOGY.lock() = Some(topology);
}
