//! Modern PCI transport, split virtqueue, one synchronous fenced command.
use crate::pci::{
    self,
    device::{wait, Bar, Dma, Function, Result},
};
use core::sync::atomic::{fence, Ordering};

pub(super) struct Queue {
    function: Function,
    common: Bar,
    notify: Bar,
    multiplier: usize,
    door: usize,
    pub device: Bar,
    ring: Dma,
    packet: Dma,
    index: u16,
    serial: u64,
    pub features: u32,
}

impl Queue {
    pub fn discover() -> Result<Self> {
        let mut functions = alloc::vec::Vec::new();
        pci::enumerate(|b, s, f, id, class| {
            // Secondary GPU only: never reset the firmware VGA console.
            if id == 0x1050_1af4 && class >> 16 == 0x0380 {
                functions.push(Function(b, s, f))
            }
        });
        let &[function] = functions.as_slice() else {
            return Err("Need one secondary virtio-gpu-pci (1af4:1050)");
        };
        let Function(b, s, f) = function;
        let cfg = |off| pci::read(b, s, f, off);
        let mut regs = [None; 6];
        let mut caps = [None; 5];
        let mut p = cfg(0x34) as u8 & !3;
        let mut multiplier = 0;
        for _ in 0..48 {
            if p < 0x40 {
                break;
            }
            let h = cfg(p);
            let kind = (h >> 24) as usize;
            if h as u8 == 9 && matches!(kind, 1 | 2 | 4) {
                let min = if kind == 2 { 20 } else { 16 };
                if ((h >> 16) as u8) < min || p as usize + min as usize > 256 {
                    return Err("short PCI capability");
                }
                let index = cfg(p + 4) as u8 as usize;
                let slot = regs.get_mut(index).ok_or("invalid capability BAR")?;
                let bar = match *slot {
                    Some(bar) => bar,
                    None => {
                        let bar = function.memory_bar(index as u8)?;
                        *slot = Some(bar);
                        bar
                    }
                };
                let region = bar.region(cfg(p + 8) as usize, cfg(p + 12) as usize)?;
                let required = match kind {
                    1 => 56,
                    2 => 2,
                    _ => 16,
                };
                if !region.contains(0, required) {
                    return Err("short virtio register region");
                }
                caps[kind] = Some(region);
                if kind == 2 {
                    multiplier = cfg(p + 16) as usize;
                }
            }
            p = (h >> 8) as u8 & !3;
        }
        Ok(Self {
            function,
            common: caps[1].ok_or("no common cfg")?,
            notify: caps[2].ok_or("no notify cfg")?,
            device: caps[4].ok_or("no device cfg")?,
            multiplier,
            door: 0,
            ring: Dma::new(true)?,
            packet: Dma::new(true)?,
            index: 0,
            serial: 0,
            features: 0,
        })
    }
    pub fn reset(&self) -> Result<()> {
        self.common.set_byte(20, 0);
        let result = wait(50, || self.common.byte(20) == 0);
        self.function.stop_dma();
        result
    }
    pub fn start(&mut self) -> Result<()> {
        self.reset()?;
        self.function.enable();
        let c = self.common;
        c.set_byte(20, 3);
        c.put(0, 1);
        if c.get(4) & 1 == 0 {
            return Err("VirtIO 1 required");
        }
        c.put(0, 0);
        self.features = c.get(4) & 3; // VIRGL and EDID
        c.put(8, 0);
        c.put(12, self.features);
        c.put(8, 1);
        c.put(12, 1);
        c.set_byte(20, 11);
        if c.byte(20) != 11 {
            return Err("features rejected");
        }
        c.set_word(22, 0);
        if c.word(24) < 8 {
            return Err("control queue too small");
        }
        self.door = (c.word(30) as usize)
            .checked_mul(self.multiplier)
            .ok_or("bad notify offset")?;
        if self.door % 2 != 0 || !self.notify.contains(self.door, 2) {
            return Err("bad notify register");
        }
        for i in 0..1024 {
            self.ring.put(i, 0)
        }
        self.index = 0;
        let base = self.ring.addr();
        c.set_word(24, 8);
        c.put64(32, base);
        c.put64(40, base + 128);
        c.put64(48, base + 256);
        c.set_word(28, 1);
        c.set_byte(20, 15);
        Ok(())
    }
    pub fn cmd(
        &mut self,
        op: u32,
        ctx: u32,
        args: &[u32],
        expect: u32,
        min_bytes: usize,
    ) -> Result<()> {
        let len = 24 + 4 * args.len();
        if len > 2048 {
            return Err("GPU packet too large");
        }
        self.serial = self.serial.wrapping_add(1);
        let p = &self.packet;
        p.put(0, op);
        p.put(1, 1);
        p.put64(2, self.serial);
        p.put(4, ctx);
        p.put(5, 0);
        for (i, &word) in args.iter().enumerate() {
            p.put(i + 6, word);
        }
        let q = &self.ring;
        q.put64(0, p.addr());
        q.put(2, len as u32);
        q.put(3, 0x0001_0001);
        q.put64(4, p.addr() + 2048);
        q.put(6, 2048);
        q.put(7, 2);
        // All eight avail entries refer to descriptor zero.
        let next = self.index.wrapping_add(1);
        fence(Ordering::SeqCst);
        q.put(32, (u32::from(next) << 16) | 1); // NO_INTERRUPT
        fence(Ordering::SeqCst);
        self.notify.set_word(self.door, 0);
        wait(100, || q.get(64) >> 16 == u32::from(next))?;
        fence(Ordering::SeqCst);
        let used = 65 + 2 * usize::from(self.index % 8);
        self.index = next;
        if q.get(used) != 0
            || !(min_bytes..=2048).contains(&(q.get(used + 1) as usize))
            || self.response(0) != expect
            || self.response(1) & 1 == 0
            || self.response(2) != self.serial as u32
            || self.response(3) != (self.serial >> 32) as u32
        {
            return Err("GPU control response rejected");
        }
        Ok(())
    }
    pub fn response(&self, word: usize) -> u32 {
        self.packet.get(512 + word)
    }
}
