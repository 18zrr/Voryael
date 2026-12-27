//! Modern VirtIO-Net, adapted from RustOS virtio_net.rs and virtio/mod.rs.
//! SPDX-License-Identifier: GPL-2.0-or-later
use super::NetDevice;
use crate::pci::{
    device::{wait, Bar, Function, Result},
    dma::DmaBuffer,
};
use core::sync::atomic::{fence, Ordering};

const MAC: u32 = 1 << 5;
const STATUS: u32 = 1 << 16;
const HDR: usize = 12;
const BUF: usize = 2048;
const MAX: usize = 128;

struct Queue {
    ring: DmaBuffer,
    mem: DmaBuffer,
    door: Bar,
    off: usize,
    index: u16,
    size: u16,
    avail: u16,
    used: u16,
    dirty: bool,
    notifications: u64,
    // A bit is set iff the device owns that descriptor. No indirect chains.
    owned: u128,
}

impl Queue {
    fn setup(func: Function, c: Bar, notify: Bar, mul: usize, index: u16) -> Result<Self> {
        c.set_word(22, index);
        let size = c.word(24).min(MAX as u16);
        if size < 2 || !size.is_power_of_two() || c.word(28) != 0 {
            return Err("invalid queue size/state");
        }
        let off = (c.word(30) as usize)
            .checked_mul(mul)
            .ok_or("notify overflow")?;
        if off % 2 != 0 || !notify.contains(off, 2) {
            return Err("invalid notify register");
        }
        let ring = DmaBuffer::for_device(func, 8192).ok_or("queue allocation")?;
        let mem = DmaBuffer::for_device(func, size as usize * BUF).ok_or("packet allocation")?;
        c.set_word(24, size);
        c.put64(32, ring.phys());
        c.put64(40, ring.phys() + 16 * size as u64);
        c.put64(48, ring.phys() + 4096);
        c.set_word(26, u16::MAX);
        ring.write::<u16>(16 * size as usize, 1); // suppress until MSI-X is confirmed
        Ok(Self {
            ring,
            mem,
            door: notify,
            off,
            index,
            size,
            avail: 0,
            used: 0,
            dirty: false,
            notifications: 0,
            owned: 0,
        })
    }
    fn submit(&mut self, slot: usize, len: usize) {
        let d = slot * 16;
        self.ring.write(d, self.mem.phys() + (slot * BUF) as u64);
        self.ring.write(d + 8, len as u32);
        self.ring
            .write::<u32>(d + 12, if self.index == 0 { 2 } else { 0 });
        let av = 16 * self.size as usize;
        self.ring
            .write(av + 4 + 2 * (self.avail % self.size) as usize, slot as u16);
        self.owned |= 1u128 << slot;
        fence(Ordering::Release);
        self.avail = self.avail.wrapping_add(1);
        self.ring.write(av + 2, self.avail);
        self.dirty = true;
    }
    fn notify(&mut self) {
        if !self.dirty { return; }
        self.dirty = false;
        self.notifications = self.notifications.wrapping_add(1);
        fence(Ordering::SeqCst);
        self.door.set_word(self.off, self.index);
    }
    fn complete(&mut self) -> Result<Option<(usize, usize)>> {
        let diff = self.ring.read::<u16>(4098).wrapping_sub(self.used);
        if diff == 0 {
            return Ok(None);
        }
        if diff as u32 > self.owned.count_ones() {
            return Err("used index overrun");
        }
        fence(Ordering::Acquire);
        let off = 4100 + 8 * (self.used % self.size) as usize;
        let id = self.ring.read::<u32>(off) as usize;
        let len = self.ring.read::<u32>(off + 4) as usize;
        if id >= self.size as usize || self.owned & (1u128 << id) == 0 || len > BUF {
            return Err("invalid completion");
        }
        self.owned &= !(1u128 << id);
        self.used = self.used.wrapping_add(1);
        Ok(Some((id, len)))
    }
}

pub(super) struct Virtio {
    func: Function,
    common: Bar,
    device: Bar,
    mac: [u8; 6],
    status: bool,
    rx: Queue,
    tx: Queue,
    failed: bool,
}

impl Virtio {
    pub fn probe(func: Function, expected: Option<[u8; 6]>) -> Result<Self> {
        func.power_up()?;
        let (c, n, d, m) = crate::display::queue::Queue::regions(func, 8)?;
        c.set_byte(20, 0);
        wait(50, || c.byte(20) == 0)?;
        func.stop_and_drain()?;
        c.set_byte(20, 1);
        c.set_byte(20, 3);
        let high = crate::display::queue::Queue::platform(c)?;
        c.put(0, 0);
        let features = c.get(4) & (MAC | STATUS);
        if features & MAC == 0 {
            return Err("missing MAC");
        }
        c.put(8, 0);
        c.put(12, features);
        c.put(8, 1);
        c.put(12, high);
        c.set_byte(20, 11);
        if c.byte(20) != 11 {
            return Err("VirtIO features rejected");
        }
        let generation = c.byte(21);
        let mac = core::array::from_fn(|i| d.byte(i));
        if c.byte(21) != generation || !super::valid_mac(mac) {
            return Err("invalid MAC");
        }
        if expected.is_some_and(|previous| previous != mac) { return Err("MAC address changed"); }
        let mut rx = Queue::setup(func, c, n, m, 0)?;
        let tx = Queue::setup(func, c, n, m, 1)?;
        // All fallible allocation and feature negotiation precedes bus mastering.
        func.enable();
        if func.msix(None, super::VECTOR).is_some() {
            c.set_word(16, 0); // link changes
            c.set_word(22, 0);
            c.set_word(26, 0);
            if c.word(26) == 0 {
                rx.ring.write::<u16>(16 * rx.size as usize, 0);
                crate::diagnostics::serial_puts("[virtio-net] RX MSI-X\n");
            }
            // TX is reaped on demand. No IRQ per transmitted packet.
        }
        for i in 0..rx.size {
            rx.submit(i as usize, BUF)
        }
        for index in 0..2 {
            c.set_word(22, index);
            c.set_word(28, 1);
        }
        c.set_byte(20, 15);
        rx.notify();
        Ok(Self {
            func,
            common: c,
            device: d,
            mac,
            status: features & STATUS != 0,
            rx,
            tx,
            failed: false,
        })
    }
    fn fail(&mut self) {
        self.failed = true;
        self.common.set_byte(20, 128);
        self.func.stop_dma();
        crate::diagnostics::serial_puts("[virtio-net] invalid completion, DMA stopped\n");
    }
}

impl NetDevice for Virtio {
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn driver(&self) -> &'static str {
        "virtio-net"
    }
    fn link_up(&self) -> bool {
        !self.failed && self.common.byte(20) == 15 && (!self.status || self.device.word(6) & 1 != 0)
    }
    fn tx_ready(&mut self) -> bool {
        if self.failed {
            return false;
        }
        loop {
            match self.tx.complete() {
                Ok(Some(_)) => continue,
                Ok(None) => return self.tx.owned.trailing_ones() < self.tx.size as u32,
                Err(_) => {
                    self.fail();
                    return false;
                }
            }
        }
    }
    fn transmit(&mut self, frame: &[u8]) -> bool {
        let slot = self.tx.owned.trailing_ones() as usize;
        if slot >= self.tx.size as usize || frame.len() > BUF - HDR {
            return false;
        }
        self.tx.mem.store(slot * BUF, &[0; HDR]);
        self.tx.mem.store(slot * BUF + HDR, frame);
        self.tx.submit(slot, HDR + frame.len());
        true
    }
    fn receive(&mut self, out: &mut [u8]) -> Option<usize> {
        let (id, n) = match self.rx.complete() {
            Ok(v) => v?,
            Err(_) => {
                self.fail();
                return None;
            }
        };
        let len = n
            .checked_sub(HDR)
            .filter(|&n| (14..=out.len()).contains(&n));
        if let Some(len) = len {
            self.rx.mem.load(id * BUF + HDR, &mut out[..len]);
        }
        self.rx.submit(id, BUF);
        if len.is_none() { super::notify(); }
        len
    }
    fn flush_queues(&mut self) {
        if self.failed { return; }
        self.rx.notify();
        self.tx.notify();
    }
    fn notifications(&self) -> Option<(u64, u64)> {
        Some((self.rx.notifications, self.tx.notifications))
    }
    fn shutdown(&mut self) -> Result<()> {
        self.failed = true;
        self.common.set_byte(20, 0);
        // A posted status write alone does not return the descriptor chains.
        let reset = wait(50, || self.common.byte(20) == 0);
        self.func.stop_and_drain()?;
        reset
    }
}
