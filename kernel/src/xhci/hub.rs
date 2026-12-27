//! One downstream level of USB 2.0 hubs, at most fifteen addressable ports.
use super::{log_error, timer, Host, Result};

const C_CONNECTION: u32 = 1 << 16;
const C_ENABLE: u32 = 1 << 17;
const C_RESET: u32 = 1 << 20;

fn stable(status: u32) -> bool {
    status & (0x1f_0000 | 0x1f) == 3
}

impl Host {
    pub(super) fn hub_descriptor(&mut self, s: usize, packet: u16) -> Result<()> {
        let hub = self.devices[s].as_ref().unwrap();
        if hub.parent != 0 || hub.speed == 4 || packet > 16 {
            return Err("unsupported hub depth, speed or endpoint");
        }
        self.control(s, 6, 0xa0, 0x2900, 0, 7)?;
        let buf = &self.devices[s].as_ref().unwrap().buf;
        let prefix = [buf.get(0), buf.get(1) & 0x00ff_ffff];
        let length = prefix[0] as u8;
        let ports = (prefix[0] >> 16) as u8;
        if (prefix[0] >> 8) as u8 != 0x29 || !crate::usb::descriptors::hub(length, ports, packet) {
            return Err("unsupported hub descriptor");
        }
        self.control(s, 6, 0xa0, 0x2900, 0, length.into())?;
        let d = self.devices[s].as_mut().unwrap();
        if [d.buf.get(0), d.buf.get(1) & 0x00ff_ffff] != prefix {
            return Err("inconsistent hub descriptor");
        }
        let power = (prefix[1] >> 8) as u8;
        d.hub_ports = ports;
        d.changed = u16::MAX;
        for p in 1..=ports {
            self.control(s, 3, 0x23, 8, p.into(), 0)?;
        }
        self.devices[s].as_mut().unwrap().power_ready =
            timer::ticks() + 1 + u64::from(power).div_ceil(5);
        Ok(())
    }

    fn port_status(&mut self, hub: usize, p: u8) -> Result<u32> {
        self.check_monitor(hub)?;
        self.control(hub, 0, 0xa3, 0, p.into(), 4)?;
        // A failed notification can arrive during the control transfer.
        self.check_monitor(hub)?;
        Ok(self.devices[hub].as_ref().unwrap().buf.get(0))
    }

    fn check_monitor(&self, hub: usize) -> Result<()> {
        if self.devices[hub]
            .as_ref()
            .is_some_and(|d| d.hub_ports != 0 && d.pending[0] != 0)
        {
            Ok(())
        } else {
            Err("hub notification endpoint stopped")
        }
    }

    /// A root port with CCS set can still contain a replaced downstream
    /// disk. GET_STATUS observes sticky changes without acknowledging them.
    pub(super) fn check_parent(&mut self, slot: usize) -> Result<()> {
        let d = self.devices[slot].as_ref().ok_or("USB device removed")?;
        let (hub, p) = (d.parent, d.downstream);
        if hub == 0 {
            return Ok(());
        }
        let status = self.port_status(hub, p)?;
        if !stable(status) {
            self.devices[hub].as_mut().unwrap().changed |= 1 << p;
            return Err("USB hub port changed");
        }
        Ok(())
    }

    pub(super) fn service_hub(&mut self, s: usize) -> Result<()> {
        self.check_monitor(s)?;
        let d = self.devices[s].as_mut().unwrap();
        let ports = d.hub_ports;
        let root = d.port;
        let changed = core::mem::take(&mut d.changed);
        for p in 1..=ports {
            if changed & (1 << p) == 0 {
                continue;
            }
            let status = self.port_status(s, p)?;
            for bit in 0..5 {
                if status & (1 << (16 + bit)) != 0 {
                    self.control(s, 1, 0x23, 16 + bit, p.into(), 0)?;
                }
            }
            if let Some(child) = self.devices.iter().position(|v| {
                v.as_ref()
                    .is_some_and(|d| d.parent == s && d.downstream == p)
            }) {
                if stable(status) {
                    continue;
                }
                self.detach(child)?;
                log_error("hub device removed");
            } else if status & C_CONNECTION == 0 && status & 2 != 0 {
                continue;
            }
            if status & 1 == 0 {
                continue;
            }
            self.control(s, 3, 0x23, 4, p.into(), 0)?;
            let start = timer::ticks();
            let mut active = None;
            for _ in 0..64 {
                let tick = timer::ticks();
                super::wait(3, || timer::ticks() != tick)?;
                let next = self.port_status(s, p)?;
                if next & C_CONNECTION != 0 {
                    self.devices[s].as_mut().unwrap().changed |= 1 << p;
                    break;
                }
                if next & 1 == 0 {
                    break;
                }
                if next & (C_RESET | 0x1f) == C_RESET | 3 {
                    active = Some(next);
                    break;
                }
                if timer::ticks() - start > 50 {
                    break;
                }
            }
            if let Some(state) = active {
                // Reset can raise both C_PORT_RESET and C_PORT_ENABLE.
                // Acknowledge only observed transitions, then verify the
                // port again without consuming a replacement's connection.
                if state & C_ENABLE != 0 {
                    self.control(s, 1, 0x23, 17, p.into(), 0)?;
                }
                self.control(s, 1, 0x23, 20, p.into(), 0)?;
                let ready = self.port_status(s, p)?;
                if !stable(ready) || (state ^ ready) & 0x600 != 0 {
                    self.devices[s].as_mut().unwrap().changed |= 1 << p;
                    continue;
                }
                let speed = if state & (1 << 10) != 0 {
                    3
                } else if state & (1 << 9) != 0 {
                    2
                } else {
                    1
                };
                if let Err(e) = self.add_slot(root, s, p, speed) {
                    log_error(e);
                    if !self.engine.live() {
                        return Err(e);
                    }
                }
            } else {
                log_error("hub port reset did not enable");
            }
        }
        self.check_monitor(s)
    }

    /// Persistent Live selection runs before the desktop input loop.
    /// Include hubs in that single decision, even if they are still in
    /// their power-on delay when the other disks finish discovery.
    pub(super) fn settle_hubs(&mut self) -> Result<()> {
        let Some(deadline) = self
            .devices
            .iter()
            .flatten()
            .filter(|d| d.hub_ports != 0)
            .map(|d| d.power_ready)
            .max()
        else {
            return Ok(());
        };
        super::wait(55, || timer::ticks() >= deadline)?;
        if !self.connected() {
            return Err("xHCI offline");
        }
        for s in 1..self.devices.len() {
            if self.devices[s].as_ref().is_some_and(|d| d.hub_ports != 0) {
                self.service_hub(s)?;
            }
        }
        Ok(())
    }
}
