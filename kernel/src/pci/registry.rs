//! Built-in driver lifecycle, keyed by complete segment-zero BDF. Probing
//! and hardware shutdown stay with the owner, never under the registry lock.
use super::device::Function;
use crate::{diagnostics, sync::SpinLock};
use alloc::vec::Vec;

#[derive(Clone, Copy)]
struct Record {
    dev: Function,
    ids: u32,
    class: u32,
    master: bool,
    vector: Option<u8>,
    starts: usize,
    removed: bool,
}

struct Inventory {
    devices: Vec<Record>,
    incomplete: bool,
    bootstrap: bool,
}

static DEVICES: SpinLock<Inventory> = SpinLock::new(Inventory {
    devices: Vec::new(), incomplete: false, bootstrap: false,
});

impl Inventory {
    fn index(&self, dev: Function) -> Result<usize, usize> {
        self.devices.binary_search_by_key(&dev, |r| r.dev)
    }

    fn lookup(&mut self, dev: Function) -> Option<&mut Record> {
        let i = self.index(dev).ok()?;
        self.devices.get_mut(i)
    }
}

pub(super) fn discover(dev: Function, ids: u32, class: u32) {
    let mut list = DEVICES.lock();
    let Err(index) = list.index(dev) else { return };
    if list.devices.try_reserve(1).is_err() {
        let warn = !core::mem::replace(&mut list.incomplete, true);
        drop(list);
        if warn { diagnostics::serial_puts("[pci] inventory incomplete, using live scans\n"); }
        return;
    }
    list.devices.insert(index, Record { dev, ids, class, master: false, vector: None, starts: 0, removed: false });
}

/// Reuse a BDF's record only for its original driver. The caller separately
/// checks the subsystem, BARs and adapter address before enabling DMA.
pub(super) fn admit(dev: Function, ids: u32, class: u32) -> bool {
    discover(dev, ids, class);
    let mut list = DEVICES.lock();
    let Some(r) = list.lookup(dev) else { return false };
    if r.ids != ids || r.class != class || r.master { return false; }
    r.removed = false;
    true
}

pub(super) fn removed(dev: Function) {
    if let Some(r) = DEVICES.lock().lookup(dev) {
        debug_assert!(!r.master && r.vector.is_none());
        r.removed = true;
    }
}

pub(super) fn set_bootstrap(active: bool) {
    DEVICES.lock().bootstrap = active;
}

/// During single-owner startup, avoid repeating an 8192-slot configuration
/// scan for every built-in driver. Check identities again before calling
/// a probe, and never run driver code under the inventory lock.
pub(super) fn visit_boot(visit: &mut impl FnMut(u8, u8, u8, u32, u32)) -> bool {
    let count = {
        let list = DEVICES.lock();
        if !list.bootstrap || list.incomplete { return false; }
        list.devices.len()
    };
    for index in 0..count {
        let Record { dev: Function(b, s, f), ids, class, .. } = DEVICES.lock().devices[index];
        if super::read(b, s, f, 0) == ids && super::read(b, s, f, 8) == class {
            visit(b, s, f, ids, class);
        }
    }
    true
}

fn name(ids: u32, class: u32) -> Option<&'static str> {
    Some(match class >> 8 {
        0x010802 => "NVMe",
        0x010601 => "AHCI",
        0x0c0330 => "xHCI",
        0x0c0300 => "UHCI",
        _ if ids == 0x1110_1af4 => "ivshmem",
        _ if ids as u16 == 0x1af4 => "VirtIO",
        _ if class >> 16 == 0x0200 => "Ethernet",
        _ if class >> 16 == 0x0280 => "WLAN",
        _ => return None,
    })
}

pub(crate) fn master(dev: Function, enabled: bool) {
    if let Some(r) = DEVICES.lock().lookup(dev) {
        if enabled && !r.master { r.starts = r.starts.saturating_add(1); }
        r.master = enabled;
        r.vector = None;
    }
}

pub(super) fn route(dev: Function, vector: u8) {
    crate::diagnostics::trace::record(crate::diagnostics::trace::Event::Route, vector.into());
    if let Some(r) = DEVICES.lock().lookup(dev) {
        r.vector = Some(vector);
    }
}

pub(crate) fn report() {
    // Shell discovery and reporting both run on the BSP. Copy a record at
    // a time, keeping serial and console work outside the critical section.
    let count = DEVICES.lock().devices.len();
    for i in 0..count {
        let r = DEVICES.lock().devices[i];
        let Some(name) = name(r.ids, r.class) else { continue };
        let Function(b,s,f) = r.dev;
        diagnostics::record(format_args!(
            "[driver] {b:02x}:{s:02x}.{f} {name} master={} starts={} vector={:?}{}\n",
            r.master, r.starts, r.vector, if r.removed { " removed" } else { "" }), true);
    }
    let (claims, pages, tables) = super::mmio::counts();
    diagnostics::record(format_args!(
        "[pci] inventory={count} MMIO claims={claims} pages={pages} tables={tables}\n"), true);
}
