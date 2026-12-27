//! Launch-local readiness queues. Registrations are keyed by both the
//! numeric fd and the open description. A dup keeps the latter alive.
//! Only the joined file broker can edit the index or consume a queue.
use super::{InterruptFrame, Object, Space, Table, CLOEXEC};
use alloc::collections::VecDeque;

const IN: u16 = 1 | 64;
const OUT: u16 = 4 | 256;
const ALWAYS: u16 = 8 | 16;
const ONESHOT: u32 = 1 << 30;
const EDGE: u32 = 1 << 31;
const RECORD: usize = 12; // packed x86_64 epoll_event: u32 events, u64 data

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Key {
    target: usize,
    poller: usize,
    fd: u64,
}

pub(super) struct Interest {
    key: Key,
    mask: u32,
    data: [u8; 8],
    pending: u16,
    armed: bool,
}

#[derive(Default)]
pub(super) struct Poller {
    queue: VecDeque<Key>,
    count: usize,
}

impl Poller {
    pub(super) fn ready(&self) -> bool { !self.queue.is_empty() }
}

impl Table {
    // Interests are sorted by (target, poller, fd). Return the exclusive
    // end of this poller's aliases of the target at `start`.
    fn alias_end(&self, start: usize) -> usize {
        let key = self.interests[start].key;
        let mut end = start + 1;
        while self.interests.get(end).is_some_and(|w|
            w.key.target == key.target && w.key.poller == key.poller) {
            end += 1;
        }
        end
    }

    fn poller(&mut self, index: usize) -> &mut Poller {
        let Object::Poller(p) = &mut self.objects[index].as_mut().unwrap().object
            else { unreachable!() };
        p
    }

    // Return true when an existing queued key needs removal. Callers
    // compact once per affected queue, even for thousands of dup aliases.
    fn refresh(&mut self, i: usize, state: u16, trigger: u16) -> bool {
        let watch = &mut self.interests[i];
        if !watch.armed { return false; }
        let ready = state & (watch.mask as u16 | ALWAYS);
        let queued = watch.pending != 0;
        if !queued && ready & trigger == 0 { return false; }
        watch.pending = ready;
        let key = watch.key;
        if !queued {
            // ADD reserved one slot per registration. Waking a waiter
            // after committing an I/O operation cannot fail allocation.
            self.poller(key.poller).queue.push_back(key);
        }
        queued && ready == 0
    }

    /// The target is the first sort field, so only its subscribers need a
    /// visit. An already queued record reflects current readiness, including
    /// data drained by a different thread before the waiter runs.
    pub(super) fn notify(&mut self, target: usize, trigger: u16) {
        if self.interests.is_empty() { return; }
        let mut i = self.interests.partition_point(|w| w.key.target < target);
        if self.interests.get(i).is_none_or(|w| w.key.target != target) { return; }
        let state = self.readiness(target, u16::MAX);
        while let Some(w) = self.interests.get(i).filter(|w| w.key.target == target) {
            let poller = w.key.poller;
            let end = self.alias_end(i);
            let mut prune = false;
            for n in i..end { prune |= self.refresh(n, state, trigger); }
            if prune {
                let watches = &self.interests[i..end];
                let Object::Poller(p) = &mut self.objects[poller].as_mut().unwrap().object
                    else { unreachable!() };
                p.queue.retain(|k| {
                    if k.target != target { return true; }
                    if state == 0 { return false; }
                    let n = watches.binary_search_by_key(&k.fd, |w| w.key.fd).unwrap();
                    watches[n].pending != 0
                });
            }
            i = end;
        }
    }

    pub(super) fn stream_changed(&mut self, index: usize, write: bool) {
        let trigger = if write { IN } else { OUT };
        if let Object::Pipe { index: pipe, .. } = self.objects[index].as_ref().unwrap().object {
            let p = self.pipes[pipe].as_ref().unwrap();
            let peer = if write { p.reader } else { p.writer };
            if let Some(other) = peer { self.notify(other, trigger); }
            self.notify(index, 0);
        } else {
            self.notify(index, trigger);
        }
    }

    fn forget_interest(&mut self, i: usize) {
        let watch = self.interests.remove(i);
        let poller = self.poller(watch.key.poller);
        poller.count -= 1;
        if watch.pending != 0 { poller.queue.retain(|&k| k != watch.key); }
    }

    pub(super) fn unwatch(&mut self, index: usize) {
        if self.interests.is_empty() { return; }
        if matches!(self.objects[index].as_ref().unwrap().object, Object::Poller(_)) {
            self.interests.retain(|w| w.key.poller != index);
        } else {
            let first = self.interests.partition_point(|w| w.key.target < index);
            let mut i = first;
            while let Some(w) = self.interests.get(i).filter(|w| w.key.target == index) {
                let poller = w.key.poller;
                let end = self.alias_end(i);
                let queued = self.interests[i..end].iter().any(|w| w.pending != 0);
                let p = self.poller(poller);
                p.count -= end - i;
                if queued { p.queue.retain(|k| k.target != index); }
                i = end;
            }
            self.interests.drain(first..i);
        }
    }

    pub(super) fn epoll_control(&mut self, s: &mut Space, f: &InterruptFrame) -> Result<i64, i64> {
        if f.rax != 233 {
            let flags = if f.rax == 213 {
                if f.rdi as i32 <= 0 { return Err(-22); }
                0
            } else { f.rdi };
            if flags & !CLOEXEC != 0 { return Err(-22); }
            return self.add(Object::Poller(Poller::default()), flags).map(|fd| fd as i64);
        }
        let poller = self.entry(f.rdi).ok_or(-9i64)?.index;
        let target = self.entry(f.rdx).ok_or(-9i64)?.index;
        if poller == target || !matches!(self.objects[poller].as_ref().unwrap().object, Object::Poller(_)) {
            return Err(-22);
        }
        match self.objects[target].as_ref().unwrap().object {
            Object::Pipe { .. } | Object::Event { .. } | Object::Timer(_) => {}
            Object::Poller(_) => return Err(-95), // no nesting
            _ => return Err(-1),
        }
        let key = Key { target, poller, fd: f.rdx };
        let pos = self.interests.binary_search_by_key(&key, |w| w.key);
        if f.rsi == 2 {
            self.forget_interest(pos.map_err(|_| -2i64)?);
        } else {
            if !matches!(f.rsi, 1 | 3) { return Err(-22); }
            let bytes = s.data(f.r10, RECORD).ok_or(-14i64)?;
            let mask = u32::from_ne_bytes(bytes[..4].try_into().unwrap());
            if mask & !(u32::from(IN | OUT | ALWAYS) | ONESHOT | EDGE) != 0 { return Err(-22); }
            let data = bytes[4..].try_into().unwrap();
            let index = match (f.rsi, pos) {
                (1, Ok(_)) => return Err(-17),
                (1, Err(i)) => {
                    if self.interests.len() == self.limit { return Err(-28); }
                    self.interests.try_reserve(1).map_err(|_| -12i64)?;
                    let p = self.poller(poller);
                    p.queue.try_reserve(p.count + 1 - p.queue.len()).map_err(|_| -12i64)?;
                    p.count += 1;
                    self.interests.insert(i, Interest { key, mask, data, pending: 0, armed: true });
                    i
                }
                (_, Err(_)) => return Err(-2),
                (_, Ok(i)) => {
                    let w = &mut self.interests[i];
                    w.mask = mask;
                    w.data = data;
                    w.armed = true;
                    i
                }
            };
            if self.refresh(index, self.readiness(target, u16::MAX), u16::MAX) {
                self.poller(poller).queue.retain(|&k| k != key);
            }
        }
        self.serial += 1;
        Ok(0)
    }

    pub(super) fn epoll_wait(&mut self, index: usize, s: &mut Space, addr: u64, max: usize) -> i64 {
        let Object::Poller(p) = &mut self.objects[index].as_mut().unwrap().object else { return -22 };
        let count = max.min(p.queue.len());
        if count == 0 { return 0; }
        // Validate and provision the complete copy before popping anything,
        // including one-shot records. Write one packed record at a time to
        // avoid forming a mutable slice across repeated shared-file aliases.
        if !s.valid(addr, count * RECORD, true) { return -14; }
        if s.prime_output(addr, count * RECORD).is_err() { return -12; }
        for n in 0..count {
            let key = p.queue.pop_front().unwrap();
            let i = self.interests.binary_search_by_key(&key, |w| w.key).unwrap();
            let watch = &mut self.interests[i];
            let mut record = [0; RECORD];
            record[..4].copy_from_slice(&u32::from(watch.pending).to_ne_bytes());
            record[4..].copy_from_slice(&watch.data);
            s.write(addr + (n * RECORD) as u64, &record).expect("preflighted event");
            if watch.mask & (ONESHOT | EDGE) == 0 {
                p.queue.push_back(key);
            } else {
                watch.armed = watch.mask & ONESHOT == 0;
                watch.pending = 0;
            }
        }
        self.serial += 1;
        count as i64
    }
}
