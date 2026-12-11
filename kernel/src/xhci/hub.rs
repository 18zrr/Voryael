//! One downstream level of USB 2.0 hubs, at most fifteen addressable ports.
use super::{log_error, timer, Host, Result};

impl Host {
    pub(super) fn hub_descriptor(&mut self, s: usize, packet: u16) -> Result<()> {
        let hub = self.devices[s].as_ref().unwrap();
        if hub.parent != 0 || hub.speed == 4 || packet > 16 {
            return Err("unsupported hub depth, speed or endpoint");
        }
        self.control(s, 6, 0xa0, 0x2900, 0, 9)?;
        let d = self.devices[s].as_mut().unwrap();
        let header = d.buf.get(0);
        let ports = (header >> 16) as u8;
        if ((header >> 8) & 255) != 0x29 || !(1..=15).contains(&ports) {
            return Err("unsupported hub descriptor");
        }
        let power = unsafe { *d.buf.ptr().add(5) };
        d.hub_ports = ports;
        d.changed = u16::MAX;
        for p in 1..=ports {
            self.control(s, 3, 0x23, 8, p.into(), 0)?;
        }
        self.devices[s].as_mut().unwrap().power_ready =
            timer::ticks() + 1 + u64::from(power).div_ceil(5);
        Ok(())
    }

    pub(super) fn service_hub(&mut self, s: usize) -> Result<()> {
        let d = self.devices[s].as_mut().unwrap();
        let ports = d.hub_ports;
        let root = d.port;
        let changed = core::mem::take(&mut d.changed);
        for p in 1..=ports {
            if changed & (1 << p) == 0 {
                continue;
            }
            self.control(s, 0, 0xa3, 0, p.into(), 4)?;
            let status = self.devices[s].as_ref().unwrap().buf.get(0);
            for bit in 0..5 {
                if status & (1 << (16 + bit)) != 0 {
                    self.control(s, 1, 0x23, 16 + bit, p.into(), 0)?;
                }
            }
            if let Some(child) = self.devices.iter().position(|v| {
                v.as_ref()
                    .is_some_and(|d| d.parent == s && d.downstream == p)
            }) {
                if status & 1 != 0 && status & (1 << 16) == 0 {
                    continue;
                }
                self.detach(child)?;
                log_error("hub device removed");
            } else if status & (1 << 16) == 0 && status & 2 != 0 {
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
                self.control(s, 0, 0xa3, 0, p.into(), 4)?;
                let next = self.devices[s].as_ref().unwrap().buf.get(0);
                if next & 1 == 0 {
                    break;
                }
                if next & 0x13 == 3 {
                    active = Some(next);
                    break;
                }
                if timer::ticks() - start > 50 {
                    break;
                }
            }
            if let Some(state) = active {
                self.control(s, 1, 0x23, 20, p.into(), 0)?;
                let speed = if state & (1 << 10) != 0 {
                    3
                } else if state & (1 << 9) != 0 {
                    2
                } else {
                    1
                };
                if let Err(e) = self.add_slot(root, s, p, speed) {
                    log_error(e);
                    if !self.live {
                        return Err(e);
                    }
                }
            } else {
                log_error("hub port reset did not enable");
            }
        }
        Ok(())
    }
}
