//! BSP-owned PCI drivers. BARs have permanent supervisor-only uncached mappings.
use crate::{limine, paging::Frame};
use core::{arch::asm, ptr};

pub(crate) type Result<T> = core::result::Result<T, &'static str>;

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Function(pub u8, pub u8, pub u8);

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
        super::registry::master(self, false);
    }

    /// Configure one fixed BSP message. Never reuse firmware vector addresses.
    pub fn interrupt(self, bar: Bar, vector: u8) -> Option<&'static str> {
        let id = crate::smp::message_destination()?;
        let addr = 0xfee00000 | u32::from(id) << 12;
        if let Some(p) = self.cap(17).filter(|p| *p <= 0xf4) {
            let table = self.read(p + 4);
            let off = (table & !7) as usize;
            let ctl = self.word(p + 2);
            let entries = (ctl as usize & 0x7ff) + 1;
            if table & 7 == 0 && bar.contains(off, 16 * entries) {
                self.set_word(p + 2, ctl | 0xc000);
                for i in 0..entries {
                    bar.put(off + 16 * i + 12, 1);
                }
                bar.put(off, addr);
                bar.put(off + 4, 0);
                bar.put(off + 8, vector.into());
                bar.put(off + 12, 0);
                self.set_word(p + 2, (ctl | 0x8000) & !0x4000);
                super::registry::route(self, vector);
                return Some("MSI-X");
            }
        }
        self.msi(vector)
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
        if index >= 6 {
            return Err("invalid BAR index");
        }
        let reg = 0x10 + 4 * index;
        if !limine::is_active() || self.word(0xe) as u8 & 0x7f != 0 {
            return Err("unsupported PCI header");
        }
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
        let bar = unsafe { map(base, size.min(limit) as usize) }?;
        self.set_word(4, cmd | 2);
        Ok(bar)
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

#[repr(align(4096))]
struct Table([u64; 512]);
static mut TABLES: [Table; 3] = [const { Table([0; 512]) }; 3];
static USED: crate::sync::SpinLock<usize> = crate::sync::SpinLock::new(0);
/// Caller must own the physical MMIO aperture and supply page-aligned extents.
pub(crate) unsafe fn map(phys: u64, len: usize) -> Result<Bar> {
    if phys == 0 || !phys.is_multiple_of(4096) || len == 0 || !len.is_multiple_of(4096)
        || phys.checked_add(len as u64).is_none_or(|end| end > 1 << 52)
    {
        return Err("invalid MMIO extent");
    }
    let mut used = USED.lock();
    let (cr3, cr4): (usize, usize);
    asm!("mov {}, cr3","mov {}, cr4",out(reg) cr3,out(reg) cr4);
    if cr4 & (1 << 12) != 0 {
        return Err("unsupported paging level");
    }
    let t = ptr::addr_of_mut!(TABLES).cast::<Table>();
    let root = ((cr3 & 0x000f_ffff_ffff_f000) + limine::hhdm_offset() as usize) as *mut u64;
    const SLOT: usize = 508;
    if *used == 0 {
        if root.add(SLOT).read_volatile() != 0 {
            return Err("MMIO window occupied");
        }
        (*t).0[0] = limine::physical(t.add(1) as usize) | 3;
        (*t.add(1)).0[0] = limine::physical(t.add(2) as usize) | 3;
        root.add(SLOT)
            .write_volatile(limine::physical(t as usize) | 3);
    }
    let pages = len / 4096;
    if *used + pages > 512 {
        return Err("MMIO window exhausted");
    }
    let base = (0xffff_0000_0000_0000 | SLOT << 39) + *used * 4096;
    for i in 0..pages {
        (*t.add(2)).0[*used + i] = (phys + i as u64 * 4096) | 0x1b | (1 << 63);
        asm!("invlpg [{}]",in(reg) (base+i*4096),options(nostack));
    }
    *used += pages;
    Ok(Bar { base, len })
}

/// One zeroed, physically contiguous 4 KiB DMA page (x86 cache-coherent DMA).
pub(crate) struct Dma {
    // Rust drops fields in declaration order. Revoke before Frame::drop.
    _mapping: Option<super::iommu::Mapping>,
    frame: Frame,
}
impl Dma {
    pub fn new(device: Function, wide: bool) -> Result<Self> {
        let f = Frame::below(if wide { usize::MAX } else { u32::MAX as usize })
            .ok_or("no addressable DMA frames")?;
        let mapping = super::iommu::Mapping::grant(device, f.physical(), 4096)?;
        Ok(Self { _mapping: mapping, frame: f })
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
