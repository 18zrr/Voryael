//! Comet Lake GT2 bring-up (8086:9bc4 only).
//! Adapted from Nyx's Gen9 BLT and plane register definitions under Apache-2.0;
//! see LICENSES/Nyx-graphics.txt. No panel or render engine takeover.
use crate::{
    pci::{
        self,
        device::{wait, Bar, Dma, Result},
    },
    sync::SpinLock,
};
use alloc::{format, string::String};

const DEVICE: u32 = 0x9bc4_8086;
const RING_GVA: u32 = 0x1000_0000;
const TARGET_GVA: u32 = RING_GVA + 4096;
const COLOR: u32 = 0xff35_c891;
const FENCE: u32 = 0x6274_6c31;
static DRIVER: SpinLock<Option<Driver>> = SpinLock::new(None);

struct Driver {
    display: [Bar; 3],
    ring: Bar,
    wake: Bar,
    ack: Bar,
    tlb: Bar,
    ptes: Bar,
    commands: Dma,
    target: Dma,
    poisoned: bool,
}

impl Driver {
    fn probe() -> Result<Self> {
        if pci::read(0, 2, 0, 0) != DEVICE || pci::read(0, 2, 0, 8) >> 16 != 0x0300 {
            return Err("requires Comet Lake GT2 8086:9bc4 at 00:02.0");
        }
        let low = pci::read(0, 2, 0, 0x10);
        if low & 15 != 4 || pci::read16(0, 2, 0, 4) & 2 == 0 {
            return Err("firmware has not assigned the Intel register window");
        }
        // GTTMMADR on this ID is a 16 MiB register/GGTT aperture. Do not
        // size-probe or disable a BAR through which firmware is scanning out.
        let base = (u64::from(pci::read(0, 2, 0, 0x14)) << 32) | u64::from(low & !15);
        if base == 0 || base % (16 << 20) != 0 || base >= 1 << 48 {
            return Err("invalid GTTMMADR");
        }
        let page = |off| unsafe { pci::device::map(pci::aperture::Owner::IntelDisplay, base + off, 4096) };
        Ok(Self {
            commands: Dma::new(pci::device::Function(0, 2, 0), false)?,
            target: Dma::new(pci::device::Function(0, 2, 0), false)?,
            poisoned: false,
            display: [page(0x70000)?, page(0x71000)?, page(0x72000)?],
            ring: page(0x22000)?,
            wake: page(0xa000)?,
            ack: page(0x130000)?,
            tlb: page(0x101000)?,
            ptes: page(0x800000 + u64::from(RING_GVA / 4096) * 8)?,
        })
    }

    fn planes(&self) -> String {
        let mut info = String::from("Comet Lake inherited scanout:");
        for (pipe, b) in self.display.iter().enumerate() {
            for plane in 0..3 {
                let bank = 0x100 * plane;
                let ctl = b.get(bank + 0x180);
                if ctl == u32::MAX || ctl >> 31 == 0 {
                    continue;
                }
                let size = b.get(bank + 0x190);
                info.push_str(&format!(
                    " {}{} {}x{} at GGTT {:#x};",
                    char::from(b'A' + pipe as u8),
                    plane + 1,
                    (size & 0x1fff) + 1,
                    ((size >> 16) & 0x1fff) + 1,
                    b.get(bank + 0x19c) & !4095
                ));
            }
        }
        info
    }

    fn flush_tlb(&self) {
        self.tlb.put(8, 1);
        let _ = self.tlb.get(8);
    }

    fn exercise(&mut self) -> Result<()> {
        if self.poisoned {
            return Err("Intel BLT quarantined until reboot");
        }
        // Do not change bus-master policy, commandeer a live ring, replace
        // mapped GGTT pages, enable GuC, or reset the primary display engine.
        if pci::read16(0, 2, 0, 4) & 4 == 0 {
            return Err("bus mastering disabled");
        }
        if self.wake.get(0x188) & 1 != 0 {
            return Err("forcewake already owned");
        }
        self.wake.put(0x188, 0x0001_0001);
        let result = wait(10, || self.ack.get(0x44) & 1 != 0).and_then(|_| self.submit());
        self.wake.put(0x188, 0x0001_0000);
        result
    }

    fn submit(&mut self) -> Result<()> {
        let ring = self.ring;
        if ring.get(0x3c) & 1 != 0 || ring.get(0x34) != 0 || ring.get(0x30) != 0 {
            return Err("BLT ring is not in reset state");
        }
        if (0..4).any(|i| self.ptes.get(i * 4) != 0) {
            return Err("test GGTT range occupied");
        }
        let saved_start = ring.get(0x38);
        let saved_ctl = ring.get(0x3c);
        // XY_COLOR_BLT into private memory, flush, MI_STORE_DATA_IMM fence.
        let words = [
            0x5430_0005,
            0x03f0_0040,
            0,
            0x0004_0004,
            TARGET_GVA,
            0,
            COLOR,
            0,
            (0x26 << 23) | 2,
            0,
            0,
            0,
            (0x20 << 23) | (1 << 22) | 2,
            TARGET_GVA + 256,
            0,
            FENCE,
        ];
        for (i, word) in words.iter().enumerate() {
            self.commands.put(i, *word)
        }
        for i in 0..80 {
            self.target.put(i, 0)
        }
        unsafe {
            for i in (0..320).step_by(64) {
                core::arch::x86_64::_mm_clflush(self.target.ptr().add(i))
            }
            core::arch::x86_64::_mm_clflush(self.commands.ptr());
            core::arch::x86_64::_mm_mfence();
        }
        self.ptes.put64(0, self.commands.addr() | 7);
        self.ptes.put64(8, self.target.addr() | 7);
        self.flush_tlb();
        ring.put(0x38, RING_GVA);
        ring.put(0x3c, 1);
        ring.put(0x30, 64);
        let done = wait(50, || {
            unsafe {
                core::arch::x86_64::_mm_clflush(self.target.ptr().add(256));
                core::arch::x86_64::_mm_mfence();
            }
            self.target.get(64) == FENCE
        });
        ring.put(0x3c, 0);
        if wait(10, || ring.get(0x3c) & 1 == 0).is_err() || done.is_err() {
            // A late DMA must never target recycled memory. Keep both mappings
            // and frames for the lifetime of the kernel; require a cold reset.
            self.poisoned = true;
            return Err("BLT completion timeout; reboot required");
        }
        ring.put(0x30, 0);
        ring.put(0x34, 0);
        ring.put(0x38, saved_start);
        ring.put(0x3c, saved_ctl);
        self.ptes.put64(0, 0);
        self.ptes.put64(8, 0);
        self.flush_tlb();
        for row in 0..4 {
            unsafe {
                core::arch::x86_64::_mm_clflush(self.target.ptr().add(64 * row));
                core::arch::x86_64::_mm_mfence();
            }
            if (0..4).any(|x| self.target.get(row * 16 + x) != COLOR) {
                return Err("Intel BLT readback mismatch");
            }
        }
        Ok(())
    }
}

/// Explicit selection; the experimental path is never invoked by display discovery.
pub fn command(arg: &str) -> Result<String> {
    if crate::wm::safe_mode() {
        return Err("safe graphics: firmware only");
    }
    if !matches!(arg, "intel-info 00:02.0" | "intel-blt 00:02.0") {
        return Err("select 00:02.0 explicitly");
    }
    let mut slot = DRIVER.lock();
    if slot.is_none() {
        *slot = Some(Driver::probe()?);
    }
    let driver = slot.as_mut().unwrap();
    if arg.starts_with("intel-info") {
        return Ok(driver.planes());
    }
    if !crate::limine::cmdline()
        .split_ascii_whitespace()
        .any(|s| s == "intel-blt-test")
    {
        return Err("test requires intel-blt-test on the disposable boot entry");
    }
    driver.exercise()?;
    Ok("Intel BLT: private 4x4 color and fence verified".into())
}
