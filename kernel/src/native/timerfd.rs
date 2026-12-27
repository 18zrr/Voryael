//! Descriptor timers in the compatibility broker. The heap contains only
//! armed descriptions. A periodic timer with unread expirations can account
//! for further overruns arithmetically, without waking an idle CPU per period.
use super::{pipes, timer, InterruptFrame, Object, Space, Table, CLOEXEC, NONBLOCK};
use alloc::collections::BinaryHeap;
use core::cmp::Reverse;

const SECOND: u64 = 1_000_000_000;
pub(super) type Alarms = BinaryHeap<Reverse<(u64, usize)>>;

pub(super) fn nanos(bytes: &[u8]) -> Result<u64, i64> {
    let sec = u64::from_ne_bytes(bytes[..8].try_into().unwrap());
    let ns = u64::from_ne_bytes(bytes[8..].try_into().unwrap());
    if sec > i64::MAX as u64 || ns >= SECOND { return Err(-22); }
    Ok(sec.saturating_mul(SECOND).saturating_add(ns))
}

fn timespec(bytes: &mut [u8], ns: u64) {
    bytes[..8].copy_from_slice(&(ns / SECOND).to_ne_bytes());
    bytes[8..].copy_from_slice(&(ns % SECOND).to_ne_bytes());
}

#[derive(Clone, Copy)]
pub(super) struct Timer {
    clock: u64,
    interval: u64,
    next: Option<u64>,
    count: u64,
}

impl Timer {
    pub(super) fn ready(self) -> bool { self.count != 0 }

    fn advance(&mut self, now: u64) {
        let Some(next) = self.next.filter(|&when| when <= now) else { return };
        let missed = (now - next).checked_div(self.interval).unwrap_or(0);
        self.count = self.count.saturating_add(missed.saturating_add(1));
        self.next = if self.interval == 0 { None } else {
            // The first deadline strictly after now, anchored to the
            // original start even when service was delayed by many periods.
            now.checked_add(self.interval - (now - next) % self.interval)
        };
    }

    fn snapshot(mut self, now: u64) -> [u8; 32] {
        self.advance(now);
        let mut bytes = [0; 32];
        timespec(&mut bytes[..16], self.interval);
        timespec(&mut bytes[16..], self.next.unwrap_or(0).saturating_sub(now));
        bytes
    }
}

impl Table {
    pub(in crate::native) fn armed(&self) -> bool { !self.alarms.is_empty() }

    pub(super) fn disarm(&mut self, index: usize, t: Timer) {
        if t.next.is_some() && !t.ready() {
            self.alarms.retain(|&Reverse((_, k))| k != index);
        }
    }

    pub(in crate::native) fn expire_timers(&mut self, now: u64) {
        while let Some(&Reverse((when, index))) = self.alarms.peek() {
            if when > now { break; }
            self.alarms.pop();
            let Object::Timer(t) = &mut self.objects[index].as_mut().unwrap().object
                else { unreachable!() };
            debug_assert_eq!(t.next, Some(when));
            t.advance(now);
            self.serial += 1;
            self.notify(index, 1);
        }
    }

    pub(super) fn read_timer(&mut self, s: &mut Space, index: usize, bufs: &[pipes::Buffer]) -> i64 {
        let Object::Timer(t) = &mut self.objects[index].as_mut().unwrap().object
            else { unreachable!() };
        t.advance(timer::monotonic());
        if t.next.is_some() && self.alarms.try_reserve(1).is_err() { return -12; }
        if let Err(e) = pipes::write_count(s, bufs, t.count) { return e; }
        t.count = 0;
        if let Some(when) = t.next { self.alarms.push(Reverse((when, index))); }
        8
    }

    pub(super) fn timer_control(&mut self, s: &mut Space, f: &InterruptFrame) -> Result<i64, i64> {
        if f.rax == 283 {
            if !matches!(f.rdi, 0 | 1 | 7) || f.rsi & !(NONBLOCK | CLOEXEC) != 0 { return Err(-22); }
            let t = Timer { clock: f.rdi, interval: 0, next: None, count: 0 };
            return self.add(Object::Timer(t), f.rsi).map(|fd| fd as i64);
        }
        let index = self.entry(f.rdi).ok_or(-9i64)?.index;
        let Object::Timer(old) = self.objects[index].as_ref().unwrap().object else { return Err(-22) };
        let now = timer::monotonic();
        if f.rax == 287 {
            s.write(f.rsi, &old.snapshot(now)).map_err(|_| -14i64)?;
            return Ok(0);
        }
        if f.rsi & !1 != 0 { return Err(-22); }
        // Stage both fields before writing old_value, which can alias input.
        let spec = s.data(f.rdx, 32).ok_or(-14i64)?;
        let interval = nanos(&spec[..16])?;
        let initial = nanos(&spec[16..])?;
        let mut new = Timer { clock: old.clock, interval, next: None, count: 0 };
        if initial != 0 {
            if f.rsi == 0 {
                new.next = Some(now.saturating_add(initial));
            } else {
                // Account for past periods in the selected clock first:
                // an absolute wall-clock deadline can predate boot.
                let clock_now = if old.clock == 0 { timer::unix_base()?.saturating_add(now) } else { now };
                new.next = Some(initial);
                new.advance(clock_now);
                new.next = new.next.map(|t| now.saturating_add(t - clock_now));
            }
        }
        if !new.ready() && new.next.is_some() && (old.next.is_none() || old.ready()) {
            self.alarms.try_reserve(1).map_err(|_| -12i64)?;
        }
        if f.r10 != 0 { s.write(f.r10, &old.snapshot(now)).map_err(|_| -14i64)?; }
        self.disarm(index, old);
        self.objects[index].as_mut().unwrap().object = Object::Timer(new);
        if let Some(when) = new.next.filter(|_| !new.ready()) {
            self.alarms.push(Reverse((when, index)));
        }
        self.serial += 1;
        self.notify(index, u16::from(new.ready()));
        Ok(0)
    }
}
