//! x86-64 select and pselect6. Snapshot the three input masks while the
//! process is stopped. A sleeping request owns only the selected bits and
//! descriptor generations, never a reference into the calling process.
use super::{timer, timerfd, Buffer, InterruptFrame, Pending, Request, Space, Table, Vec, Watch};

// Readable includes EOF; an error is returned by either read or write.
// The exceptional set asks for urgent data, not for HUP or ERR.
const READY: [u16; 3] = [1 | 64 | 128 | 8 | 16, 4 | 256 | 512 | 8, 2];
const SECOND: u64 = 1_000_000_000;

pub(super) struct Selection {
    sets: [Buffer; 3],
    watches: Vec<Watch>,
    timeout: Buffer,
    micros: bool,
}

impl Selection {
    fn snapshot(files: &Table, s: &mut Space, f: &InterruptFrame, now: u64) -> Result<(Self, u64), i64> {
        let n = f.rdi as i32;
        // Existing high descriptors survive a soft RLIMIT_NOFILE reduction.
        if n < 0 || n as usize > files.limit { return Err(-22); }
        let n = n as usize;
        let words = n.div_ceil(64);
        let sets = [f.rsi, f.rdx, f.r10].map(|addr|
            Buffer { addr, len: if addr == 0 { 0 } else { words * 8 } });
        let micros = f.rax == 23;
        let mut timeout = Buffer::default();
        let until = if f.r8 == 0 {
            u64::MAX
        } else {
            let value = s.data(f.r8, 16).ok_or(-14i64)?;
            let delta = if micros {
                let sec = u64::from_ne_bytes(value[..8].try_into().unwrap());
                let us = u64::from_ne_bytes(value[8..].try_into().unwrap());
                if sec > i64::MAX as u64 || us >= 1_000_000 { return Err(-22); }
                sec.saturating_mul(SECOND).saturating_add(us * 1000)
            } else {
                timerfd::nanos(value)?
            };
            // Both raw Linux calls return the remainder when writable.
            // Never acquire a new output right when a parked call resumes.
            if delta != 0 && s.valid(f.r8, 16, true) {
                timeout = Buffer { addr: f.r8, len: 16 };
            }
            now.saturating_add(delta).min(u64::MAX - 1)
        };
        for b in sets {
            if !s.valid(b.addr, b.len, true) { return Err(-14); }
        }
        let mut watches = Vec::new();
        for i in 0..words {
            let mut input = [0u64; 3];
            for (mask, b) in input.iter_mut().zip(sets) {
                if b.len == 0 { continue; }
                let bytes = s.data(b.addr + (i * 8) as u64, 8).ok_or(-14i64)?;
                *mask = u64::from_ne_bytes(bytes.try_into().unwrap());
            }
            let mut used = (input[0] | input[1] | input[2]) & (u64::MAX >> (64 - (n - i * 64).min(64)));
            watches.try_reserve(used.count_ones() as usize).map_err(|_| -12i64)?;
            while used != 0 {
                let bit = used.trailing_zeros();
                used &= used - 1;
                let fd = (i * 64) as i32 + bit as i32;
                let entry = files.entry(fd as u64).ok_or(-9i64)?;
                let mut events = 0;
                for (j, mask) in input.iter().enumerate() {
                    if mask & (1 << bit) != 0 { events |= 1 << j; }
                }
                watches.push(Watch { fd, events, revents: 0, generation: Some(entry.generation) });
            }
        }
        Ok((Self { sets, watches, timeout, micros }, until))
    }

    pub(super) fn overlaps(&self, start: u64, end: u64) -> bool {
        self.timeout.overlaps(start, end) || self.sets.iter().any(|b| b.overlaps(start, end))
    }

    pub(super) fn remainder(&self, s: &mut Space, until: u64) {
        if self.timeout.len == 0 { return; }
        let ns = until.saturating_sub(timer::monotonic());
        let mut out = [0; 16];
        out[..8].copy_from_slice(&(ns / SECOND).to_ne_bytes());
        let fraction = (ns % SECOND) / if self.micros { 1000 } else { 1 };
        out[8..].copy_from_slice(&fraction.to_ne_bytes());
        // The remainder is advisory. Failure cannot undo delivered readiness.
        let _ = s.write(self.timeout.addr, &out);
    }

    fn scan(&mut self, files: &Table) -> Result<i64, i64> {
        let mut count = 0;
        for watch in &mut self.watches {
            let entry = files.entry(watch.fd as u64).ok_or(-9i64)?;
            if Some(entry.generation) != watch.generation { return Err(-9); }
            let state = files.readiness(entry.index, u16::MAX);
            watch.revents = 0;
            for (j, mask) in READY.iter().enumerate() {
                if watch.events & (1 << j) != 0 && state & mask != 0 {
                    watch.revents |= 1 << j;
                    count += 1;
                }
            }
        }
        Ok(count)
    }

    fn copy_out(&self, s: &mut Space) -> Result<(), i64> {
        // The mappings may alias. Claim every destination before exposing
        // results, then publish sets in read, write, exceptional order.
        for b in self.sets {
            if !s.valid(b.addr, b.len, true) { return Err(-14); }
            s.prime_output(b.addr, b.len).map_err(|_| -12i64)?;
        }
        for (j, b) in self.sets.iter().enumerate() {
            if b.len == 0 { continue; }
            // max-fds <= 16384, so each individual mask fits in one page
            // worth of disjoint offsets, including unaligned destinations.
            let out = s.output(b.addr, b.len)?;
            out.fill(0);
            for w in &self.watches {
                if w.revents & (1 << j) != 0 {
                    out[w.fd as usize / 8] |= 1 << (w.fd % 8);
                }
            }
        }
        Ok(())
    }
}

impl Table {
    pub(super) fn select(&self, s: &mut Space, f: &InterruptFrame, old: Option<Pending>) -> Result<i64, Pending> {
        let now = timer::monotonic();
        let (mut sel, until) = if let Some(p) = old {
            let Request::Select(sel) = p.request else { return Ok(-22) };
            (sel, p.until)
        } else {
            match Selection::snapshot(self, s, f, now) {
                Ok(pair) => pair,
                Err(e) => return Ok(e),
            }
        };
        let count = match sel.scan(self) {
            Ok(n) => n,
            Err(e) => return Ok(e),
        };
        if count == 0 && now < until {
            return Err(Pending { serial: self.serial, until, request: Request::Select(sel) });
        }
        if let Err(e) = sel.copy_out(s) { return Ok(e); }
        sel.remainder(s, until);
        Ok(count)
    }
}
