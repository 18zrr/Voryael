//! Single-segment producer rings with a toggle-cycle link. Publish the
//! control word last: the controller can prefetch while software enqueues.
use crate::pci::device::{Dma, Result};
use core::sync::atomic::{fence, Ordering};

pub(super) struct Ring {
    pub page: Dma,
    next: usize,
    cycle: bool,
}
impl Ring {
    pub fn new(dev: crate::pci::device::Function, wide: bool) -> Result<Self> {
        Ok(Self {
            page: Dma::new(dev, wide)?,
            next: 0,
            cycle: true,
        })
    }
    fn write(&self, index: usize, param: u64, status: u32, ctrl: u32) {
        let w = index * 4;
        self.page.put64(w, param);
        self.page.put(w + 2, status);
        fence(Ordering::Release);
        self.page.put(w + 3, ctrl | u32::from(self.cycle));
    }
    pub fn push(&mut self, param: u64, status: u32, ctrl: u32) -> u64 {
        let addr = self.page.addr() + self.next as u64 * 16;
        self.write(self.next, param, status, ctrl);
        self.next += 1;
        if self.next == 255 {
            self.write(255, self.page.addr(), 0, 6 << 10 | 2);
            self.next = 0;
            self.cycle = !self.cycle;
        }
        addr
    }
}

#[derive(Clone, Copy)]
pub(super) struct Event {
    pub ptr: u64,
    pub status: u32,
    pub ctrl: u32,
}
impl Event {
    pub fn kind(self) -> u32 {
        (self.ctrl >> 10) & 63
    }
    pub fn slot(self) -> usize {
        (self.ctrl >> 24) as usize
    }
    pub fn ep(self) -> u8 {
        ((self.ctrl >> 16) & 31) as u8
    }
    pub fn code(self) -> u32 {
        self.status >> 24
    }
}
