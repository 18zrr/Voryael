//! Process and thread signals for the isolated ELF group. User code owns
//! only the handler and return trampoline. The interrupted registers, SIMD
//! state, selectors and mask never come from an untrusted sigreturn frame.
use super::*;
#[path = "signal_queue.rs"]
mod signal_queue;
#[path = "signal_frame.rs"]
mod signal_frame;

const KILL: u64 = 9;
const STOP: u64 = 19;
const SIGINFO: u64 = 4;
const RESTORER: u64 = 0x0400_0000;
const ONSTACK: u64 = 0x0800_0000;
const NODEFER: u64 = 0x4000_0000;
const RESETHAND: u64 = 0x8000_0000;
const UNMASKABLE: u64 = bit(KILL) | bit(STOP);
const fn bit(sig: u64) -> u64 { 1 << (sig - 1) }

#[derive(Clone, Copy)]
struct Action { handler: u64, flags: u64, restorer: u64, mask: u64 }
const DEFAULT: Action = Action { handler: 0, flags: 0, restorer: 0, mask: 0 };
pub(super) struct Actions {
    handlers: [Action; 64],
    process_pending: u64,
    queue: signal_queue::Queue,
}

pub(super) struct State {
    pub(super) mask: u64,
    pending: u64,
    saved_mask: Option<u64>,
    alternate: Option<core::ops::Range<u64>>,
    active: Vec<(ipc::Context, u64, u64)>,
}

impl State {
    pub(super) const fn new(mask: u64) -> Self {
        Self { mask, pending: 0, saved_mask: None, alternate: None, active: Vec::new() }
    }

    pub(super) fn poll_mask(&mut self, mask: u64) {
        self.saved_mask = Some(core::mem::replace(&mut self.mask, mask & !UNMASKABLE));
    }

    pub(super) fn restore_mask(&mut self) {
        if let Some(old) = self.saved_mask.take() { self.mask = old; }
    }

    pub(super) fn revoke(&mut self, start: u64, end: u64) {
        if self.alternate.as_ref().is_some_and(|r| r.start < end && r.end > start) {
            self.alternate = None;
        }
    }

    fn stack_record(&self, sp: u64) -> [u64; 3] {
        match &self.alternate {
            Some(r) => [r.start, u64::from(r.contains(&sp)), r.end - r.start],
            None => [0, 2, 0],
        }
    }

    /// x86-64 stack_t. Snapshot the new record before returning the old
    /// one. No user pointer or mutable alias survives as a kernel borrow.
    fn altstack(&mut self, s: &mut Space, sp: u64, new: u64, old: u64) -> i64 {
        let active = self.alternate.as_ref().is_some_and(|r| r.contains(&sp));
        let mut next = None;
        if new != 0 {
            if active { return -1; }
            let Some(data) = s.data(new, 24) else { return -14 };
            let base = u64::from_ne_bytes(data[..8].try_into().unwrap());
            let size = usize::from_ne_bytes(data[16..].try_into().unwrap());
            match u32::from_ne_bytes(data[8..12].try_into().unwrap()) {
                2 => {}
                0 if size < 2048 => return -12,
                0 if !s.valid(base, size, true) => return -14,
                0 => next = Some(base..base + size as u64),
                _ => return -22,
            }
        }
        if old != 0 {
            let mut out = [0; 24];
            for (dst, v) in out.chunks_exact_mut(8).zip(self.stack_record(sp)) {
                dst.copy_from_slice(&v.to_ne_bytes());
            }
            if s.write(old, &out).is_err() { return -14; }
        }
        if new != 0 { self.alternate = next; }
        0
    }
}

fn executable(s: &Space, ptr: u64) -> bool {
    Space::index(ptr).is_some_and(|i| s.ptes[i] & (NX | 7) == 5)
}

fn ignored(action: Action, sig: u64) -> bool {
    action.handler == 1 || (action.handler == 0 && matches!(sig, 17 | 18 | 23 | 28))
}

fn signals(t: &mut Thread) -> &mut State { &mut t.compat.as_mut().unwrap().signals }

/// Both synchronous and asynchronous recipients see the same reconstructed
/// sender. No padding or credentials come from a supplied siginfo record.
fn siginfo(info: &mut [u8], sig: u64, code: i32, value: u64) {
    info.fill(0);
    info[..4].copy_from_slice(&(sig as u32).to_ne_bytes());
    info[8..12].copy_from_slice(&code.to_ne_bytes());
    info[16..20].copy_from_slice(&1u32.to_ne_bytes());
    info[20..24].copy_from_slice(&(crate::native::identity() as u32).to_ne_bytes());
    info[24..32].copy_from_slice(&value.to_ne_bytes());
}

impl Actions {
pub(super) fn new() -> Self {
    Self { handlers: [DEFAULT; 64], process_pending: 0,
           queue: signal_queue::Queue::new(crate::process::limits().signals) }
}

pub(super) fn exit(&mut self, tid: u64) { self.queue.exit(tid); }

fn action(&mut self, s: &mut Space, g: &mut [Thread], f: &InterruptFrame) -> i64 {
    let sig = f.rdi;
    if !(1..=64).contains(&sig) || matches!(sig, KILL | STOP) || f.r10 != 8 { return -22; }
    let slot = &mut self.handlers[sig as usize - 1];
    let mut new = None;
    if f.rsi != 0 {
        let Some(bytes) = s.data(f.rsi, 32) else { return -14 };
        let word = |i: usize| u64::from_ne_bytes(bytes[i..i+8].try_into().unwrap());
        let a = Action { handler: word(0), flags: word(8), restorer: word(16),
                         mask: word(24) & !UNMASKABLE };
        if a.flags & !(SIGINFO | RESTORER | ONSTACK | NODEFER | RESETHAND) != 0 ||
            (a.handler > 1 && a.flags & RESTORER == 0) { return -22; }
        if a.handler > 1 && !(executable(s, a.handler) && executable(s, a.restorer)) { return -14; }
        new = Some(a);
    }
    if f.rdx != 0 {
        let mut bytes = [0; 32];
        for (out, v) in bytes.chunks_exact_mut(8).zip([slot.handler, slot.flags, slot.restorer, slot.mask]) {
            out.copy_from_slice(&v.to_ne_bytes());
        }
        if s.write(f.rdx, &bytes).is_err() { return -14; }
    }
    if let Some(a) = new {
        *slot = a;
        if ignored(a, sig) {
            self.queue.ignore(sig);
            self.process_pending &= !bit(sig);
            for t in g.iter_mut().filter(|t| t.run.is_some()) { signals(t).pending &= !bit(sig); }
        }
    }
    0
}

fn send(&mut self, s: &mut Space, g: &mut [Thread], f: &InterruptFrame) -> i64 {
    let (tid, sig) = match f.rax {
        62 if f.rdi <= 1 => (0, f.rsi),
        129 if f.rdi == 1 => (0, f.rsi),
        200 => (f.rdi, f.rsi),
        234 | 297 if f.rdi == 1 => (f.rsi, f.rdx),
        _ => return -3,
    };
    if sig > 64 { return -22; }
    let value = if matches!(f.rax, 129 | 297) {
        let address = if f.rax == 129 { f.rdx } else { f.r10 };
        let Some(info) = s.data(address, 128) else { return -14 };
        // Accept SI_QUEUE only. Never copy caller-supplied credentials,
        // kernel event codes, or padding into another thread's output.
        if i32::from_ne_bytes(info[8..12].try_into().unwrap()) != -1 { return -1; }
        Some(u64::from_ne_bytes(info[24..32].try_into().unwrap()))
    } else { None };
    let pending = if matches!(f.rax, 62 | 129) {
        &mut self.process_pending
    } else {
        let Some(t) = g.iter_mut().find(|t| t.run.is_some() && t.id == tid) else { return -3 };
        &mut signals(t).pending
    };
    if sig == 0 { return 0; }
    if matches!(sig, STOP | 20..=22) { return -95; } // no job control
    let a = self.handlers[sig as usize - 1];
    if ignored(a, sig) { return 0; }
    self.queue.send(tid, pending, sig, value).map_or_else(|e| e, |_| 0)
}

/// Consume one matching event before normal asynchronous delivery.
/// PID 1 and the launch's own UID are the only possible senders. A failed
/// siginfo copy leaves the signal available for a subsequent masked wait.
pub(super) fn receive(&mut self, s: &mut Space, thread: &mut Thread, set: u64) {
    let dest = thread.run().frame.user.regs.rsi;
    let tid = thread.id;
    let state = signals(thread);
    let pending = state.pending | self.process_pending;
    if pending & bit(KILL) != 0 || pending & set == 0 { return; }
    let sig = u64::from((pending & set).trailing_zeros()) + 1;
    let (target, mask) = if state.pending & bit(sig) != 0 { (tid, &mut state.pending) }
        else { (0, &mut self.process_pending) };
    let result = self.queue.take(target, mask, sig, |code, value| {
        if dest == 0 { return Ok(()); }
        siginfo(s.output(dest, 128)?, sig, code, value);
        Ok(())
    });
    thread.result(result.map_or_else(|e| e, |_| sig as i64));
    thread.wake();
}

pub(super) fn call(&mut self, s: &mut Space, g: &mut [Thread], cur: usize,
                   f: &InterruptFrame) -> Result<(), u64> {
    let result = match f.rax {
        13 => self.action(s, g, f),
        14 if f.r10 == 8 => {
            let mask = &mut signals(&mut g[cur]).mask;
            let mut next = *mask;
            if f.rsi != 0 {
                let Some(bytes) = s.data(f.rsi, 8) else { g[cur].result(-14); return Ok(()) };
                let set = u64::from_ne_bytes(bytes.try_into().unwrap());
                next = match f.rdi {
                    0 => *mask | set, 1 => *mask & !set, 2 => set,
                    _ => { g[cur].result(-22); return Ok(()) }
                };
            }
            if f.rdx != 0 && s.write(f.rdx, &mask.to_ne_bytes()).is_err() { -14 }
            else { *mask = next & !UNMASKABLE; 0 }
        }
        15 => {
            if let Some((saved, fs, mask)) = signals(&mut g[cur]).active.pop() {
                g[cur].run().frame = saved;
                g[cur].run().fs = fs;
                signals(&mut g[cur]).mask = mask;
                return Ok(());
            }
            -22
        }
        127 if f.rsi == 8 => {
            let state = signals(&mut g[cur]);
            let pending = (state.pending | self.process_pending) & state.mask;
            if s.write(f.rdi, &pending.to_ne_bytes()).is_ok() { 0 } else { -14 }
        }
        128 if f.r10 == 8 => {
            let Some(bytes) = s.data(f.rdi, 8) else { g[cur].result(-14); return Ok(()) };
            let set = u64::from_ne_bytes(bytes.try_into().unwrap()) & !UNMASKABLE;
            let until = if f.rdx == 0 { u64::MAX } else {
                match deadline(s, f.rdx, false, 1) {
                    Ok(t) => t,
                    Err(e) => { g[cur].result(e); return Ok(()); }
                }
            };
            if f.rsi != 0 && !s.valid(f.rsi, 128, true) { -14 }
            else {
                // Even a zero timeout checks pending signals at the same
                // joined boundary as a sender on a different CPU.
                g[cur].state = super::State::Signal { until, set };
                return Ok(());
            }
        }
        34 | 130 => {
            // pause/rt_sigsuspend: mask replacement and parking are a
            // single broker operation. Pending delivery runs before the
            // next election, including a signal already pending on entry.
            if f.rax == 130 {
                if f.rsi != 8 { g[cur].result(-22); return Ok(()); }
                let Some(set) = s.data(f.rdi, 8) else { g[cur].result(-14); return Ok(()) };
                signals(&mut g[cur]).poll_mask(u64::from_ne_bytes(set.try_into().unwrap()));
            }
            g[cur].state = super::State::Timed { until: u64::MAX, bits: 0 };
            return Ok(());
        }
        131 => {
            let sp = g[cur].run().frame.user.sp;
            signals(&mut g[cur]).altstack(s, sp, f.rdi, f.rsi)
        }
        62 | 129 | 200 | 234 | 297 => self.send(s, g, f),
        _ => -22,
    };
    g[cur].result(result);
    Ok(())
}

/// Called only at a stopped boundary. A signal interrupts a parked call
/// after SYSCALL; the kernel never trusts a user-provided sigreturn frame.
pub(super) fn deliver(&mut self, s: &mut Space, thread: &mut Thread) -> Result<bool, u64> {
    let tid = thread.id;
    let state = signals(thread);
    let ready = (state.pending | self.process_pending) & !state.mask;
    if ready == 0 { return Ok(false); }
    if ready & bit(KILL) != 0 { return Err(128 + KILL); }
    let sig = u64::from(ready.trailing_zeros()) + 1;
    let (target, mask) = if state.pending & bit(sig) != 0 { (tid, &mut state.pending) }
        else { (0, &mut self.process_pending) };
    let mut event = (0, 0);
    self.queue.take(target, mask, sig, |code, value| {
        event = (code, value);
        Ok(())
    }).unwrap();
    let a = self.handlers[sig as usize - 1];
    if ignored(a, sig) { return Ok(false); }
    if a.handler == 0 { return Err(128 + sig); }
    if state.active.len() == 8 { return Err(139); }
    state.active.try_reserve(1).map_err(|_| 517u64)?;
    if thread.state != super::State::Runnable {
        let mut result = -4;
        if let Some(p) = &thread.compat.as_ref().unwrap().pending { p.interrupt(s); }
        if let super::State::Timed { until, bits: 0 } = thread.state {
            let ptr = core::mem::take(&mut thread.compat.as_mut().unwrap().remaining);
            if ptr != 0 {
                let ns = until.saturating_sub(timer::monotonic());
                let mut out = [0; 16];
                out[..8].copy_from_slice(&(ns / 1_000_000_000).to_ne_bytes());
                out[8..].copy_from_slice(&(ns % 1_000_000_000).to_ne_bytes());
                if s.write(ptr, &out).is_err() { result = -14; }
            }
        }
        thread.result(result);
        thread.wake();
    }
    if !executable(s, a.handler) || !executable(s, a.restorer) { return Err(139); }
    let saved = thread.run().frame;
    let fs = thread.run().fs;
    let state = signals(thread);
    let old = state.saved_mask.unwrap_or(state.mask);
    let info = a.flags & SIGINFO != 0;
    let frame = signal_frame::Layout::new(saved.user.sp, state.alternate.as_ref(),
        a.flags & ONSTACK != 0, info, cpu::user_xstate()).ok_or(139u64)?;
    // Validate and materialize the complete frame before writing any byte.
    let out = s.output(frame.sp, frame.len).map_err(|_| 139u64)?;
    out[..8].copy_from_slice(&a.restorer.to_ne_bytes());
    if info {
        let f = &saved.user.regs;
        let regs = [f.r8, f.r9, f.r10, f.r11, f.r12, f.r13, f.r14, f.r15,
                    f.rdi, f.rsi, f.rbp, f.rbx, f.rdx, f.rax, f.rcx, saved.user.sp,
                    f.rip, f.rflags, f.cs | (saved.user.ss << 48), 0, 0, old, 0];
        frame.context(out, state.stack_record(saved.user.sp), regs, old, &saved.fx);
        siginfo(&mut out[signal_frame::INFO..signal_frame::INFO+128], sig, event.0, event.1);
    }
    state.saved_mask = None;
    state.active.push((saved, fs, old));
    state.mask |= a.mask;
    if a.flags & NODEFER == 0 { state.mask |= bit(sig); }
    if a.flags & RESETHAND != 0 { self.handlers[sig as usize - 1] = DEFAULT; }
    let u = &mut thread.run().frame.user;
    u.sp = frame.sp;
    u.regs.rip = a.handler;
    u.regs.rdi = sig;
    if info {
        u.regs.rsi = frame.sp + signal_frame::INFO as u64;
        u.regs.rdx = frame.sp + signal_frame::CONTEXT as u64;
    }
    u.regs.rflags &= !0x40500; // AC, DF and single-step
    Ok(true)
}
}
