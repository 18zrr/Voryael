//! Shared modern PCI transport: fenced GPU commands or input event buffers.
use crate::pci::{
    self,
    device::{wait, Bar, Dma, Function, Identity, Result},
};
use core::sync::atomic::{fence, Ordering};

pub(crate) struct Queue {
    pub(crate) identity: Identity,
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
        let mut function = None;
        let mut multiple = false;
        pci::enumerate(|b, s, f, id, class| {
            // Secondary GPU only: never reset the firmware VGA console.
            if id == 0x1050_1af4 && class >> 16 == 0x0380 {
                multiple |= function.replace(Function(b, s, f)).is_some();
            }
        });
        let Some(function) = function.filter(|_| !multiple) else {
            return Err("Need one secondary virtio-gpu-pci (1af4:1050)");
        };
        let identity = Identity::read(function).ok_or("GPU unavailable")?;
        if identity.ids != 0x1050_1af4 || identity.class >> 16 != 0x0380 {
            return Err("GPU changed");
        }
        Self::open(identity)
    }

    pub fn open(identity: Identity) -> Result<Self> {
        if !identity.present() { return Err("VirtIO endpoint changed"); }
        let function = identity.function;
        function.power_up()?;
        function.stop_and_drain()?;
        let (common,notify,device,multiplier) = Self::regions(function,16)?;
        if !identity.memory_enabled() { return Err("VirtIO BAR changed"); }
        // Avoid issuing even temporary DMA grants to a bypass device.
        // Recheck after reset and ACKNOWLEDGE at the negotiation boundary.
        if pci::iommu::active() {
            let selector = common.get(0);
            let offered = Self::platform(common);
            common.put(0, selector);
            offered?;
        }
        Ok(Self {
            identity,common,notify,device,multiplier,
            door: 0,
            ring: Dma::new(function, true)?,
            packet: Dma::new(function, true)?,
            index: 0,
            serial: 0,
            features: 0,
        })
    }

    /// Negotiate VERSION_1 and ACCESS_PLATFORM consistently for GPU, input
    /// and Ethernet. Refuse DMA bypass whenever translation is active.
    pub(crate) fn platform(common: Bar) -> Result<u32> {
        common.put(0, 1);
        let high = common.get(4) & 3;
        if high & 1 == 0 { return Err("VirtIO 1 required"); }
        if pci::iommu::active() && high & 2 == 0 {
            return Err("VirtIO ACCESS_PLATFORM required for DMA isolation");
        }
        Ok(high)
    }

    /// Validated modern PCI capability regions shared by GPU, input and net.
    pub(crate) fn regions(function: Function, device_len: usize) -> Result<(Bar,Bar,Bar,usize)> {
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
                    _ => device_len,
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
        Ok((caps[1].ok_or("no common cfg")?, caps[2].ok_or("no notify cfg")?,
            caps[4].ok_or("no device cfg")?, multiplier))
    }
    pub fn reset(&self) -> Result<()> {
        if !self.identity.memory_enabled() {
            // A disabled decoder prevents acknowledging reset, but PCI
            // mastering can still be stopped on the original function.
            self.identity.drain();
            return Err("VirtIO endpoint changed before reset");
        }
        self.common.set_byte(20, 0);
        let result = wait(50, || self.common.byte(20) == 0);
        if !self.identity.drain() { return Err("VirtIO PCI drain failed"); }
        result
    }
    pub fn start(&mut self) -> Result<()> {
        self.configure(8, 3)
    }
    fn configure(&mut self, count: u16, features: u32) -> Result<()> {
        self.reset()?;
        let c = self.common;
        c.set_byte(20, 1);
        c.set_byte(20, 3);
        let high = Self::platform(c)?;
        c.put(0, 0);
        self.features = c.get(4) & features;
        c.put(8, 0);
        c.put(12, self.features);
        c.put(8, 1);
        c.put(12, high);
        c.set_byte(20, 11);
        if c.byte(20) != 11 {
            return Err("features rejected");
        }
        c.set_word(22, 0);
        if c.word(24) < count || c.word(28) != 0 {
            return Err("invalid VirtIO queue size/state");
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
        c.set_word(24, count);
        c.put64(32, base);
        c.put64(40, base + 16 * u64::from(count));
        c.put64(48, base + 32 * u64::from(count));
        // All fallible validation precedes publication of the descriptors.
        self.identity.start()?;
        c.set_word(28, 1);
        c.set_byte(20, 15);
        Ok(())
    }
    // Queue 0 of virtio-input. 32 descriptors fit a complete four-finger
    // report, including both axes, tracking IDs, slot changes and SYN.
    pub fn start_input(&mut self) -> Result<()> {
        self.configure(32, 0)?;
        for i in 0..32 {
            self.ring.put64(4 * i, self.packet.addr() + 8 * i as u64);
            self.ring.put(4 * i + 2, 8);
            self.ring.put(4 * i + 3, 2);
            if i % 2 == 0 {
                self.ring
                    .put(129 + i / 2, i as u32 | ((i as u32 + 1) << 16));
            }
        }
        self.publish_input();
        Ok(())
    }
    fn publish_input(&self) {
        fence(Ordering::SeqCst);
        self.ring
            .put(128, 1 | (u32::from(self.index.wrapping_add(32)) << 16));
        fence(Ordering::SeqCst);
        self.notify.set_word(self.door, 0);
    }
    pub fn input(&mut self, mut event: impl FnMut(u16, u16, i32)) -> Result<()> {
        let end = (self.ring.get(256) >> 16) as u16;
        if end == self.index {
            return Ok(());
        }
        if end.wrapping_sub(self.index) > 32 {
            return Err("input overrun");
        }
        fence(Ordering::SeqCst);
        let mut seen = 0u32;
        while self.index != end {
            let i = usize::from(self.index % 32);
            let id = self.ring.get(257 + i * 2);
            if id >= 32 || seen & (1 << id) != 0 || self.ring.get(258 + i * 2) != 8 {
                return Err("invalid input completion");
            }
            seen |= 1 << id;
            let header = self.packet.get(id as usize * 2);
            event(
                header as u16,
                (header >> 16) as u16,
                self.packet.get(id as usize * 2 + 1) as i32,
            );
            let pos = 129 + i / 2;
            let shift = (i % 2) * 16;
            self.ring.put(
                pos,
                (self.ring.get(pos) & !(0xffff << shift)) | (id << shift),
            );
            self.index = self.index.wrapping_add(1);
        }
        self.publish_input();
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
