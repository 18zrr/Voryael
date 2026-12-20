//! One ICH9 AHCI controller, SATA port 0. No ATAPI, NCQ or hotplug.
//! AHCI 1.3.1 sections 3, 4 and 5. One slot and one DMA sector per command.
use crate::{
    pci::{
        self,
        device::{wait, Bar, Dma, Function, Result},
    },
    sync::SpinLock,
};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{fence, Ordering};

struct Port {
    function: Function,
    regs: Bar,
    // Command list at 0, received FIS at 1024, command table at 1280.
    commands: Dma,
    data: Dma,
    live: bool,
    sectors: usize,
    counts: (u64, u64),
}
static PORT: SpinLock<Option<Port>> = SpinLock::new(None);
const CMD: usize = 0x18;
const CI: usize = 0x38;
const TFD: usize = 0x20;
const IS: usize = 0x10;
const FATAL: u32 = 0x7d00_0000;

fn route(f: Function) -> String {
    format!("ahci@{:02x}:{:02x}.{:x}/0", f.0, f.1, f.2)
}
#[cfg(feature = "installed-system")]
pub(crate) fn valid_target(s: &str) -> bool {
    let Some((bus, device)) = s
        .strip_prefix("ahci@")
        .and_then(|v| v.strip_suffix("/0"))
        .and_then(|v| v.split_once(':'))
    else {
        return false;
    };
    let Some((slot, function)) = device.split_once('.') else {
        return false;
    };
    // Called before the allocator is initialized.
    bus.len() == 2
        && slot.len() == 2
        && function.len() == 1
        && bus
            .bytes()
            .chain(slot.bytes())
            .chain(function.bytes())
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && slot.as_bytes()[0] <= b'1'
        && function.as_bytes()[0] <= b'7'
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
    fn stop(&mut self) -> Result<()> {
        self.live = false;
        let p = self.regs;
        p.put(CMD, p.get(CMD) & !1);
        wait(100, || p.get(CMD) & (1 << 15) == 0)?;
        p.put(CMD, p.get(CMD) & !16);
        wait(100, || p.get(CMD) & (1 << 14) == 0)
    }
    fn start(&mut self) -> Result<()> {
        let p = self.regs;
        if p.get(CI) != 0 || p.get(0x34) != 0 {
            return Err("SATA busy");
        }
        self.stop()?;
        p.put(0x14, 0);
        p.put64(0, self.commands.addr());
        p.put64(8, self.commands.addr() + 1024);
        p.put(0x30, u32::MAX);
        p.put(IS, u32::MAX);
        p.put(CMD, p.get(CMD) | 16);
        wait(200, || p.get(TFD) & 0x88 == 0)?;
        if p.get(0x24) != 0x0000_0101 {
            return Err("Not a SATA disk");
        }
        p.put(CMD, p.get(CMD) | 1);
        self.live = true;
        let (size, _, _) = self.identify()?;
        self.sectors = size;
        Ok(())
    }
    fn issue(&mut self, opcode: u8, lba: u32) -> Result<()> {
        let p = self.regs;
        if !self.live
            || p.get(0x28) & 15 != 3
            || p.get(CI) != 0
            || p.get(0x34) != 0
            || p.get(TFD) & 0x89 != 0
            || p.get(0x30) != 0
        {
            self.live = false;
            return Err("SATA port changed or busy");
        }
        let transfer = opcode != 0xea;
        let io = matches!(opcode, 0x25 | 0x35);
        if io && lba as usize >= self.sectors {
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
        c.put(table + 3, io as u32);
        c.put64(table + 32, self.data.addr());
        c.put(table + 35, 511);
        p.put(IS, u32::MAX);
        fence(Ordering::Release);
        p.put(CI, 1);
        let completed = wait(500, || p.get(CI) & 1 == 0 || p.get(IS) & FATAL != 0);
        fence(Ordering::Acquire);
        if completed.is_err()
            || p.get(IS) & FATAL != 0
            || p.get(TFD) & 0xa9 != 0
            || p.get(0x30) != 0
            || (transfer && c.get(1) != 512)
        {
            // Hold all DMA pages even on a timeout. Never retry a write.
            self.live = false;
            return Err("SATA command did not complete cleanly");
        }
        Ok(())
    }
    fn identify(&mut self) -> Result<(usize, String, String)> {
        self.issue(0xec, 0)?;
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
        let field = |range: core::ops::Range<usize>| {
            let bytes = range
                .flat_map(|i| word(i).to_be_bytes())
                .collect::<Vec<_>>();
            String::from_utf8_lossy(&bytes)
                .trim_matches([' ', '\0'])
                .into()
        };
        Ok((n, field(27..47), field(10..20)))
    }
}

pub(crate) fn attach(expected: Option<&str>) -> Result<()> {
    let mut slot = PORT.lock();
    if let Some(port) = slot.as_ref() {
        return if port.live && expected.is_none_or(|s| route(port.function) == s) {
            Ok(())
        } else {
            Err("SATA offline")
        };
    }
    let f = find()?;
    if expected.is_some_and(|s| route(f) != s) {
        return Err("SATA address changed");
    }
    let bar = f.memory_bar(5)?;
    if bar.get(0x0c) & 1 == 0 || bar.get(0x24) & 1 != 0 && bar.get(0x28) & 0x11 != 0 {
        return Err("SATA port absent or firmware-owned");
    }
    let regs = bar.region(0x100, 0x80)?;
    if regs.get(0x28) & 15 != 3 {
        return Err("No SATA link on port 0");
    }
    let wide = bar.get(0) & (1 << 31) != 0;
    let mut port = Port {
        function: f,
        regs,
        commands: Dma::new(f, wide)?,
        data: Dma::new(f, wide)?,
        live: false,
        sectors: 0,
        counts: (0, 0),
    };
    f.enable();
    bar.put(4, (bar.get(4) | 1 << 31) & !2);
    let result = port.start();
    crate::diagnostics::serial_puts(&format!(
        "[ahci] {}: {}\n",
        route(f),
        result.err().unwrap_or("ready")
    ));
    if result.is_err() {
        port.live = false;
        f.stop_dma();
    }
    *slot = Some(port);
    result
}
fn with<T>(f: impl FnOnce(&mut Port) -> Result<T>) -> Result<T> {
    f(PORT
        .lock()
        .as_mut()
        .filter(|p| p.live)
        .ok_or("SATA offline")?)
}
#[cfg(feature = "installer-media")]
pub(crate) fn identity() -> Option<(usize, String, String, String)> {
    with(|p| {
        let (n, m, s) = p.identify()?;
        Ok((n, m, s, route(p.function)))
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
    with(|p| {
        p.issue(0x25, lba)?;
        unsafe {
            core::ptr::copy_nonoverlapping(p.data.ptr(), out.as_mut_ptr(), 512);
        }
        p.counts.0 += 1;
        Ok(())
    })
}
pub(crate) fn write(lba: u32, data: &[u8; 512]) -> Result<()> {
    with(|p| {
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), p.data.ptr(), 512);
        }
        p.issue(0x35, lba)?;
        p.counts.1 += 1;
        Ok(())
    })
}
pub(crate) fn flush() -> Result<()> {
    with(|p| p.issue(0xea, 0))
}
pub(crate) fn shutdown() {
    if let Some(p) = PORT.lock().as_mut() {
        let _ = p.stop();
        p.function.stop_dma();
        p.live = false;
    }
}
