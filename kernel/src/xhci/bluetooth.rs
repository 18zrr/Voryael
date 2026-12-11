//! Bluetooth Core Vol 4 Part B, legacy USB command and event endpoints.
mod discovery;
use super::{Device, Host, Kind, Result, HOST, IOC};
pub(super) use discovery::Discovery;

impl Host {
    pub(super) fn service_bluetooth(&mut self, slot: usize, now: u64) {
        let d = self.devices[slot].as_mut().unwrap();
        let Some((opcode, params)) = d.discovery.next_command(now) else {
            return;
        };
        let len = 3 + params.len();
        // Dedicated class OUT data and interrupt IN buffers never overlap.
        let buf = unsafe { core::slice::from_raw_parts_mut(d.buf.ptr().add(512), len) };
        buf[..2].copy_from_slice(&opcode.to_le_bytes());
        buf[2] = params.len() as u8;
        buf[3..].copy_from_slice(params);
        let setup = u64::from_le_bytes([0x20, 0, 0, 0, 0, 0, len as u8, 0]);
        d.ep0.push(setup, 8, 2 << 10 | 1 << 6 | 2 << 16);
        d.ep0.push(d.buf.addr() + 512, len as u32, 3 << 10);
        let last = d.ep0.push(0, 0, 4 << 10 | IOC | 1 << 16);
        self.b.put(self.db + slot * 4, 1);
        if self.completion(32, last, slot, 1).is_err() {
            self.devices[slot].as_mut().unwrap().discovery.fail();
        }
    }

    fn hci_device(&mut self) -> Result<&mut Device> {
        if !self.live {
            return Err("No USB HCI controller");
        }
        let mut devices = self
            .devices
            .iter_mut()
            .flatten()
            .filter(|d| d.interface.kind == Kind::Bluetooth);
        let d = devices.next().ok_or("No USB HCI controller")?;
        if devices.next().is_some() {
            return Err("Multiple HCI controllers");
        }
        Ok(d)
    }
}

pub(crate) fn status() -> (&'static str, u32, bool) {
    let mut host = HOST.lock();
    match host
        .as_mut()
        .ok_or("No USB HCI controller")
        .and_then(Host::hci_device)
    {
        Ok(d) => (
            d.discovery.status(),
            d.discovery.reports,
            d.discovery.can_scan(),
        ),
        Err(e) => (e, 0, false),
    }
}

pub(crate) fn scan() -> Result<()> {
    HOST.lock()
        .as_mut()
        .ok_or("No USB HCI controller")?
        .hci_device()?
        .discovery
        .request()
}
