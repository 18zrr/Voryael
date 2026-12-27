//! Native TCP readiness beyond the eight descriptors of the original mask.
//! Each parked thread owns its interest list. Closing a watched descriptor
//! and revoking the destination both cancel the wait before reuse.
use super::{boxed, timer, Exclusive, InterruptFrame, Space, State, Streams};
use crate::{net::streams::Watch, process::Limits};
use alloc::vec::Vec;

const STRIDE: usize = 8; // u32 fd, u16 interests, u16 occurred

pub(super) struct Poll {
    destination: u64,
    watches: Vec<Watch>,
}

impl Poll {
    pub(super) fn overlaps(&self, start: u64, end: u64) -> bool {
        // The entire range was checked on entry, including addition.
        self.destination < end && self.destination + (self.watches.len() * STRIDE) as u64 > start
    }

    pub(super) fn watches(&self, fd: u64) -> bool {
        self.watches.iter().any(|w| u64::from(w.fd) == fd)
    }

    pub(super) fn sample(&mut self, streams: &Streams, space: &mut Space, expired: bool) -> Option<i64> {
        let count = streams.sample(&mut self.watches);
        if count < 0 { return Some(count); }
        if count == 0 && !expired { return None; }
        let out = match space.output(self.destination, self.watches.len() * STRIDE) {
            Ok(out) => out,
            Err(error) => return Some(error),
        };
        for (spec, watch) in out.chunks_exact_mut(STRIDE).zip(&self.watches) {
            spec[6..].copy_from_slice(&watch.occurred.to_le_bytes());
        }
        Some(count)
    }
}

impl Exclusive {
    pub(super) fn poll_sockets(&mut self, slot: usize, streams: &Streams, f: &InterruptFrame) -> Result<i64, i64> {
        let (destination, n, until) = (f.rdi, f.rsi as usize, f.rdx);
        if !(1..=Limits::SOCKETS).contains(&n) { return Err(-22); }
        if !self.space.valid(destination, n * STRIDE, true) { return Err(-14); }
        let input = self.space.data(destination, n * STRIDE).ok_or(-14i64)?;
        let mut watches = Vec::new();
        watches.try_reserve_exact(n).map_err(|_| -12i64)?;
        for entry in input.chunks_exact(STRIDE) {
            let fd = u32::from_le_bytes(entry[..4].try_into().unwrap());
            let interests = u16::from_le_bytes(entry[4..6].try_into().unwrap());
            if !(1..=3).contains(&interests) { return Err(-22); }
            watches.push(Watch { fd, interests, occurred: 0 });
        }
        let mut poll = Poll { destination, watches };
        if let Some(result) = poll.sample(streams, &mut self.space, timer::ticks() >= until) {
            return Ok(result);
        }
        let thread = &mut self.threads[slot];
        thread.poll = Some(boxed(poll)?);
        thread.state = State::Network { interests: 0, until };
        Ok(0)
    }
}
