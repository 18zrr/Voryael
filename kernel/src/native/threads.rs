//! Compatibility operations on the joined address-space owner. Untrusted
//! code uses the same per-CPU run queues and retirement fence as ABI v1.
//! No Linux emulation object can reach an application's native grants.
use super::*;
use crate::native::{end_address, BASE};
#[path = "signals.rs"]
mod signals;
#[path = "placement.rs"]
mod placement;

pub(super) struct ThreadInfo {
    nice: u8,
    clear: u64,
    robust: u64,
    remaining: u64,
    signals: signals::State,
    pending: Option<files::Pending>,
}

impl ThreadInfo {
    pub(super) fn new(mask: u64) -> Self {
        Self { nice: 0, clear: 0, robust: 0, remaining: 0, signals: signals::State::new(mask), pending: None }
    }

    pub(super) fn revoke(&mut self, start: u64, end: u64, unreadable: bool) -> bool {
        self.signals.revoke(start, end);
        if self.clear < end && self.clear.saturating_add(4) > start {
            self.clear = 0;
        }
        if self.robust < end && self.robust.saturating_add(24) > start {
            self.robust = 0;
        }
        if self.remaining < end && self.remaining.saturating_add(16) > start {
            // Report EFAULT on interruption; never write a remainder into
            // a new mapping that happens to reuse the original address.
            self.remaining = u64::MAX;
        }
        if self.pending.as_ref().is_some_and(|p| p.revoked(start, end, unreadable)) {
            self.pending = None;
            self.signals.restore_mask();
            return true;
        }
        false
    }
}

pub(super) struct Process {
    pub(super) files: files::Table,
    actions: signals::Actions,
    min_break: u64,
}

impl Process {
    pub(super) fn new(min_break: u64) -> Result<Box<Self>, &'static str> {
        boxed(Self {
            files: files::Table::new().map_err(|_| "no descriptors")?,
            actions: signals::Actions::new(), min_break,
        }).map_err(|_| "no compatibility process")
    }
}

fn deadline(s: &mut Space, ptr: u64, absolute: bool, clock: u64) -> Result<u64, i64> {
    let bytes = s.data(ptr, 16).ok_or(-14i64)?;
    let secs = u64::from_le_bytes(bytes[..8].try_into().unwrap());
    let ns = u64::from_le_bytes(bytes[8..].try_into().unwrap());
    if secs > i64::MAX as u64 || ns >= 1_000_000_000 { return Err(-22); }
    let duration = secs.saturating_mul(1_000_000_000).saturating_add(ns);
    // Two clock samples would shorten an absolute wait by the entire
    // interval between them, including any interrupt or descheduling.
    let until = if !absolute { timer::monotonic().saturating_add(duration) }
        else if clock == 0 { duration.saturating_sub(timer::unix_base()?) }
        else { duration };
    Ok(until.min(u64::MAX - 1))
}

impl Space {
    /// Only shared-file words have stable backing across virtual aliases.
    /// Revocation follows the address used to wait, even if a different
    /// alias of the same inode supplies the wakeup.
    fn futex_key(&self, address: u64, private: bool) -> crate::wait::Key {
        let pte = self.ptes[Space::index(address).unwrap()];
        if private || pte & files::SHARED == 0 { return address.into(); }
        let word = (1 << 63) | (pte & 0x000f_ffff_ffff_f000) | (address & (PAGE_SIZE - 1));
        crate::wait::Key { word, address }
    }
}

impl Exclusive {
    /// State changes are broker-owned. Delivery includes a signal sent by
    /// another CPU in the same round as the recipient's blocking syscall.
    /// Count live contexts here, before lending takes runnable register
    /// files out of the table. Include parked peers and skip retired slots.
    pub(super) fn resume_elf(&mut self) -> Result<usize, u64> {
        let mut live = 0;
        let mut cancelled = false;
        let process = self.compat.as_mut().unwrap();
        // HPET reads may require a VM exit. A runnable process without
        // armed timers or timed waits has no deadline to sample. Share a
        // single observation across all expirations at this boundary.
        let mut sample = None;
        let mut now = || *sample.get_or_insert_with(timer::monotonic);
        if process.files.armed() { process.files.expire_timers(now()); }
        for t in &mut self.threads {
            if t.run.is_none() { continue; }
            live += 1;
            if let State::Signal { set, .. } = t.state {
                process.actions.receive(&mut self.space, t, set);
            }
            let waiting = matches!(t.state, State::Timed { bits, .. } if bits != 0);
            if process.actions.deliver(&mut self.space, t)? {
                cancelled |= waiting;
                t.compat.as_mut().unwrap().pending = None;
                continue;
            }
            match t.state {
                State::Signal { until, .. } if until != u64::MAX && now() >= until => {
                    t.result(-11);
                    t.wake();
                }
                State::Timed { until, bits } if until != u64::MAX && now() >= until => {
                    cancelled |= bits != 0;
                    t.compat.as_mut().unwrap().remaining = 0;
                    t.result(if bits == 0 { 0 } else { -110 });
                    t.wake();
                }
                State::Io { timed } => {
                    let info = t.compat.as_mut().unwrap();
                    let pending = info.pending.as_ref().unwrap();
                    if !pending.ready(&process.files, if timed { now() } else { 0 }) { continue; }
                    let p = info.pending.take();
                    match process.files.io(&mut self.space, &t.run().frame.user.regs, p) {
                        Ok(n) => {
                            t.compat.as_mut().unwrap().signals.restore_mask();
                            t.result(n);
                            t.wake();
                        }
                        Err(next) => {
                            t.state = State::Io { timed: next.timed() };
                            t.compat.as_mut().unwrap().pending = Some(next);
                        }
                    }
                }
                _ => {}
            }
        }
        // The entire group is stopped until this pass finishes. Purge all
        // expired subscriptions before a signal handler can reuse a slot.
        if cancelled {
            self.waiters.retain(|slot| matches!(self.threads[slot].state,
                State::Timed { bits, .. } if bits != 0));
        }
        Ok(live)
    }

    /// Decode clone_args once. A TID destination can overlap the input,
    /// so all fields must be copied before admitting the new thread.
    fn clone3(&mut self, current: usize, f: &InterruptFrame) -> Result<i64, i64> {
        let size = f.rsi as usize;
        if size < 64 { return Err(-22); }
        if size > PAGE_SIZE as usize { return Err(-7); }
        let args = self.space.data(f.rdi, size).ok_or(-14i64)?;
        if args.get(88..).is_some_and(|tail| tail.iter().any(|&v| v != 0)) { return Err(-7); }
        // No requested PIDs, cgroup, exit signal, pidfd or detached flag.
        // Accept zero extension from newer callers through a page.
        let field = |i: usize| u64::from_ne_bytes(args[i..i+8].try_into().unwrap());
        let flags = field(0);
        if args[64..].iter().any(|&v| v != 0) || field(8) != 0 || field(32) != 0
            || flags & 0x400000 != 0 || field(40) == 0 || field(48) < 8 {
            return Err(-22);
        }
        let top = field(40).checked_add(field(48)).ok_or(-22i64)?;
        if field(40) < BASE || top > end_address() { return Err(-14); }
        let legacy = InterruptFrame {
            rdi: flags, rsi: top, rdx: field(24), r10: field(16), r8: field(56), ..*f
        };
        self.clone_thread(current, &legacy)
    }

    fn clone_thread(&mut self, current: usize, f: &InterruptFrame) -> Result<i64, i64> {
        // Only pthread-style shared VM/files/signal handlers are supported.
        let flags = f.rdi;
        const REQUIRED: u64 = 0x100 | 0x200 | 0x400 | 0x800 | 0x10000;
        if flags & REQUIRED != REQUIRED ||
            flags & !(REQUIRED | 0x40000 | 0x80000 | 0x100000 | 0x200000 | 0x400000 | 0x1000000) != 0 {
            return Err(-22);
        }
        let s = &mut self.space;
        if !f.rsi.checked_sub(8).is_some_and(|p| s.valid(p, 8, true))
            || (flags & 0x80000 != 0 && !s.valid(f.r8, 8, true))
            || (flags & 0x100000 != 0 && !s.valid(f.rdx, 4, true))
            || (flags & 0x1000000 != 0 && !s.valid(f.r10, 4, true)) { return Err(-14); }
        let slot = self.threads.iter().position(|t| t.state == State::Free).unwrap_or(self.threads.len());
        // Robust mutexes reserve the two high bits for WAITERS and OWNER_DIED.
        if slot >= self.limit || self.last_id >= 0x3fff_ffff { return Err(-11); }
        if slot == self.threads.len() { self.threads.try_reserve(1).map_err(|_| -12i64)?; }
        let id = self.last_id + 1;
        let inherited = self.threads[current].compat.as_ref().unwrap();
        let mut info = boxed(ThreadInfo::new(inherited.signals.mask))?;
        info.nice = inherited.nice;
        if flags & 0x200000 != 0 { info.clear = f.r10; }
        let parent = self.threads[current].run();
        let mut run = Run::new(slot, id, parent.affinity)?;
        run.entity.nice(info.nice);
        run.policy = parent.policy;
        run.fs = if flags & 0x80000 != 0 { f.r8 } else { parent.fs };
        run.frame = parent.frame;
        run.frame.user.sp = f.rsi;
        run.frame.user.regs.rax = 0;
        run.resume = true;
        // No visible TID store before all allocations and checks succeeded.
        // Either output can straddle two demand-zero pages. Claim both
        // ranges before exposing a child ID to the parent.
        if flags & 0x100000 != 0 { s.prime_output(f.rdx, 4).map_err(|_| -12i64)?; }
        if flags & 0x1000000 != 0 { s.prime_output(f.r10, 4).map_err(|_| -12i64)?; }
        let bytes = (id as u32).to_ne_bytes();
        if flags & 0x100000 != 0 { s.write(f.rdx, &bytes).map_err(|_| -14i64)?; }
        if flags & 0x1000000 != 0 { s.write(f.r10, &bytes).map_err(|_| -14i64)?; }
        let thread = Thread { state: State::Runnable, id, detached: true,
            run: Some(run), compat: Some(info), ..FREE };
        if slot == self.threads.len() { self.threads.push(thread); } else { self.threads[slot] = thread; }
        self.last_id = id;
        Ok(id as i64)
    }

    fn notify(&mut self, key: u64, count: usize, bits: u32) -> i64 {
        self.waiters.wake_matching(key, count, |slot, index| {
            let t = &mut self.threads[slot];
            if !matches!(t.state, State::Timed { bits: wanted, .. } if bits & wanted != 0) { return false; }
            t.result(i64::from(index));
            t.wake();
            true
        }) as i64
    }

    /// No peer can change a word or its descriptor between the first
    /// comparison and publication. Keep only the resolved wait keys.
    fn waitv(&mut self, slot: usize, f: &InterruptFrame) -> Result<i64, i64> {
        const SIZE: usize = 24;
        let count = f.rsi as usize;
        if f.rdx != 0 || !(1..=crate::wait::MAX_VECTOR).contains(&count) { return Err(-22); }
        let s = &mut self.space;
        let until = if f.r10 == 0 { u64::MAX } else {
            if !matches!(f.r8, 0 | 1) { return Err(-22); }
            deadline(s, f.r10, true, f.r8)?
        };
        if !s.valid(f.rdi, count * SIZE, false) { return Err(-14); }
        self.waiters.park_vector(slot, count, |i| {
            let row = s.data(f.rdi + (i * SIZE) as u64, SIZE).ok_or(-14i64)?;
            let expected = u64::from_ne_bytes(row[..8].try_into().unwrap());
            let addr = u64::from_ne_bytes(row[8..16].try_into().unwrap());
            // Read flags and the required zero reserved field together.
            let flags = u64::from_ne_bytes(row[16..].try_into().unwrap());
            if !matches!(flags, 2 | 130) || expected > u32::MAX.into() || addr % 4 != 0 {
                return Err(-22);
            }
            if s.data(addr, 4).ok_or(-14i64)? != (expected as u32).to_ne_bytes() { return Err(-11); }
            Ok(s.futex_key(addr, flags & 128 != 0))
        })?;
        if until != u64::MAX && timer::monotonic() >= until {
            self.waiters.remove(slot);
            return Err(-110);
        }
        self.threads[slot].state = State::Timed { until, bits: !0 };
        Ok(0)
    }

    fn futex(&mut self, slot: usize, f: &InterruptFrame) -> Result<i64, i64> {
        let op = f.rsi & 127;
        if f.rdi % 4 != 0 || f.rsi & !0x1ff != 0 { return Err(-22); }
        if f.rsi & 256 != 0 && op != 9 { return Err(-38); }
        let bits = if matches!(op, 9 | 10) { f.r9 as u32 } else { !0 };
        if bits == 0 { return Err(-22); }
        let value = u32::from_ne_bytes(self.space.data(f.rdi, 4).ok_or(-14i64)?.try_into().unwrap());
        let private = f.rsi & 128 != 0;
        let key = self.space.futex_key(f.rdi, private);
        match op {
            0 | 9 if value != f.rdx as u32 => Err(-11),
            0 | 9 => {
                let until = if f.r10 == 0 { u64::MAX } else {
                    deadline(&mut self.space, f.r10, op == 9, u64::from(f.rsi & 256 == 0))?
                };
                // A later wake in this joined batch must not claim an
                // already-expired wait before the next timer sweep.
                if until != u64::MAX && timer::monotonic() >= until { return Err(-110); }
                self.waiters.park(slot, key)?;
                self.threads[slot].state = State::Timed { until, bits };
                Ok(0)
            }
            1 | 10 => Ok(self.notify(key.word, f.rdx as u32 as usize, bits)),
            3 | 4 => {
                let wake = f.rdx as i32;
                let count = f.r10 as i32;
                if wake < 0 || count < 0 || f.r8 % 4 != 0 || f.rdi == f.r8 { return Err(-22); }
                if op == 4 && value != f.r9 as u32 { return Err(-11); }
                if !self.space.valid(f.r8, 4, false) { return Err(-14); }
                let target = self.space.futex_key(f.r8, private);
                self.waiters.requeue(key.word, target, wake as usize, count as usize, |i, index| {
                    self.threads[i].result(i64::from(index));
                    self.threads[i].wake();
                }).map(|n| n as i64)
            }
            5 => {
                let first = f.rdx as i32;
                let second = f.r10 as i32;
                if first < 0 || second < 0 || f.r8 % 4 != 0 { return Err(-22); }
                // Every peer is on the kernel root. Resolve demand/COW
                // before changing either queue; even two aliases of one
                // word observe one update and cannot wake a thread twice.
                let old = u32::from_ne_bytes(self.space.data(f.r8, 4).ok_or(-14i64)?.try_into().unwrap());
                let (new, matched) = crate::wait::wake_op(old, f.r9 as u32)?;
                self.space.output(f.r8, 4)?.copy_from_slice(&new.to_ne_bytes());
                let mut n = self.notify(key.word, first as usize, !0);
                if matched {
                    n += self.notify(self.space.futex_key(f.r8, private).word, second as usize, !0);
                }
                Ok(n)
            }
            _ => Err(-38),
        }
    }

    /// Register or query the x86-64 non-PI robust list in this launch.
    /// The head remains a user address; the kernel holds no borrowed data.
    fn robust_list(&mut self, slot: usize, f: &InterruptFrame) -> Result<i64, i64> {
        if f.rax == 273 {
            if f.rsi != 24 { return Err(-22); }
            if f.rdi != 0 && !self.space.valid(f.rdi, 24, false) { return Err(-14); }
            self.threads[slot].compat.as_mut().unwrap().robust = f.rdi;
        } else {
            let t = if f.rdi == 0 { &self.threads[slot] } else {
                self.threads.iter().find(|t| t.id == f.rdi && t.run.is_some()).ok_or(-3i64)?
            };
            let head = t.compat.as_ref().unwrap().robust;
            for ptr in [f.rsi, f.rdx] {
                if !self.space.valid(ptr, 8, true) { return Err(-14); }
                self.space.prime_output(ptr, 8).map_err(|_| -12i64)?;
            }
            self.space.write(f.rdx, &24u64.to_ne_bytes()).map_err(|_| -14i64)?;
            self.space.write(f.rsi, &head.to_ne_bytes()).map_err(|_| -14i64)?;
        }
        Ok(0)
    }

    fn owner_died(&mut self, entry: u64, offset: i64, tid: u32, pending: bool) {
        const WAITERS: u32 = 1 << 31;
        const DIED: u32 = 1 << 30;
        // Tagged pointers denote priority-inheritance locks. Leave them alone.
        if entry == 0 || entry & 1 != 0 { return; }
        let Some(key) = entry.checked_add_signed(offset) else { return };
        if key % 4 != 0 { return; }
        let Some(data) = self.space.data(key, 4) else { return };
        let value = u32::from_ne_bytes(data.try_into().unwrap());
        let owner = value & !(WAITERS | DIED);
        if owner == tid {
            // Every peer is on the kernel root. Read, compare and store
            // form one operation with respect to user writes and requeue.
            let next = (value & WAITERS) | DIED;
            if self.space.write(key, &next.to_ne_bytes()).is_err() || value & WAITERS == 0 {
                return;
            }
        } else if !pending || owner != 0 {
            return;
        }
        self.notify(self.space.futex_key(key, false).word, 1, !0);
    }

    /// Execute before clear_child_tid and slot reuse. A corrupt link, loop,
    /// unmapped word or stale owner can never trap the exit path in the list.
    fn release_mutexes(&mut self, slot: usize) {
        let tid = self.threads[slot].id as u32;
        let head = self.threads[slot].compat.as_ref().unwrap().robust;
        if head == 0 { return; }
        let Some(record) = self.space.data(head, 24) else { return };
        let mut entry = u64::from_ne_bytes(record[..8].try_into().unwrap());
        let offset = i64::from_ne_bytes(record[8..16].try_into().unwrap());
        let pending = u64::from_ne_bytes(record[16..].try_into().unwrap());
        for _ in 0..2048 {
            let node = entry & !1;
            if node == head || node == 0 { break; }
            let Some(link) = self.space.data(node, 8) else { break };
            let next = u64::from_ne_bytes(link.try_into().unwrap());
            if node != (pending & !1) { self.owner_died(entry, offset, tid, false); }
            if (next & !1) == node { break; }
            entry = next;
        }
        self.owner_died(pending, offset, tid, true);
    }

    fn set_break(&mut self, addr: u64) -> i64 {
        let old = self.space.heap_end;
        if addr < self.compat.as_ref().unwrap().min_break || addr > self.space.heap_limit {
            return old as i64;
        }
        let first = Space::index(old.next_multiple_of(PAGE_SIZE)).unwrap();
        let end = Space::index(addr.next_multiple_of(PAGE_SIZE)).unwrap();
        if end > first {
            if self.space.ptes.last_used(first..end).is_some()
                || self.space.prepare_tables(first..end).is_err() { return old as i64; }
            self.space.ptes.fill(first..end, crate::native::anonymous::zero_leaf(3));
        }
        if end < first {
            self.space.ptes.fill(end..first, 0);
            self.space.window.retire(end..first);
            self.space.trim_tables(end..first);
            self.revoke(addr.next_multiple_of(PAGE_SIZE), old.next_multiple_of(PAGE_SIZE), true);
        }
        self.space.heap_end = addr;
        addr as i64
    }

    pub(super) fn elf_call(&mut self, slot: usize, f: &InterruptFrame) -> Result<(), u64> {
        let result = match f.rax {
            0 | 1 | 7 | 17..=20 | 23 | 232 | 270 | 271 | 281 | 295 | 296 | 327 | 328 | 441 => {
                let thread = &mut self.threads[slot];
                let info = thread.compat.as_mut().unwrap();
                let (set, size) = match f.rax {
                    270 if f.r9 != 0 => {
                        // The sixth raw pselect6 argument is a pointer to
                        // { sigmask pointer, sigset size }, not the mask.
                        let Some(pair) = self.space.data(f.r9, 16) else {
                            thread.result(-14);
                            return Ok(());
                        };
                        (u64::from_ne_bytes(pair[..8].try_into().unwrap()),
                         u64::from_ne_bytes(pair[8..].try_into().unwrap()))
                    }
                    271 => (f.r10, f.r8),
                    281 | 441 => (f.r8, f.r9),
                    _ => (0, 0),
                };
                if set != 0 {
                    if size != 8 { thread.result(-22); return Ok(()); }
                    let Some(mask) = self.space.data(set, 8) else { thread.result(-14); return Ok(()) };
                    info.signals.poll_mask(u64::from_ne_bytes(mask.try_into().unwrap()));
                }
                let files = &mut self.compat.as_mut().unwrap().files;
                if files.armed() { files.expire_timers(timer::monotonic()); }
                match files.io(&mut self.space, f, None) {
                    Ok(n) => { info.signals.restore_mask(); n }
                    Err(p) => {
                        thread.state = State::Io { timed: p.timed() };
                        info.pending = Some(p);
                        return Ok(());
                    }
                }
            }
            12 => self.set_break(f.rdi),
            13..=15 | 34 | 62 | 127..=131 | 200 | 234 | 297 => {
                return self.compat.as_mut().unwrap().actions.call(&mut self.space, &mut self.threads, slot, f);
            }
            35 | 230 => {
                let (ptr, flags, clock) = if f.rax == 35 { (f.rdi, 0, 1) } else { (f.rdx, f.rsi, f.rdi) };
                if !matches!(clock, 0 | 1 | 7) || flags > 1 { -22 } else {
                    match deadline(&mut self.space, ptr, flags == 1, clock) {
                        Err(e) => e,
                        Ok(until) => {
                            let rem = if flags != 0 { 0 } else if f.rax == 35 { f.rsi } else { f.r10 };
                            self.threads[slot].compat.as_mut().unwrap().remaining =
                                if rem == 0 || self.space.valid(rem, 16, true) { rem } else { u64::MAX };
                            self.threads[slot].state = State::Timed { until, bits: 0 };
                            0
                        }
                    }
                }
            }
            56 => self.clone_thread(slot, f).unwrap_or_else(|e| e),
            435 => self.clone3(slot, f).unwrap_or_else(|e| e),
            60 => {
                self.release_mutexes(slot);
                self.compat.as_mut().unwrap().actions.exit(self.threads[slot].id);
                let clear = self.threads[slot].compat.as_ref().unwrap().clear;
                if clear != 0 && self.space.write(clear, &0u32.to_ne_bytes()).is_ok() {
                    self.notify(self.space.futex_key(clear, false).word, usize::MAX, !0);
                }
                self.threads[slot] = FREE;
                if self.threads.iter().all(|t| t.state == State::Free) { return Err(f.rdi & 255); }
                return Ok(());
            }
            140 | 141 => placement::priority(&mut self.threads, slot, f),
            158 => match f.rdi {
                0x1002 if f.rsi == 0 || (BASE..end_address()).contains(&f.rsi) => {
                    self.threads[slot].run().fs = f.rsi;
                    0
                }
                0x1003 => {
                    let fs = self.threads[slot].run().fs;
                    if self.space.write(f.rsi, &fs.to_le_bytes()).is_err() { -14 } else { 0 }
                }
                _ => -22,
            },
            202 => self.futex(slot, f).unwrap_or_else(|e| e),
            449 => self.waitv(slot, f).unwrap_or_else(|e| e),
            203 | 204 => placement::affinity(&mut self.space, &mut self.threads, slot, f),
            218 => {
                self.threads[slot].compat.as_mut().unwrap().clear = f.rdi;
                self.threads[slot].id as i64
            }
            273 | 274 => self.robust_list(slot, f).unwrap_or_else(|e| e),
            309 => {
                let origin = self.threads[slot].run().previous.unwrap() as u32;
                placement::getcpu(&mut self.space, f.rdi, f.rsi, origin)
            }
            _ => {
                let result = self.compat.as_mut().unwrap().files.syscall(&mut self.space, f);
                if result >= 0 && ((f.rax == 9 && f.r10 & 16 != 0) || f.rax == 11 ||
                                   (f.rax == 10 && f.rdx & 2 == 0)) {
                    let end = f.rdi + f.rsi.next_multiple_of(PAGE_SIZE);
                    self.revoke(f.rdi, end, f.rax != 10 || f.rdx == 0);
                }
                result
            }
        };
        self.threads[slot].result(result);
        Ok(())
    }
}
