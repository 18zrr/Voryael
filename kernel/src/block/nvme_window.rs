//! Sector ownership for a streaming NVMe request. The controller serializes
//! requests, but its hardware completion order is independent of LBA order.
//! Each slot owns two PRPs until the matching CID is consumed.
pub(crate) const SLOTS: usize = 8;
pub(crate) const SECTORS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Command {
    pub(crate) slot: usize,
    pub(crate) cid: u16,
    pub(crate) first: usize,
    pub(crate) end: usize,
    issued: u64,
}

pub(crate) struct Window {
    pending: [Option<Command>; SLOTS],
    next: usize,
    len: usize,
    width: usize,
    sectors: usize,
}

impl Window {
    pub(crate) fn new(len: usize, width: usize) -> Self {
        assert!((1..=SLOTS).contains(&width));
        Self { pending: [None; SLOTS], next: 0, len, width, sectors: SECTORS }
    }

    /// Validate every source before issuing even the first read. Keep the
    /// output index independent of the LBA, including for repeated addresses.
    pub(crate) fn indexed(lbas: &[u32], len: usize, width: usize, blocks: u64) -> Option<Self> {
        if lbas.len() != len || lbas.iter().any(|&lba| u64::from(lba) >= blocks) {
            return None;
        }
        Some(Self { sectors: 1, ..Self::new(len, width) })
    }

    /// Skip CIDs still in use, even if a single slow command survives a
    /// complete wrap of the queue's 16-bit identifier space.
    pub(crate) fn issue(&mut self, serial: &mut u16, now: u64) -> Option<Command> {
        if self.next == self.len { return None; }
        let slot = self.pending[..self.width].iter().position(Option::is_none)?;
        loop {
            *serial = serial.wrapping_add(1);
            if !self.pending.iter().flatten().any(|c| c.cid == *serial) { break; }
        }
        let end = self.next.saturating_add(self.sectors).min(self.len);
        let c = Command { slot, cid: *serial, first: self.next, end, issued: now };
        self.pending[slot] = Some(c);
        self.next = end;
        Some(c)
    }

    /// An unknown or duplicate completion never releases a slot.
    pub(crate) fn retire(&mut self, cid: u16) -> Option<Command> {
        self.pending.iter_mut().find(|p| p.is_some_and(|c| c.cid == cid))?.take()
    }

    /// Refilling an unrelated slot must not restart an older deadline.
    pub(crate) fn timeout(&self, now: u64, ticks: u64) -> Option<u64> {
        self.pending.iter().flatten()
            .map(|c| ticks.saturating_sub(now.wrapping_sub(c.issued))).min()
    }
}
