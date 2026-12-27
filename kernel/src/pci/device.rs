//! BSP-owned PCI drivers. BARs have permanent supervisor-only uncached mappings.
use crate::{limine, paging::Frame};
use super::{aperture::Owner, mmio};

pub(crate) type Result<T> = core::result::Result<T, &'static str>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Function(pub u8, pub u8, pub u8);

/// Identity of a type-zero endpoint, including every port and memory
/// decoder. Keep this across an administrative stop or S0 transition:
/// cached MMIO addresses are valid only for the original assignment.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Identity {
    pub(crate) function: Function,
    pub(crate) ids: u32,
    pub(crate) class: u32,
    pub(crate) subsystem: u32,
    pub(crate) bars: [u32; 6],
}

impl Identity {
    pub(crate) fn read(function: Function) -> Option<Self> {
        let ids = function.read(0);
        if ids as u16 == 0xffff || function.word(0xe) as u8 & 0x7f != 0 { return None; }
        Some(Self {
            function, ids, class: function.read(8), subsystem: function.read(0x2c),
            bars: core::array::from_fn(|i| function.read(0x10 + 4 * i as u8)),
        })
    }

    pub(crate) fn present(self) -> bool { Self::read(self.function) == Some(self) }

    pub(crate) fn memory_enabled(self) -> bool {
        self.present() && self.function.word(4) & 2 != 0
    }

    pub(crate) fn memory_mastering(self) -> bool {
        self.present() && self.function.word(4) & 6 == 6
    }

    /// Begin programming a memory device while its PCI master is fenced.
    pub(crate) fn prepare(function: Function, class: u32) -> Result<Self> {
        let endpoint = Self::read(function).filter(|e| e.class >> 8 == class)
            .ok_or("PCI endpoint changed")?;
        function.power_up()?;
        if !endpoint.drain() { return Err("PCI drain failed"); }
        Ok(endpoint)
    }

    /// The caller has stopped the previous engine and prepared all queues.
    pub(crate) fn start(self) -> Result<()> {
        if !self.memory_enabled() { return Err("PCI endpoint unavailable"); }
        self.function.enable();
        if !self.memory_mastering() { return Err("PCI bus master unavailable"); }
        Ok(())
    }

    pub(crate) fn io_enabled(self) -> bool {
        self.present() && self.function.word(4) & 1 != 0
    }

    pub(crate) fn io_mastering(self) -> bool {
        self.present() && self.function.word(4) & 5 == 5
    }

    pub(crate) fn port_conflict(self, base: u16, len: u16) -> bool {
        super::slot::port_conflict(self.ids, self.class, self.subsystem, self.bars, base, len)
    }

    /// Attempt the bus fence even if the device-specific engine failed
    /// to stop. A changed function cannot acknowledge its predecessor.
    pub(crate) fn drain(self) -> bool {
        self.present() && self.function.stop_and_drain().is_ok() && self.present()
    }

    /// Probe a previously assigned I/O BAR with both decoders and bus
    /// mastering disabled. Never reinterpret the high half of a wide BAR.
    pub(crate) fn port_mask(self, index: usize) -> Result<u32> {
        let mut i = 0;
        if index >= self.bars.len() { return Err("invalid port BAR"); }
        while i < index { i += if self.bars[i] & 7 == 4 { 2 } else { 1 }; }
        if i != index || self.bars[i] & 3 != 1 || !self.present() {
            return Err("invalid port BAR");
        }
        let dev = self.function;
        let reg = 0x10 + index as u8 * 4;
        let command = dev.word(4);
        if command & 4 != 0 { return Err("port probe on active device"); }
        dev.set_word(4, command & !3);
        if dev.word(4) & 7 != 0 {
            dev.set_word(4, command);
            return Err("port decoder still enabled");
        }
        dev.write(reg, u32::MAX);
        let mask = dev.read(reg);
        dev.write(reg, self.bars[i]);
        if !self.present() { return Err("port assignment changed"); }
        dev.set_word(4, command);
        Ok(mask)
    }
}

/// Controllers with one lifetime per boot. An uncertain stop is sticky:
/// a later device at this address cannot release its predecessor's DMA.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Engine {
    Programming,
    Live,
    Stopped,
    Quarantined,
}

impl Engine {
    pub(crate) fn live(self) -> bool { self == Self::Live }

    /// Close admission even on error. Keep PCI drain independent of the
    /// engine status, but never touch replacement MMIO or PCI functions.
    pub(crate) fn stop(&mut self, endpoint: Identity, halt: impl FnOnce() -> bool) -> bool {
        match self {
            Self::Stopped => return true,
            Self::Quarantined => return false,
            Self::Programming | Self::Live => {}
        }
        *self = Self::Quarantined;
        let halted = endpoint.memory_enabled() && halt();
        if endpoint.drain() && halted {
            *self = Self::Stopped;
            true
        } else {
            false
        }
    }
}

impl Function {
    /// Restore PCI D0 before using device registers.
    pub fn power_up(self) -> Result<()> {
        if let Some(p) = self.cap(1).filter(|p| *p <= 0xf8) {
            let pm = self.word(p + 4);
            if pm & 3 != 0 {
                self.set_word(p + 4, pm & !0x8003);
                let start = crate::timer::ticks();
                wait(5, || {
                    crate::timer::ticks().wrapping_sub(start) >= 2 && self.word(p + 4) & 3 == 0
                })?;
            }
        }
        Ok(())
    }
    fn read(self, off: u8) -> u32 {
        super::read(self.0, self.1, self.2, off)
    }
    fn write(self, off: u8, v: u32) {
        super::write(self.0, self.1, self.2, off, v);
    }
    fn word(self, off: u8) -> u16 {
        super::read16(self.0, self.1, self.2, off)
    }
    fn set_word(self, off: u8, v: u16) {
        super::write16(self.0, self.1, self.2, off, v);
    }

    fn cap(self, id: u8) -> Option<u8> {
        if self.word(6) & 16 == 0 {
            return None;
        }
        let mut p = self.read(0x34) as u8 & !3;
        for _ in 0..48 {
            if p < 0x40 {
                break;
            }
            let h = self.word(p);
            if h as u8 == id {
                return Some(p);
            }
            p = (h >> 8) as u8 & !3;
        }
        None
    }

    /// Mask firmware interrupt routes before taking ownership of the device.
    pub fn enable(self) {
        self.mask_interrupts();
        self.set_word(4, self.word(4) | 0x406);
        super::registry::master(self, true);
    }

    /// Legacy port-based controllers program the entire schedule before
    /// bus mastering is enabled. Keep the memory decode bit unchanged.
    pub(crate) fn enable_io(self, master: bool) -> Result<()> {
        self.mask_interrupts();
        let bits = if master { 5 } else { 1 };
        self.set_word(4, (self.word(4) & !4) | bits);
        if self.word(4) & 5 != bits { return Err("PCI port enable failed"); }
        super::registry::master(self, master);
        Ok(())
    }

    fn mask_interrupts(self) {
        self.set_word(4, self.word(4) | 0x400);
        for (id, enable) in [(5, 1), (17, 0x8000)] {
            if let Some(p) = self.cap(id) {
                self.set_word(p + 2, self.word(p + 2) & !enable);
            }
        }
    }

    pub fn stop_dma(self) {
        self.mask_interrupts();
        self.set_word(4, self.word(4) & !4);
        if self.word(4) & 4 == 0 { super::registry::master(self, false); }
    }

    /// Once the owner has stopped its engines, also verify bus-master
    /// disable and (on PCIe) wait for non-posted transactions to finish.
    /// A vanished function reads back all ones and cannot confirm either.
    pub(crate) fn stop_and_drain(self) -> Result<()> {
        self.stop_dma();
        let pcie = self.cap(0x10);
        if pcie.is_some_and(|p| p > 0xf4) { return Err("short PCIe capability"); }
        wait(50, || {
            self.word(4) & 4 == 0 && pcie.is_none_or(|p| self.word(p + 10) & (1 << 5) == 0)
        })
    }

    /// Configure one fixed BSP message. Never reuse firmware vector addresses.
    pub fn interrupt(self, bar: Bar, vector: u8) -> Option<&'static str> {
        self.msix(Some(bar), vector).or_else(|| self.msi(vector))
    }

    /// Route table entry zero; leave all other entries masked. Pass a known
    /// BAR0 or None during probe, before enabling any queues, to map the BIR
    /// supplied by a modern VirtIO device (often a separate BAR).
    pub fn msix(self, bar0: Option<Bar>, vector: u8) -> Option<&'static str> {
        let addr = 0xfee00000 | u32::from(crate::smp::message_destination()?) << 12;
        let p = self.cap(17).filter(|p| *p <= 0xf4)?;
        let table = self.read(p + 4);
        let bir = (table & 7) as u8;
        let off = (table & !7) as usize;
        let ctl = self.word(p + 2);
        let entries = (ctl as usize & 0x7ff) + 1;
        let bar = match bar0 {
            Some(b) if bir == 0 => b,
            Some(_) => return None,
            None => self.memory_bar(bir).ok()?,
        };
        if !bar.contains(off, 16 * entries) { return None; }
        self.set_word(p + 2, ctl | 0xc000);
        for i in 0..entries {
            bar.put(off + 16 * i + 12, 1);
        }
        bar.put(off, addr);
        bar.put(off + 4, 0);
        bar.put(off + 8, vector.into());
        bar.put(off + 12, 0);
        let _ = bar.get(off + 12); // flush posted MMIO writes before unmasking
        self.set_word(p + 2, (ctl | 0x8000) & !0x4000);
        super::registry::route(self, vector);
        Some("MSI-X")
    }

    /// Gen3's single-message CSR mode does not use MSI-X IVAR routing.
    pub fn msi(self, vector: u8) -> Option<&'static str> {
        let addr = 0xfee00000 | u32::from(crate::smp::message_destination()?) << 12;
        if let Some(p) = self.cap(5).filter(|p| *p <= 0xe8) {
            let ctl = self.word(p + 2) & !(7 << 4);
            self.write(p + 4, addr);
            let data = if ctl & 0x80 != 0 {
                self.write(p + 8, 0);
                p + 12
            } else {
                p + 8
            };
            self.set_word(data, vector.into());
            if ctl & 0x100 != 0 {
                self.write(data + 4, self.read(data + 4) & !1);
            }
            self.set_word(p + 2, ctl | 1);
            super::registry::route(self, vector);
            return Some("MSI");
        }
        None
    }

    pub fn bar0(self) -> Result<Bar> {
        self.memory_bar(0)
    }

    /// PVH uses the startup identity map instead of the Limine MMIO window.
    pub fn ethernet_bar(self) -> Result<Bar> {
        if limine::is_active() {
            return self.bar0();
        }
        let v = self.read(0x10);
        if v & 7 != 0 || !(0x80000000..0xfff00000).contains(&v) {
            return Err("unsupported legacy NIC BAR");
        }
        Ok(Bar {
            base: (v & !15) as usize,
            len: 0x20000,
        })
    }

    pub fn memory_bar(self, index: u8) -> Result<Bar> {
        self.memory_prefix(index, 1 << 20)
    }

    /// Map only the part used by this driver. In particular, a persistent
    /// crash buffer takes one page irrespective of the backing file size.
    pub(crate) fn memory_prefix(self, index: u8, limit: u64) -> Result<Bar> {
        if index >= 6 || limit == 0 || !limit.is_multiple_of(4096) {
            return Err("invalid BAR index");
        }
        let _pin = crate::cpu::Pin::new();
        let reg = 0x10 + 4 * index;
        if !limine::is_active() || crate::cpu::slot() != 0 || self.word(0xe) as u8 & 0x7f != 0 {
            return Err("unsupported PCI header");
        }
        let mut i = 0;
        while i < index {
            i += if self.read(0x10 + 4 * i) & 7 == 4 { 2 } else { 1 };
        }
        if i != index { return Err("upper half of 64-bit BAR"); }
        let low = self.read(reg);
        if low & 1 != 0 || !matches!(low & 6, 0 | 4) {
            return Err("not a memory BAR");
        }
        let wide = low & 6 == 4;
        if wide && index == 5 {
            return Err("invalid 64-bit BAR");
        }
        let high = if wide { self.read(reg + 4) } else { 0 };
        let base = u64::from(high) << 32 | u64::from(low & !15);
        let cmd = self.word(4);
        let owner = Owner::Bar(u16::from_be_bytes([self.0, self.1 << 3 | self.2]), index);
        if let Some((base, len)) = mmio::existing(owner, base) {
            self.set_word(4, cmd | 2);
            return Ok(Bar { base, len: len.min(limit as usize) });
        }
        self.set_word(4, cmd & !7);
        self.write(reg, u32::MAX);
        if wide {
            self.write(reg + 4, u32::MAX);
        }
        let mask_low = self.read(reg) & !15;
        let mask_high = if wide { self.read(reg + 4) } else { u32::MAX };
        self.write(reg, low);
        if wide {
            self.write(reg + 4, high);
        }
        self.set_word(4, cmd);
        let size = (!(u64::from(mask_high) << 32 | u64::from(mask_low))).wrapping_add(1);
        if base == 0
            || !size.is_power_of_two()
            || size < 4096
            || base & (size - 1) != 0
            || base.checked_add(size).is_none_or(|end| end > 1 << 52)
        {
            return Err("unassigned or invalid BAR");
        }
        // SAFETY: the aligned decoder extent is established by the mask
        // readback. The mapper checks RAM and prior owners before publishing.
        let (base, len) = unsafe { mmio::map(owner, base, size, limit as usize) }?;
        self.set_word(4, cmd | 2);
        Ok(Bar { base, len })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Bar {
    base: usize,
    len: usize,
}
impl Bar {
    /// Raw address only for drivers that have checked their entire register aperture.
    pub(crate) fn base(self) -> usize {
        self.base
    }
    pub fn region(self, off: usize, len: usize) -> Result<Self> {
        if off % 4 != 0 || !self.contains(off, len) {
            return Err("invalid capability extent");
        }
        Ok(Self {
            base: self.base + off,
            len,
        })
    }
    pub fn byte(self, off: usize) -> u8 {
        assert!(self.contains(off, 1));
        unsafe { ((self.base + off) as *const u8).read_volatile() }
    }
    pub fn set_byte(self, off: usize, v: u8) {
        assert!(self.contains(off, 1));
        unsafe { ((self.base + off) as *mut u8).write_volatile(v) }
    }
    pub fn word(self, off: usize) -> u16 {
        assert!(off % 2 == 0 && self.contains(off, 2));
        unsafe { ((self.base + off) as *const u16).read_volatile() }
    }
    pub fn set_word(self, off: usize, v: u16) {
        assert!(off % 2 == 0 && self.contains(off, 2));
        unsafe { ((self.base + off) as *mut u16).write_volatile(v) }
    }
    pub fn contains(self, off: usize, n: usize) -> bool {
        off.checked_add(n).is_some_and(|end| end <= self.len)
    }
    pub fn get(self, off: usize) -> u32 {
        assert!(off % 4 == 0 && self.contains(off, 4));
        unsafe { ((self.base + off) as *const u32).read_volatile() }
    }
    pub fn put(self, off: usize, v: u32) {
        assert!(off % 4 == 0 && self.contains(off, 4));
        unsafe {
            ((self.base + off) as *mut u32).write_volatile(v);
        }
    }
    pub fn put64(self, off: usize, v: u64) {
        self.put(off, v as u32);
        self.put(off + 4, (v >> 32) as u32);
    }
}

/// Caller must own the physical MMIO aperture and supply page-aligned extents.
pub(crate) unsafe fn map(owner: Owner, phys: u64, len: usize) -> Result<Bar> {
    let (base, len) = mmio::map(owner, phys, len as u64, len)?;
    Ok(Bar { base, len })
}

/// One zeroed, physically contiguous 4 KiB DMA page (x86 cache-coherent DMA).
pub(crate) struct Dma {
    mapping: Option<super::iommu::Mapping>,
    frame: Frame,
}
impl Dma {
    pub fn new(device: Function, wide: bool) -> Result<Self> {
        let f = Frame::below(if wide { usize::MAX } else { u32::MAX as usize })
            .ok_or("no addressable DMA frames")?;
        let mapping = super::iommu::Mapping::grant(device, f.physical(), 4096)?;
        Ok(Self { mapping, frame: f })
    }
    pub fn addr(&self) -> u64 {
        self.frame.physical() as u64
    }
    pub fn ptr(&self) -> *mut u8 {
        self.frame.pointer()
    }
    pub fn get(&self, word: usize) -> u32 {
        assert!(word < 1024);
        unsafe { self.ptr().cast::<u32>().add(word).read_volatile() }
    }
    pub fn put(&self, word: usize, v: u32) {
        assert!(word < 1024);
        unsafe { self.ptr().cast::<u32>().add(word).write_volatile(v) }
    }
    pub fn put64(&self, word: usize, v: u64) {
        self.put(word, v as u32);
        self.put(word + 1, (v >> 32) as u32);
    }
}

impl Drop for Dma {
    fn drop(&mut self) {
        // An owner must fence the controller first. Invalidate the IOVA
        // before clearing input reports, commands and storage payloads.
        use zeroize::Zeroize;
        drop(self.mapping.take());
        unsafe { core::slice::from_raw_parts_mut(self.ptr(), 4096).zeroize(); }
    }
}

/// PIT deadline plus an independent bound if interrupts are masked.
pub(crate) fn wait(ticks: u64, mut ready: impl FnMut() -> bool) -> Result<()> {
    let start = crate::timer::ticks();
    for _ in 0..20_000_000 {
        if ready() {
            return Ok(());
        }
        if crate::timer::ticks().wrapping_sub(start) >= ticks {
            break;
        }
        core::hint::spin_loop();
    }
    Err("controller timeout")
}

// MSI targets the BSP. Publish an AP waiter before the last ring check
// and forward a wake IPI from the ISR without taking a controller lock.
mod completion {
    use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::*};
    use crate::{cpu, interrupt, smp, timer};
    use super::Result;

    static WAITING: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
    static SLEEPS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    static DELIVERIES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    static FORWARDED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

    pub(crate) fn notify(index: usize) {
        if let Some(waiters) = WAITING.get(index) {
            let mask = waiters.load(Acquire);
            if mask != 0 { DELIVERIES[index].fetch_add(1, Relaxed); }
            if mask & !1 != 0 {
                FORWARDED[index].fetch_add(1, Relaxed);
                smp::wake(mask & !1);
            }
        }
    }

    pub(crate) fn timeout_tick() {
        // No periodic local timer runs on an idle AP. Even if a device
        // drops its MSI, every armed waiter must still observe its deadline.
        let mask = WAITING[0].load(Acquire) | WAITING[1].load(Acquire);
        if mask & !1 != 0 { smp::wake(mask); }
    }

    pub(crate) fn counts(index: usize) -> (u64, u64) {
        (SLEEPS[index].load(Relaxed), DELIVERIES[index].load(Relaxed))
    }

    pub(crate) fn forwarded(index: usize) -> u64 { FORWARDED[index].load(Relaxed) }

    /// Only for controller owners with IRQ-independent completion checks.
    /// Mask locally across the final check and STI;HLT, so a completion
    /// cannot slip between testing the ring and going to sleep.
    pub(crate) fn wait_irq(index: usize, irq: bool, ticks: u64, mut ready: impl FnMut() -> bool) -> Result<()> {
        if !irq || !interrupt::interrupts_enabled() { return super::wait(ticks, ready); }
        let start = timer::ticks();
        if ready() { return Ok(()); }
        let _pin = cpu::Pin::new();
        let bit = 1u32 << cpu::slot();
        let armed = &WAITING[index];
        armed.fetch_or(bit, AcqRel);
        let result = loop {
            interrupt::disable_interrupts();
            if ready() { break Ok(()); }
            if timer::ticks().wrapping_sub(start) >= ticks { break Err("controller timeout"); }
            SLEEPS[index].fetch_add(1, Relaxed);
            // SAFETY: started with IF=1, on a pinned stack. The interrupt
            // shadow closes the race with a pending local interrupt.
            crate::smp::idle::halt(crate::smp::idle::Reason::Device);
        };
        armed.fetch_and(!bit, Release);
        interrupt::enable_interrupts();
        result
    }
}
pub(crate) use completion::{counts as wait_counts, forwarded, notify, timeout_tick, wait_irq};
