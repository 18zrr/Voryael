//! Fixed boot target. An absent selected device is an I/O error, never a fallback write.
mod route;
use crate::{ahci, ata, nvme, pci::device::Function};
use core::sync::atomic::{AtomicU8, Ordering};
use route::Route;

// Keep the route atomic during installer rescans. An invalid or ambiguous
// selection must never silently become an ATA primary write.
const ATA: u8 = 0;
const NVME: u8 = 1;
const SATA: u8 = 2;
const UNAVAILABLE: u8 = 3;
const NO_TARGET: &str = "No valid disk selected";
static TARGET: AtomicU8 = AtomicU8::new(UNAVAILABLE);

fn target() -> u8 {
    TARGET.load(Ordering::Acquire)
}

#[cfg(feature = "installed-system")]
pub(crate) fn valid_target(route: &str) -> bool {
    Route::parse(route).is_some()
}

#[cfg(feature = "installer-media")]
pub(crate) fn select(route: &str) -> Result<(), &'static str> {
    TARGET.store(UNAVAILABLE, Ordering::Release);
    let kind = match Route::parse(route) {
        Some(Route::Ata) if ata::present() => ATA,
        Some(Route::Sata([b, d, f])) if ahci::selected(Function(b, d, f)) => SATA,
        Some(Route::Nvme([b, d, f], ns)) if nvme::selected(Function(b, d, f), ns) => NVME,
        _ => return Err(NO_TARGET),
    };
    TARGET.store(kind, Ordering::Release);
    Ok(())
}
#[cfg(feature = "installer-media")]
static BARRIERS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(feature = "installer-media")]
pub(crate) fn barriers() -> u64 {
    BARRIERS.load(Ordering::Relaxed)
}
pub(crate) fn init() {
    TARGET.store(UNAVAILABLE, Ordering::Release);
    let (driver, result) = match Route::boot(crate::limine::cmdline()) {
        Ok(Route::Ata) => {
            // Identify before reading account or filesystem sectors. Never
            // reset the channel under a live mount or dump boot-sector data.
            if ata::identify().is_none() {
                return;
            }
            ("ata", Ok(ATA))
        }
        Ok(Route::Sata([b, d, f])) => {
            ("ahci", ahci::attach(Some(Function(b, d, f))).map(|()| SATA))
        }
        Ok(Route::Nvme([b, d, f], ns)) => {
            ("nvme", nvme::init(Function(b, d, f), ns).map(|()| NVME))
        }
        Err(e) => ("block", Err(e)),
    };
    match result {
        Ok(kind) => TARGET.store(kind, Ordering::Release),
        Err(e) => crate::diagnostics::record(format_args!("[{driver}] {e}\n"), false),
    }
}

pub(crate) fn label() -> &'static str {
    match target() {
        NVME => "Selected NVMe namespace",
        SATA => "SATA / AHCI",
        ATA => "ATA primary",
        _ => NO_TARGET,
    }
}
pub(crate) fn capacity() -> Option<usize> {
    match target() {
        SATA => ahci::capacity(),
        NVME => nvme::capacity(),
        ATA => ata::capacity(),
        _ => None,
    }
}
#[cfg(feature = "installer-media")]
pub(crate) fn blank(start: usize, count: usize) -> Result<bool, &'static str> {
    let end = start
        .checked_add(count)
        .filter(|n| *n <= 1 << 32 && Some(*n) <= capacity())
        .ok_or("Disk range")?;
    let mut buf = alloc::vec::Vec::new();
    buf.try_reserve_exact(128)
        .map_err(|_| "Insufficient memory for disk inspection")?;
    buf.resize(128, [0; 512]);
    for first in (start..end).step_by(buf.len()) {
        let n = (end - first).min(buf.len());
        read_many(first as u32, &mut buf[..n])?;
        if buf[..n].iter().any(|s| *s != [0; 512]) {
            return Ok(false);
        }
    }
    Ok(true)
}
pub(crate) fn read_many(lba: u32, out: &mut [[u8; 512]]) -> Result<(), &'static str> {
    match target() {
        SATA => ahci::read_many(lba, out),
        NVME => nvme::read_many(lba, out),
        ATA => ata::read_many(lba, out),
        _ => Err(NO_TARGET),
    }
}
pub(crate) fn write_many(lba: u32, data: &[[u8; 512]]) -> Result<(), &'static str> {
    match target() {
        SATA => ahci::write_many(lba, data),
        NVME => nvme::write_many(lba, data),
        ATA => ata::write_many(lba, data),
        _ => Err(NO_TARGET),
    }
}
pub(crate) fn present() -> bool {
    match target() {
        SATA => ahci::capacity().is_some(),
        NVME => nvme::available(),
        ATA => ata::present(),
        _ => false,
    }
}
pub(crate) fn read_sector(lba: u32, out: &mut [u8; 512]) -> Result<(), &'static str> {
    match target() {
        SATA => ahci::read(lba, out),
        NVME => nvme::read(lba, out),
        ATA => ata::read_sector(lba, out),
        _ => Err(NO_TARGET),
    }
}
/// Read independent sectors into their corresponding output slots. Callers
/// must discard the whole result on error, just as for contiguous requests.
#[cfg(feature = "installed-system")]
pub(crate) fn read_at<const N: usize>(lbas: &[u32; N], out: &mut [[u8; 512]; N]) -> Result<(), &'static str> {
    let read = match target() {
        NVME => return nvme::read_at(lbas, out),
        SATA => ahci::read,
        ATA => ata::read_sector,
        _ => return Err(NO_TARGET),
    };
    for (&lba, sector) in lbas.iter().zip(out) {
        read(lba, sector)?;
    }
    Ok(())
}
pub(crate) fn write_sector(lba: u32, data: &[u8; 512]) -> Result<(), &'static str> {
    match target() {
        SATA => ahci::write(lba, data),
        NVME => nvme::write(lba, data),
        ATA => ata::write_sector(lba, data),
        _ => Err(NO_TARGET),
    }
}
pub(crate) fn flush_cache() -> Result<(), &'static str> {
    let result = match target() {
        SATA => ahci::flush(),
        NVME => nvme::flush(),
        ATA => ata::flush_cache(),
        _ => Err(NO_TARGET),
    };
    crate::diagnostics::trace::record(
        crate::diagnostics::trace::Event::Barrier,
        u16::from(result.is_err()),
    );
    #[cfg(feature = "installer-media")]
    if result.is_ok() {
        BARRIERS.fetch_add(1, Ordering::Relaxed);
    }
    result
}
pub(crate) fn sector_counts() -> (u64, u64) {
    match target() {
        SATA => ahci::counts(),
        NVME => {
            let (r, w, _) = nvme::counts();
            (r, w)
        }
        ATA => ata::sector_counts(),
        _ => (0, 0),
    }
}
