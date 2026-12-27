//! Optional file-backed, single-writer crash journal. QEMU ivshmem-plain
//! revision 1 exposes a persistent host allocation through PCI BAR2. The
//! operator reserves this page by writing VCRASH01 before attaching it.
//! Never trust its contents as a pointer, size, string, or kernel command.
use crate::{diagnostics, pci::device::Function};
use core::sync::atomic::{fence, AtomicU64, AtomicUsize, Ordering::*};

const HEADER: u64 = u64::from_le_bytes(*b"VCRASH01");
const COMMIT: u32 = u32::from_le_bytes(*b"DONE");
const SLOT: usize = 256;
static DEST: AtomicUsize = AtomicUsize::new(0);
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

// CRC-32/ISO-HDLC over 248 little-endian bytes. Detect incomplete writes,
// not malicious modification by the owner of the file.
fn crc(words: &[u64; 31]) -> u32 {
    let mut value = !0u32;
    for word in words {
        for b in word.to_le_bytes() {
            value ^= b as u32;
            for _ in 0..8 {
                value = (value >> 1) ^ (0xedb88320 & (0u32.wrapping_sub(value & 1)));
            }
        }
    }
    !value
}

/// Called once per candidate on the BSP before any user roots exist. No
/// device interrupt, bus mastering, external memory allocator or filesystem.
pub(crate) fn probe(dev: Function) {
    if DEST.load(Relaxed) != 0 || core::arch::x86_64::__cpuid(1).ecx & (1 << 31) == 0 {
        return;
    }
    let Ok(bar) = dev.memory_prefix(2, 4096) else { return };
    let base = bar.base();
    // SAFETY: this permanent uncached, supervisor-only BAR is at least one
    // page. Use only naturally aligned, bounded volatile loads and stores.
    let read = |offset| unsafe { ((base + offset) as *const u64).read_volatile() };
    if read(0) != HEADER { return; }
    let mut previous = 0;
    let mut dest = SLOT;
    for offset in [SLOT, SLOT * 2] {
        let before = bar.get(offset + 252);
        if before != COMMIT { continue; }
        let words = core::array::from_fn(|i| read(offset + 8 * i));
        if words[0] > previous && crc(&words) == bar.get(offset + 248)
            && bar.get(offset + 252) == COMMIT
        {
            previous = words[0];
            dest = 3 * SLOT - offset;
        }
    }
    let Some(next) = previous.checked_add(1) else { return };
    SEQUENCE.store(next, Relaxed);
    DEST.store(base + dest, Release);
    diagnostics::serial_puts("[crash] journal previous=");
    diagnostics::serial_put_dec(previous);
    diagnostics::serial_puts("\n");
}

pub(super) struct Record(pub(super) [u64; 31]);

impl Record {
    pub(super) fn new(reason: u64, location: u64, cs: u64, flags: u64, error: u64) -> Self {
        let mut words = [0; 31];
        words[1] = reason;
        words[2] = location;
        words[3] = cs & 0xffff | (error & 0xffff) << 16;
        words[4] = flags & 0x003f_7fd7;
        words[5] = crate::timer::ticks();
        words[29] = u64::from_le_bytes(*b"TEXTREL1");
        if let Some(id) = super::build_id() {
            for (i, &byte) in id.iter().enumerate() {
                words[6 + i / 8] |= (byte as u64) << (8 * (i % 8));
            }
        }
        Self(words)
    }

    /// The winner of FATAL is the sole writer. Retain the previous slot
    /// until a later boot; publish the new marker only after the checksum.
    pub(super) fn publish(&mut self) {
        let dest = DEST.load(Acquire);
        if dest == 0 { return; }
        self.0[0] = SEQUENCE.load(Relaxed);
        let checksum = crc(&self.0);
        // SAFETY: probe publishes a fixed aligned slot, not a guest- or
        // host-supplied offset. No fallible operation or lock in this path.
        unsafe {
            let marker = (dest + 252) as *mut u32;
            marker.write_volatile(0);
            fence(SeqCst);
            for (i, &word) in self.0.iter().enumerate() {
                ((dest + 8 * i) as *mut u64).write_volatile(word);
            }
            ((dest + 248) as *mut u32).write_volatile(checksum);
            fence(SeqCst);
            marker.write_volatile(COMMIT);
            fence(SeqCst);
        }
    }
}
