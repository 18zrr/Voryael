//! One ICH9 AHCI controller, SATA port 0. No ATAPI, NCQ or hotplug.
//! AHCI 1.3.1 sections 3, 4 and 5. One slot and up to 4 KiB per command.
use crate::{
    pci::{
        self,
        device::{wait, Bar, Dma, Engine, Function, Identity, Result},
    },
    sync::SpinLock,
};
use alloc::string::String;
use core::sync::atomic::{fence, Ordering};

struct Port {
    endpoint: Identity,
    regs: Bar,
    // Command list at 0, received FIS at 1024, command table at 1280.
    commands: Dma,
    data: Dma,
    engine: Engine,
    sectors: usize,
    counts: (u64, u64),
}
static PORT: SpinLock<Option<Port>> = SpinLock::new(None);
const CMD: usize = 0x18;
const CI: usize = 0x38;
const TFD: usize = 0x20;
const IS: usize = 0x10;
const FATAL: u32 = 0x7d00_0000;

fn route(f: Function) -> Result<String> {
    crate::allocator::try_format(format_args!("ahci@{:02x}:{:02x}.{:x}/0", f.0, f.1, f.2))
}
fn find() -> Result<Function> {
    let mut found = None;
    let mut ambiguous = false;
    pci::enumerate(|b, s, f, id, class| {
        if class >> 8 == 0x010601 && id == 0x2922_8086 {
            ambiguous |= found.replace(Function(b, s, f)).is_some();
        }
    });
    if ambiguous {
        return Err("Multiple ICH9 controllers");
    }
    found.ok_or("No ICH9 SATA controller")
}

impl Port {
    fn halt(p: Bar) -> Result<()> {
        if p.get(CMD) == u32::MAX {
            return Err("SATA controller absent");
        }
        p.put(CMD, p.get(CMD) & !1);
        wait(100, || p.get(CMD) & (1 << 15 | 1) == 0)?;
        p.put(CMD, p.get(CMD) & !16);
        wait(100, || p.get(CMD) & (3 << 14 | 17) == 0)
    }
    /// PCI mastering is function-wide. Firmware may still have the FIS
    /// receive engine running on an unselected port (including a boot CD).
    /// Refuse in-flight work anywhere and stop all idle engines before
    /// allowing this function to use its new DMA domain.
    fn claim(bar: Bar, implemented: u32) -> Result<()> {
        let ports = || (0..6).filter(|i| implemented & (1 << i) != 0);
        if implemented & !0x3f != 0 || implemented.count_ones() > (bar.get(0) & 31) + 1 {
            return Err("Invalid ICH9 port map");
        }
        for i in ports() {
            let p = bar.region(0x100 + i * 0x80, 0x80)?;
            if p.get(CI) != 0 || p.get(0x34) != 0 {
                return Err("SATA controller busy");
            }
        }
        bar.put(4, (bar.get(4) | 1 << 31) & !2);
        if bar.get(4) & (1 << 31 | 3) != 1 << 31 {
            return Err("SATA controller unavailable");
        }
        for i in ports() {
            let p = bar.region(0x100 + i * 0x80, 0x80)?;
            Self::halt(p)?;
            p.put(0x14, 0);
            if p.get(CI) != 0 || p.get(0x34) != 0 {
                return Err("SATA controller busy");
            }
        }
        Ok(())
    }
    fn stop(&mut self) -> bool {
        let regs = self.regs;
        self.engine.stop(self.endpoint, || Self::halt(regs).is_ok())
    }
    fn start(&mut self) -> Result<()> {
        let p = self.regs;
        if p.get(CI) != 0 || p.get(0x34) != 0 {
            return Err("SATA busy");
        }
        p.put64(0, self.commands.addr());
        p.put64(8, self.commands.addr() + 1024);
        p.put(0x30, u32::MAX);
        p.put(IS, u32::MAX);
        self.endpoint.start()?;
        p.put(CMD, p.get(CMD) | 16);
        wait(200, || p.get(TFD) & 0x88 == 0)?;
        if p.get(0x24) != 0x0000_0101 {
            return Err("Not a SATA disk");
        }
        p.put(CMD, p.get(CMD) | 1);
        wait(100, || p.get(CMD) & (3 << 14 | 17) == (3 << 14 | 17))?;
        self.engine = Engine::Live;
        let (size, _, _) = self.identify()?;
        self.sectors = size;
        Ok(())
    }
    fn issue(&mut self, opcode: u8, lba: u32, sectors: u32) -> Result<()> {
        let p = self.regs;
        if !self.engine.live()
            || !self.endpoint.memory_mastering()
            || p.get(CMD) & (3 << 14 | 17) != (3 << 14 | 17)
            || p.get(0x28) & 15 != 3
            || p.get(CI) != 0
            || p.get(0x34) != 0
            || p.get(TFD) & 0x89 != 0
            || p.get(0x30) != 0
        {
            self.stop();
            return Err("SATA port changed or busy");
        }
        let transfer = opcode != 0xea;
        let io = matches!(opcode, 0x25 | 0x35);
        if !(1..=8).contains(&sectors) || (io && lba as usize + sectors as usize > self.sectors) {
            return Err("SATA LBA outside disk");
        }
        let table = 1280 / 4;
        let c = &self.commands;
        c.put(
            0,
            5 | ((opcode == 0x35) as u32) << 6 | (transfer as u32) << 16,
        );
        c.put(1, 0);
        c.put64(2, c.addr() + 1280);
        // Register host-to-device FIS, command bit set, one PRD.
        c.put(table, 0x8027 | ((opcode as u32) << 16));
        c.put(table + 1, (lba & 0xff_ffff) | if io { 1 << 30 } else { 0 });
        c.put(table + 2, lba >> 24);
        c.put(table + 3, if io { sectors } else { 0 });
        c.put64(table + 32, self.data.addr());
        c.put(table + 35, sectors * 512 - 1);
        p.put(IS, u32::MAX);
        fence(Ordering::Release);
        p.put(CI, 1);
        let completed = wait(500, || p.get(CI) & 1 == 0 || p.get(IS) & FATAL != 0);
        fence(Ordering::Acquire);
        if completed.is_err()
            || p.get(IS) & FATAL != 0
            || p.get(TFD) & 0xa9 != 0
            || p.get(0x30) != 0
            || (transfer && c.get(1) != sectors * 512)
        {
            // Hold all DMA pages even on a timeout. Never retry a write.
            self.stop();
            return Err("SATA command did not complete cleanly");
        }
        Ok(())
    }
    fn identify(&mut self) -> Result<(usize, String, String)> {
        self.issue(0xec, 0, 1)?;
        let word = |i: usize| (self.data.get(i / 2) >> (16 * (i % 2))) as u16;
        if word(0) & 0x8000 != 0
            || word(49) & 0x300 != 0x300
            || word(83) & 0xe400 != 0x6400
            || (word(106) & 0xd000 == 0x5000 && (word(117) != 256 || word(118) != 0))
        {
            return Err("SATA requires LBA48, DMA, 512-byte sectors and cache flush");
        }
        let n = self.data.get(50) as usize | ((self.data.get(51) as usize) << 32);
        if n == 0 || (self.sectors != 0 && n != self.sectors) {
            return Err("SATA size changed");
        }
        let field = |range: core::ops::Range<usize>| -> Result<String> {
            let mut bytes = [0; 40];
            let len = range.len() * 2;
            for (dst, i) in bytes.chunks_exact_mut(2).zip(range) {
                dst.copy_from_slice(&word(i).to_be_bytes());
            }
            let s = core::str::from_utf8(&bytes[..len]).map_err(|_| "Invalid SATA identity")?;
            crate::allocator::try_format(format_args!("{}", s.trim_matches([' ', '\0'])))
        };
        Ok((n, field(27..47)?, field(10..20)?))
    }
}

pub(crate) fn attach(expected: Option<Function>) -> Result<()> {
    let mut slot = PORT.lock();
    if let Some(port) = slot.as_ref() {
        return if port.engine.live()
            && port.endpoint.memory_mastering()
            && expected.is_none_or(|dev| port.endpoint.function == dev)
        {
            Ok(())
        } else {
            Err("SATA offline")
        };
    }
    let f = find()?;
    if expected.is_some_and(|dev| f != dev) {
        return Err("SATA address changed");
    }
    let path = route(f)?;
    let original = Identity::read(f).ok_or("SATA controller unavailable")?;
    if original.ids != 0x2922_8086 || original.class >> 8 != 0x010601 {
        return Err("SATA controller changed");
    }
    let bar = f.memory_bar(5)?;
    if !original.memory_enabled() {
        return Err("SATA controller changed");
    }
    let implemented = bar.get(0x0c);
    if implemented & 1 == 0 || bar.get(0x24) & 1 != 0 && bar.get(0x28) & 0x11 != 0 {
        return Err("SATA port absent or firmware-owned");
    }
    let regs = bar.region(0x100, 0x80)?;
    if regs.get(0x28) & 15 != 3 {
        return Err("No SATA link on port 0");
    }
    let endpoint = Identity::prepare(f, 0x010601)?;
    if endpoint != original || !endpoint.memory_enabled() {
        return Err("SATA controller changed");
    }
    Port::claim(bar, implemented)?;
    let wide = bar.get(0) & (1 << 31) != 0;
    let mut port = Port {
        endpoint,
        regs,
        commands: Dma::new(f, wide)?,
        data: Dma::new(f, wide)?,
        engine: Engine::Programming,
        sectors: 0,
        counts: (0, 0),
    };
    let result = port.start();
    crate::diagnostics::record(
        format_args!("[ahci] {path}: {}\n", result.err().unwrap_or("ready")),
        false,
    );
    if result.is_err() {
        port.stop();
    }
    *slot = Some(port);
    result
}
#[cfg(feature = "installer-media")]
pub(crate) fn selected(dev: Function) -> bool {
    PORT.lock().as_ref().is_some_and(|p| {
        p.engine.live() && p.endpoint.function == dev && p.endpoint.memory_mastering()
    })
}
fn with<T>(f: impl FnOnce(&mut Port) -> Result<T>) -> Result<T> {
    f(PORT
        .lock()
        .as_mut()
        .filter(|p| p.engine.live())
        .ok_or("SATA offline")?)
}
#[cfg(feature = "installer-media")]
pub(crate) fn identity() -> Option<(usize, String, String, String)> {
    with(|p| {
        if !p.endpoint.memory_mastering() {
            p.stop();
            return Err("SATA controller unavailable");
        }
        let (n, m, s) = p.identify()?;
        Ok((n, m, s, route(p.endpoint.function)?))
    })
    .ok()
}
pub(crate) fn capacity() -> Option<usize> {
    with(|p| Ok(p.sectors)).ok()
}
pub(crate) fn counts() -> (u64, u64) {
    with(|p| Ok(p.counts)).unwrap_or_default()
}
pub(crate) fn read(lba: u32, out: &mut [u8; 512]) -> Result<()> {
    read_many(lba, core::slice::from_mut(out))
}
pub(crate) fn read_many(lba: u32, out: &mut [[u8; 512]]) -> Result<()> {
    with(|p| {
        let mut next = lba as usize;
        if next + out.len() > p.sectors.min(1 << 32) {
            return Err("SATA range");
        }
        for chunk in out.chunks_mut(8) {
            p.issue(0x25, next as u32, chunk.len() as u32)?;
            unsafe {
                core::ptr::copy_nonoverlapping(
                    p.data.ptr(),
                    chunk.as_mut_ptr().cast(),
                    512 * chunk.len(),
                );
            }
            p.counts.0 += chunk.len() as u64;
            next += chunk.len();
        }
        Ok(())
    })
}
pub(crate) fn write(lba: u32, data: &[u8; 512]) -> Result<()> {
    write_many(lba, core::slice::from_ref(data))
}
pub(crate) fn write_many(lba: u32, data: &[[u8; 512]]) -> Result<()> {
    with(|p| {
        let mut next = lba as usize;
        if next + data.len() > p.sectors.min(1 << 32) {
            return Err("SATA range");
        }
        for chunk in data.chunks(8) {
            unsafe {
                core::ptr::copy_nonoverlapping(
                    chunk.as_ptr().cast(),
                    p.data.ptr(),
                    512 * chunk.len(),
                );
            }
            p.issue(0x35, next as u32, chunk.len() as u32)?;
            p.counts.1 += chunk.len() as u64;
            next += chunk.len();
        }
        Ok(())
    })
}
pub(crate) fn flush() -> Result<()> {
    with(|p| p.issue(0xea, 0, 1))
}
pub(crate) fn shutdown() {
    let mut slot = PORT.lock();
    let Some(p) = slot.as_mut() else { return };
    if p.engine.live() && (!p.endpoint.memory_mastering() || p.issue(0xea, 0, 1).is_err()) {
        crate::diagnostics::serial_puts("[ahci] shutdown flush failed\n");
    }
    if p.stop() {
        *slot = None;
        crate::diagnostics::serial_puts("[ahci] stopped, DMA retired\n");
    } else {
        crate::diagnostics::serial_puts("[ahci] stop uncertain; DMA retained\n");
    }
}

pub(crate) fn check_suspend() -> Result<()> {
    if PORT
        .lock()
        .as_ref()
        .is_some_and(|p| p.engine == Engine::Quarantined)
    {
        return Err("SATA DMA ownership uncertain; restart required");
    }
    Ok(())
}
