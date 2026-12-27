//! AMD I/O Virtualization Technology, legacy 4 KiB host translations.
//! The virtual Q35 unit exposes Invalidate All and a coherent command ring.
//! A store from COMPLETION_WAIT retires *both* commands; advancing the head
//! alone would only prove the hardware fetched the command.
use super::{ivrs, map, store, wait, zero_table, Bar, Frame, Function, Result};
use crate::{paging::PageRun, pci};
use core::sync::atomic::{fence, Ordering};

const TABLE_BYTES: usize = 65536 * 32;
const CONTROL: usize = 0x18;
const HEAD: usize = 0x2000;
const TAIL: usize = 0x2008;
const EVENT_TAIL: usize = 0x2018;
const STATUS: usize = 0x2020;
const RUNNING: u32 = 0x18;

pub(super) fn translation(next: usize) -> usize {
    // P, next translation level, IR, IW. A 4 KiB leaf has next level 0.
    1 | (next << 9) | (3 << 61)
}

pub(super) struct Controller {
    scope: ivrs::Description,
    table: PageRun,
    commands: Frame,
    _events: Frame,
    completion: Frame,
    sequence: u64,
    tail: usize,
}

impl Controller {
    pub(super) fn start(scope: ivrs::Description) -> Result<(Bar, Self)> {
        let config = |reg| pci::read(0, scope.device >> 3, scope.device & 7, reg);
        let cap = scope.capability;
        if config(0) != 0x1419_1022 || config(8) >> 8 != 0x080600
            || config(cap) & 0x0807_00ff != 0x0803_000f
            || u64::from(config(cap + 4) & !0x3fff) | (u64::from(config(cap + 8)) << 32) != scope.base
            || scope.base != 0xfed80000 {
            return Err("unqualified AMD-Vi PCI capability");
        }
        // SAFETY: the checksummed root-bus IVHD pair and the AMD function
        // agree on the Q35 unit's 16 KiB aperture.
        let regs = unsafe { map(pci::aperture::Owner::Iommu, scope.base, 0x4000) }?;
        if regs.get(CONTROL) != 0 || regs.get(CONTROL + 4) != 0 || regs.get(STATUS) != 0
            || regs.get(0x20) & 1 != 0 || regs.get(0x30) != scope.features as u32
            || regs.get(0x34) != (scope.features >> 32) as u32 {
            return Err("incompatible or firmware-owned AMD-Vi");
        }
        let table = PageRun::take(TABLE_BYTES, (1 << 52) - 1, 512).ok_or("no AMD-Vi device table")?;
        let commands = zero_table()?;
        let events = zero_table()?;
        let completion = zero_table()?;
        // SAFETY: an unpublished contiguous allocation, including entries
        // for every absent requester. Zero DTEs can mean pass-through, so
        // install V=1 and TV=0 everywhere before enabling the unit.
        unsafe {
            table.pointer().write_bytes(0, TABLE_BYTES);
            for i in 0..65536 {
                table.pointer().add(i * 32).cast::<u64>().write(1);
            }
            for i in (0..TABLE_BYTES).step_by(64) {
                core::arch::x86_64::_mm_clflush(table.pointer().add(i));
            }
        }
        fence(Ordering::SeqCst);
        regs.put64(0, table.physical() as u64 | (TABLE_BYTES / 4096 - 1) as u64);
        regs.put64(8, commands.physical() as u64 | (8 << 56)); // 256 x 16 bytes
        regs.put64(16, events.physical() as u64 | (8 << 56));
        for offset in [HEAD, TAIL, 0x2010, EVENT_TAIL] { regs.put64(offset, 0); }
        let mut unit = Self { scope, table, commands, _events: events, completion, sequence: 0, tail: 0 };
        // The published tables and rings cannot be freed on uncertain
        // enable or invalidation. All such timeouts are fatal.
        regs.put(CONTROL, 1 | (1 << 2) | (1 << 12));
        wait(50, || regs.get(STATUS) & RUNNING == RUNNING).expect("AMD-Vi enable timeout");
        unit.invalidate(regs);
        Ok((regs, unit))
    }

    pub(super) fn device(&self, Function(bus, slot, func): Function) -> Result<*mut u64> {
        if !self.scope.covers(bus, slot, func) || 8 * slot + func == self.scope.device {
            return Err("requester outside IVHD");
        }
        let offset = (8 * slot as usize + func as usize) * 32;
        Ok(self.table.pointer().wrapping_add(offset).cast())
    }

    pub(super) fn invalidate(&mut self, regs: Bar) {
        self.sequence = self.sequence.checked_add(1).expect("AMD-Vi completion sequence");
        // Only one pair can be outstanding, always 32-byte aligned. The
        // cookie is in a private frame outside all device address spaces.
        let p = self.commands.pointer().wrapping_add(self.tail).cast::<u64>();
        store(p, 8 << 60);
        store(p.wrapping_add(1), 0);
        store(p.wrapping_add(2), (1 << 60) | self.completion.physical() | 5);
        store(p.wrapping_add(3), self.sequence as usize);
        self.tail = (self.tail + 32) % 4096;
        fence(Ordering::SeqCst);
        regs.put(TAIL, self.tail as u32);
        wait(50, || {
            // SAFETY: only the remapper writes this aligned completion word.
            unsafe { self.completion.pointer().cast::<u64>().read_volatile() == self.sequence }
        }).expect("AMD-Vi invalidation timeout");
        fence(Ordering::SeqCst);
    }

    pub(super) fn status(&self, regs: Bar) -> (u32, u32, u64) {
        (regs.get(STATUS), regs.get(EVENT_TAIL) / 16, self.sequence)
    }
}
