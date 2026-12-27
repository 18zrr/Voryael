//! ATA PIO driver for the primary IDE bus (I/O ports 0x1F0-0x1F7).

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::diagnostics;
use crate::io::{inb, inw, outb, outl, outw};
use crate::pci::device::Identity;

/// True after a successful IDENTIFY on the selected primary master.
static PRESENT: AtomicBool = AtomicBool::new(false);
static PIO32: AtomicBool = AtomicBool::new(false);
static SECTORS_READ: AtomicU64 = AtomicU64::new(0);
static SECTORS_WRITTEN: AtomicU64 = AtomicU64::new(0);
static MULTIPLE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(1);
static EXTENDED: AtomicBool = AtomicBool::new(false);
static CAPACITY: AtomicU64 = AtomicU64::new(0);
// The task file and data FIFO are shared by every mount on this channel.
// Pinning alone cannot exclude a transfer from a different processor.
static PRIMARY: crate::sync::SpinLock<Option<Identity>> = crate::sync::SpinLock::new(None);

fn check_owner(owner: &mut Option<Identity>) -> Result<(), &'static str> {
    if owner.is_some_and(Identity::io_enabled) {
        return Ok(());
    }
    // A changed decoder never authorizes reuse of an already mounted disk.
    *owner = None;
    PRESENT.store(false, Ordering::Release);
    Err("ATA primary controller unavailable")
}

/// Successful PIO sector transfers since boot, including filesystem metadata.
pub fn sector_counts() -> (u64, u64) {
    (
        SECTORS_READ.load(Ordering::Relaxed),
        SECTORS_WRITTEN.load(Ordering::Relaxed),
    )
}

/// Whether a readable ATA disk was detected at boot.
pub fn present() -> bool {
    PRESENT.load(Ordering::Relaxed)
}

const DATA: u16 = 0x1F0;
const SECTOR_COUNT: u16 = 0x1F2;
const LBA_LOW: u16 = 0x1F3;
const LBA_MID: u16 = 0x1F4;
const LBA_HIGH: u16 = 0x1F5;
const DRIVE_HEAD: u16 = 0x1F6;
const STATUS: u16 = 0x1F7;
const COMMAND: u16 = 0x1F7;
const ALT_STATUS: u16 = 0x3F6;

const STATUS_BSY: u8 = 1 << 7;
const STATUS_DRQ: u8 = 1 << 3;
const STATUS_ERR: u8 = 1 << 0;
const STATUS_DF: u8 = 1 << 5;

/// Select the host data port width once, before touching the primary bus.
/// Only a single enabled compatibility-mode controller can own port 0x1f0.
/// PIIX3 packs two ATA words per dword. Never infer this from drive IDENTIFY
/// data, change the timings, or try a different width after a partial write.
pub(crate) fn configure_primary(owner: Option<crate::pci::device::Function>) {
    *PRIMARY.lock() = owner
        .and_then(Identity::read)
        .filter(|id| id.class >> 16 == 0x0101 && id.class & 0x100 == 0 && id.io_enabled());
    let wide = owner.is_some_and(|crate::pci::device::Function(bus, slot, function)| {
        bus == 0
            && function == 1
            && core::arch::x86_64::__cpuid(1).ecx & (1 << 31) != 0
            && crate::pci::read(bus, slot, function, 0) == 0x7010_8086
            && crate::pci::read16(bus, slot, function, 0x40) & 0x8000 != 0 // IDETIM decode
    });
    PIO32.store(wide, Ordering::Relaxed);
    if wide {
        diagnostics::serial_puts("[ata] PIIX3 primary: 32-bit PIO writes\n");
    }
}

/// Read the full IDENTIFY capacity before mounting a whole foreign volume.
pub(crate) fn capacity() -> Option<usize> {
    identify().map(|(count, _, _)| count)
}

/// Never put a backup GPT at the saturated LBA28 capacity of a larger disk.
pub(crate) fn identify() -> Option<(usize, alloc::string::String, alloc::string::String)> {
    let mut bus = PRIMARY.lock();
    check_owner(&mut bus).ok()?;
    unsafe {
        if !wait_not_busy() {
            return None;
        }
        outb(DRIVE_HEAD, 0xa0);
        settle_bus();
        outb(COMMAND, 0xec);
        wait_phase(true).ok()?;
        let mut words = [0u16; 256];
        for word in &mut words {
            *word = inw(DATA);
        }
        wait_phase(false).ok()?;
        if words[49] & (1 << 9) == 0
            || (words[106] & 0xd000 == 0x5000 && words[117..119] != [256, 0])
        {
            return None;
        }
        let legacy = (usize::from(words[61]) << 16) | usize::from(words[60]);
        let sectors = if words[83] & 0xc400 == 0x4400 {
            let count = words[100..104]
                .iter()
                .rev()
                .fold(0usize, |n, &w| n << 16 | usize::from(w));
            if count < legacy || count > 1 << 48 || (count > 1 << 28 && words[83] & 0x2000 == 0) {
                return None;
            }
            count
        } else if legacy < 0x0fff_ffff {
            legacy
        } else {
            return None;
        };
        if sectors == 0 {
            return None;
        }
        EXTENDED.store(sectors > 1 << 28, Ordering::Relaxed);
        CAPACITY.store(sectors as u64, Ordering::Relaxed);
        {
            // Use only an already enabled READ MULTIPLE mode. Never change
            // the drive's transfer mode during read-only disk inspection.
            let count = words[59] as u8;
            let enabled = words[59] & 0x100 != 0
                && count.is_power_of_two()
                && count <= 128
                && count <= words[47] as u8;
            MULTIPLE.store(if enabled { count } else { 1 }, Ordering::Relaxed);
        }
        let text = |s: &[u16]| -> Option<alloc::string::String> {
            let mut bytes = [0; 40];
            for (dst, w) in bytes.chunks_exact_mut(2).zip(s) {
                dst.copy_from_slice(&w.to_be_bytes());
            }
            let field = core::str::from_utf8(&bytes[..s.len() * 2]).ok()?;
            crate::allocator::try_format(format_args!("{}", field.trim_matches([' ', '\0']))).ok()
        };
        let id = (sectors, text(&words[27..47])?, text(&words[10..20])?);
        PRESENT.store(true, Ordering::Release);
        Some(id)
    }
}

unsafe fn settle_bus() {
    for _ in 0..4 {
        inb(ALT_STATUS);
    }
}

/// Poll for the requested PIO phase. A device may clear BSY before DRQ
/// asserts; transferring a sector in that interval can lose a journal write.
unsafe fn wait_phase(data: bool) -> Result<(), &'static str> {
    settle_bus();
    for _ in 0..1_000_000 {
        let status = inb(STATUS);
        if status == 0 || status == 0xff {
            return Err("ATA device unavailable");
        }
        if status & STATUS_BSY == 0 {
            if status & (STATUS_ERR | STATUS_DF) != 0 {
                return Err("ATA device error");
            }
            if (status & STATUS_DRQ != 0) == data {
                return Ok(());
            }
        }
        core::hint::spin_loop();
    }
    Err("ATA PIO timeout")
}

/// Wait until BSY clears, with a bounded loop.
unsafe fn wait_not_busy() -> bool {
    for _ in 0..100_000 {
        if inb(STATUS) & STATUS_BSY == 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// Issue one bounded PIO command. The caller pins the bus and drains
/// every data phase. High task-file bytes precede low bytes on LBA48.
unsafe fn begin(lba: usize, count: usize, write: bool) -> Result<usize, &'static str> {
    let ext = EXTENDED.load(Ordering::Relaxed);
    if !(1..=128).contains(&count) || lba + count > if ext { 1 << 32 } else { 1 << 28 } {
        return Err("ATA range");
    }
    if !wait_not_busy() {
        return Err("ATA busy timeout");
    }
    outb(
        DRIVE_HEAD,
        if ext { 0xe0 } else { 0xe0 | (lba >> 24) as u8 },
    );
    settle_bus();
    if ext {
        outb(SECTOR_COUNT, 0);
        outb(LBA_LOW, (lba >> 24) as u8);
        outb(LBA_MID, 0);
        outb(LBA_HIGH, 0);
    }
    outb(SECTOR_COUNT, count as u8);
    outb(LBA_LOW, lba as u8);
    outb(LBA_MID, (lba >> 8) as u8);
    outb(LBA_HIGH, (lba >> 16) as u8);
    let multiple = if count == 1 {
        1
    } else {
        MULTIPLE.load(Ordering::Relaxed) as usize
    };
    outb(
        COMMAND,
        match (write, ext, multiple > 1) {
            (false, false, false) => 0x20,
            (false, false, true) => 0xc4,
            (false, true, false) => 0x24,
            (false, true, true) => 0x29,
            (true, false, false) => 0x30,
            (true, false, true) => 0xc5,
            (true, true, false) => 0x34,
            (true, true, true) => 0x39,
        },
    );
    Ok(multiple)
}

// Reject an entire out-of-range request before submitting even its first chunk.
fn check_range(lba: u32, count: usize) -> Result<(), &'static str> {
    let capacity = CAPACITY.load(Ordering::Relaxed);
    let limit = if EXTENDED.load(Ordering::Relaxed) {
        1 << 32
    } else {
        1 << 28
    };
    let max = capacity.min(limit);
    if u64::from(lba) + count as u64 > max {
        return Err("ATA range");
    }
    Ok(())
}

pub(crate) fn read_many(lba: u32, out: &mut [[u8; 512]]) -> Result<(), &'static str> {
    let mut bus = PRIMARY.lock();
    check_owner(&mut bus)?;
    check_range(lba, out.len())?;
    for (i, chunk) in out.chunks_mut(128).enumerate() {
        unsafe {
            let multiple = begin(lba as usize + i * 128, chunk.len(), false)?;
            for phase in chunk.chunks_mut(multiple) {
                wait_phase(true)?;
                core::arch::asm!("rep insw", in("dx") DATA,
                    inout("rdi") phase.as_mut_ptr() => _,
                    inout("rcx") phase.len() * 256 => _, options(nostack));
            }
            wait_phase(false)?;
        }
        SECTORS_READ.fetch_add(chunk.len() as u64, Ordering::Relaxed);
    }
    Ok(())
}

pub(crate) fn write_many(lba: u32, data: &[[u8; 512]]) -> Result<(), &'static str> {
    let mut bus = PRIMARY.lock();
    check_owner(&mut bus)?;
    check_range(lba, data.len())?;
    for (i, chunk) in data.chunks(128).enumerate() {
        unsafe {
            let multiple = begin(lba as usize + i * 128, chunk.len(), true)?;
            for phase in chunk.chunks(multiple) {
                wait_phase(true)?;
                // KVM can exit for each element of REP OUTS.
                if PIO32.load(Ordering::Relaxed) {
                    for &pair in phase.as_flattened().as_chunks::<4>().0 {
                        outl(DATA, u32::from_le_bytes(pair));
                    }
                } else {
                    for &word in phase.as_flattened().as_chunks::<2>().0 {
                        outw(DATA, u16::from_le_bytes(word));
                    }
                }
            }
            wait_phase(false)?;
        }
        SECTORS_WRITTEN.fetch_add(chunk.len() as u64, Ordering::Relaxed);
    }
    Ok(())
}

/// Read one 512-byte sector into `buffer`.
pub fn read_sector(lba: u32, buffer: &mut [u8; 512]) -> Result<(), &'static str> {
    read_many(lba, core::slice::from_mut(buffer))
}

/// Write one 512-byte sector at `lba`.
pub fn write_sector(lba: u32, data: &[u8; 512]) -> Result<(), &'static str> {
    write_many(lba, core::slice::from_ref(data))
}

/// Order journal phases on the primary master's write-back cache.
pub fn flush_cache() -> Result<(), &'static str> {
    let mut bus = PRIMARY.lock();
    check_owner(&mut bus)?;
    unsafe {
        if !wait_not_busy() {
            return Err("ATA busy timeout");
        }
        outb(DRIVE_HEAD, 0xE0);
        settle_bus();
        outb(
            COMMAND,
            if EXTENDED.load(Ordering::Relaxed) {
                0xea
            } else {
                0xe7
            },
        );
        wait_phase(false)?;
    }
    Ok(())
}
