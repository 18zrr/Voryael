//! Built-in driver lifecycle, keyed by complete segment-zero BDF. Probing
//! and hardware shutdown stay with the owner, never under the registry lock.
use super::device::Function;
use crate::sync::SpinLock;

#[derive(Clone, Copy)]
struct Record {
    dev: Function,
    name: &'static str,
    master: bool,
    vector: Option<u8>,
    starts: usize,
}

static DEVICES: SpinLock<[Option<Record>; 64]> = SpinLock::new([None; 64]);

pub(super) fn discover(dev: Function, ids: u32, class: u32) {
    let name = match class >> 8 {
        0x010802 => "NVMe",
        0x010601 => "AHCI",
        0x0c0330 => "xHCI",
        0x0c0300 => "UHCI",
        _ if ids == 0x1110_1af4 => "ivshmem",
        _ if ids as u16 == 0x1af4 => "VirtIO",
        _ if class >> 16 == 0x0200 => "Ethernet",
        _ if class >> 16 == 0x0280 => "WLAN",
        _ => return,
    };
    let mut list = DEVICES.lock();
    if list.iter().flatten().any(|r| r.dev == dev) { return; }
    if let Some(slot) = list.iter_mut().find(|r| r.is_none()) {
        *slot = Some(Record { dev, name, master: false, vector: None, starts: 0 });
    } else {
        crate::diagnostics::serial_puts("[pci] driver inventory full\n");
    }
}

pub(crate) fn master(dev: Function, enabled: bool) {
    if let Some(r) = DEVICES.lock().iter_mut().flatten().find(|r| r.dev == dev) {
        if enabled && !r.master { r.starts = r.starts.saturating_add(1); }
        r.master = enabled;
        r.vector = None;
    }
}

pub(super) fn route(dev: Function, vector: u8) {
    crate::diagnostics::trace::record(crate::diagnostics::trace::Event::Route, vector.into());
    if let Some(r) = DEVICES.lock().iter_mut().flatten().find(|r| r.dev == dev) {
        r.vector = Some(vector);
    }
}

pub(crate) fn report() {
    let snapshot = *DEVICES.lock();
    for r in snapshot.iter().flatten() {
        let Function(b,s,f) = r.dev;
        crate::diagnostics::println(&alloc::format!(
            "[driver] {:02x}:{:02x}.{} {} master={} starts={} vector={:?}",
            b, s, f, r.name, r.master, r.starts, r.vector));
    }
}
