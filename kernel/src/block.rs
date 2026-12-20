//! Fixed boot target. An absent selected device is an I/O error, never a fallback write.
use crate::{ahci, ata, nvme};
use core::sync::atomic::{AtomicBool, Ordering};
static NVME: AtomicBool = AtomicBool::new(false);
static SATA: AtomicBool = AtomicBool::new(false);
pub(crate) fn init() {
    #[cfg(feature = "installed-system")]
    if let Some(route) = crate::limine::cmdline()
        .split_ascii_whitespace()
        .find_map(|s| s.strip_prefix("disk="))
        .filter(|s| s.starts_with("ahci@"))
    {
        SATA.store(true, Ordering::Release);
        if let Err(e) = ahci::attach(Some(route)) {
            crate::diagnostics::println(e);
        }
        return;
    }
    SATA.store(false, Ordering::Release);
    NVME.store(nvme::init(), Ordering::Release);
}
pub(crate) fn selected_sata() -> bool {
    SATA.load(Ordering::Acquire)
}
pub(crate) fn selected_nvme() -> bool {
    NVME.load(Ordering::Acquire)
}
pub(crate) fn capacity() -> Option<usize> {
    if selected_sata() {
        return ahci::capacity();
    }
    if selected_nvme() {
        nvme::capacity()
    } else {
        ata::capacity()
    }
}
#[cfg(feature = "installer-media")]
pub(crate) fn select(route: &str) {
    SATA.store(route.starts_with("ahci@"), Ordering::Release);
    NVME.store(route.starts_with("nvme@"), Ordering::Release);
}
#[cfg(feature = "installer-media")]
pub(crate) fn blank(start: usize, count: usize) -> Result<bool, &'static str> {
    if !selected_nvme() && !selected_sata() {
        return ata::blank(start, count);
    }
    let end = start
        .checked_add(count)
        .filter(|n| Some(*n) <= capacity())
        .ok_or("Disk range")?;
    if selected_nvme() {
        let mut buf = [[0; 512]; 32];
        for first in (start..end).step_by(buf.len()) {
            let n = (end - first).min(buf.len());
            nvme::read_many(first.try_into().map_err(|_| "Disk range")?, &mut buf[..n])?;
            if buf[..n].iter().any(|s| *s != [0; 512]) { return Ok(false); }
        }
        return Ok(true);
    }
    let mut sector = [0; 512];
    for lba in start..end {
        read_sector(lba.try_into().map_err(|_| "Disk range")?, &mut sector)?;
        if sector != [0; 512] {
            return Ok(false);
        }
    }
    Ok(true)
}
pub(crate) fn present() -> bool {
    if selected_sata() {
        return ahci::capacity().is_some();
    }
    if selected_nvme() {
        nvme::available()
    } else {
        ata::present()
    }
}
pub(crate) fn read_sector(lba: u32, out: &mut [u8; 512]) -> Result<(), &'static str> {
    if selected_sata() {
        return ahci::read(lba, out);
    }
    if selected_nvme() {
        nvme::read(lba, out)
    } else {
        ata::read_sector(lba, out)
    }
}
pub(crate) fn write_sector(lba: u32, data: &[u8; 512]) -> Result<(), &'static str> {
    if selected_sata() {
        return ahci::write(lba, data);
    }
    if selected_nvme() {
        nvme::write(lba, data)
    } else {
        ata::write_sector(lba, data)
    }
}
pub(crate) fn flush_cache() -> Result<(), &'static str> {
    let result = if selected_sata() {
        ahci::flush()
    } else if selected_nvme() {
        nvme::flush()
    } else {
        ata::flush_cache()
    };
    crate::diagnostics::trace::record(crate::diagnostics::trace::Event::Barrier,
        u16::from(result.is_err()));
    result
}
pub(crate) fn sector_counts() -> (u64, u64) {
    if selected_sata() {
        return ahci::counts();
    }
    if selected_nvme() {
        let (r, w, _) = nvme::counts();
        (r, w)
    } else {
        ata::sector_counts()
    }
}
