//! Fixed boot target. An absent selected device is an I/O error, never a fallback write.
use crate::{ata, nvme};
use core::sync::atomic::{AtomicBool, Ordering};
static NVME: AtomicBool = AtomicBool::new(false);
pub(crate) fn init() {
    NVME.store(nvme::init(), Ordering::Release);
}
pub(crate) fn selected_nvme() -> bool {
    NVME.load(Ordering::Acquire)
}
pub(crate) fn present() -> bool {
    if selected_nvme() {
        nvme::available()
    } else {
        ata::present()
    }
}
pub(crate) fn read_sector(lba: u32, out: &mut [u8; 512]) -> Result<(), &'static str> {
    if selected_nvme() {
        nvme::read(lba, out)
    } else {
        ata::read_sector(lba, out)
    }
}
pub(crate) fn write_sector(lba: u32, data: &[u8; 512]) -> Result<(), &'static str> {
    if selected_nvme() {
        nvme::write(lba, data)
    } else {
        ata::write_sector(lba, data)
    }
}
pub(crate) fn flush_cache() -> Result<(), &'static str> {
    if selected_nvme() {
        nvme::flush()
    } else {
        ata::flush_cache()
    }
}
pub(crate) fn sector_counts() -> (u64, u64) {
    if selected_nvme() {
        let (r, w, _) = nvme::counts();
        (r, w)
    } else {
        ata::sector_counts()
    }
}
