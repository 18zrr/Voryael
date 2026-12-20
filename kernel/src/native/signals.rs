//! Non-queued signals for the isolated ELF thread group. User code owns
//! only the handler and return trampoline. The interrupted registers, SIMD
//! state, selectors and mask never come from an untrusted sigreturn frame.
use super::*;

const KILL: u64 = 9;
const STOP: u64 = 19;
const RESTORER: u64 = 0x0400_0000;
const UNMASKABLE: u64 = bit(KILL) | bit(STOP);
const fn bit(sig: u64) -> u64 { 1 << (sig - 1) }

#[derive(Clone, Copy)]
struct Action { handler: u64, flags: u64, restorer: u64, mask: u64 }
const DEFAULT: Action = Action { handler: 0, flags: 0, restorer: 0, mask: 0 };
// BSP only, inside a masked compatibility trap. No parallel service borrows it.
static mut ACTIONS: [Action; 64] = [DEFAULT; 64];

#[derive(Clone, Copy)]
pub(super) struct State {
    pub(super) mask: u64,
    pending: u64,
    active: Option<(ThreadContext, u64)>,
}

impl State {
    pub(super) const NEW: Self = Self { mask: 0, pending: 0, active: None };
}

pub(super) unsafe fn reset() { ACTIONS = [DEFAULT; 64]; }

fn executable(s: &Space, ptr: u64) -> bool {
    Space::index(ptr).is_some_and(|i| s.ptes[i] & (NX | 7) == 5)
}

fn ignored(action: Action, sig: u64) -> bool {
    action.handler == 1 || (action.handler == 0 && matches!(sig, 17 | 18 | 23 | 28))
}

fn action(s: &mut Space, g: &mut [Thread; 16], f: &interrupt::InterruptFrame) -> i64 {
    let sig = f.rdi;
    if !(1..=64).contains(&sig) || matches!(sig, KILL | STOP) || f.r10 != 8 { return -22; }
    let slot = unsafe { &mut ACTIONS[sig as usize - 1] };
    let mut new = None;
    if f.rsi != 0 {
        let Some(bytes) = s.data(f.rsi, 32) else { return -14 };
        let word = |i: usize| u64::from_ne_bytes(bytes[i..i+8].try_into().unwrap());
        let a = Action { handler: word(0), flags: word(8), restorer: word(16),
                         mask: word(24) & !UNMASKABLE };
        if a.flags & !RESTORER != 0 || (a.handler > 1 && a.flags & RESTORER == 0) { return -22; }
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
            for t in g { t.signals.pending &= !bit(sig); }
        }
    }
    0
}

fn send(g: &mut [Thread; 16], cur: usize, f: &interrupt::InterruptFrame) -> i64 {
    let (tid, sig) = match f.rax {
        62 if f.rdi == 1 => (0, f.rsi),
        200 => (f.rdi, f.rsi),
        234 if f.rdi == 1 => (f.rsi, f.rdx),
        _ => return -3,
    };
    if sig > 64 { return -22; }
    let dst = if f.rax == 62 {
        // Prefer the sender, then a live thread which accepts the signal.
        if sig == 0 || g[cur].signals.mask & bit(sig) == 0 { cur } else {
            g.iter().position(|t| t.tid != 0 && t.signals.mask & bit(sig) == 0).unwrap_or(cur)
        }
    } else {
        let Some(i) = g.iter().position(|t| t.tid != 0 && u64::from(t.tid) == tid)
            else { return -3 };
        i
    };
    if sig == 0 { return 0; }
    if matches!(sig, STOP | 20..=22) { return -95; } // no job control
    let a = unsafe { ACTIONS[sig as usize - 1] };
    if ignored(a, sig) { return 0; }
    let t = &mut g[dst];
    t.signals.pending |= bit(sig);
    if t.signals.mask & bit(sig) != 0 { return 0; }
    if a.handler == 0 { unsafe { native_finish(128 + sig) } }
    if dst != cur && t.signals.active.is_none() && (t.wait != 0 || t.poll_until.is_some()) {
        // Only a suspended peer can be parked here. Pipe and poll retries
        // backed RIP up to SYSCALL; EINTR must resume *after* that instruction.
        let frame = t.saved.stopped();
        if t.poll_until.take().is_some() || (t.wait != SLEEP && t.wait >= end_address()) {
            frame.regs.rip += 2;
        }
        frame.regs.rax = -4i64 as u64;
        unsafe { (*addr_of_mut!(WAITERS)).remove(dst) };
        t.wait = 0;
        t.expires = None;
    }
    0
}

pub(super) fn call(s: &mut Space, g: &mut [Thread; 16], cur: usize,
                   u: &mut UserFrame, fx: &mut crate::cpu::State) {
    let f = &mut u.regs;
    let result = match f.rax {
        13 => action(s, g, f),
        14 if f.r10 == 8 => {
            let mask = &mut g[cur].signals.mask;
            let mut next = *mask;
            if f.rsi != 0 {
                let Some(bytes) = s.data(f.rsi, 8) else { f.rax = -14i64 as u64; return };
                let set = u64::from_ne_bytes(bytes.try_into().unwrap());
                next = match f.rdi {
                    0 => *mask | set, 1 => *mask & !set, 2 => set,
                    _ => { f.rax = -22i64 as u64; return }
                };
            }
            if f.rdx != 0 && s.write(f.rdx, &mask.to_ne_bytes()).is_err() { -14 }
            else { *mask = next & !UNMASKABLE; 0 }
        }
        15 => {
            if let Some((mut saved, mask)) = g[cur].signals.active.take() {
                unsafe { wrmsr(0xc0000100, saved.restore(u, fx)) };
                g[cur].signals.mask = mask;
                return;
            }
            -22
        }
        127 if f.rsi == 8 => {
            let state = &g[cur].signals;
            if s.write(f.rdi, &(state.pending & state.mask).to_ne_bytes()).is_ok() { 0 } else { -14 }
        }
        62 | 200 | 234 => send(g, cur, f),
        _ => -22,
    };
    u.regs.rax = result as u64;
}

pub(super) fn deliver(s: &mut Space, thread: &mut Thread, u: &mut UserFrame, fx: &crate::cpu::State) {
    let state = &mut thread.signals;
    let ready = state.pending & !state.mask;
    if ready == 0 || state.active.is_some() { return; }
    let sig = u64::from(ready.trailing_zeros()) + 1;
    state.pending &= !bit(sig);
    let a = unsafe { ACTIONS[sig as usize - 1] };
    if ignored(a, sig) { return; }
    if a.handler == 0 { unsafe { native_finish(128 + sig) } }
    // Leave the interrupted red zone intact and align as for a SysV call.
    let sp = (u.sp.saturating_sub(128) & !15).saturating_sub(8);
    if !executable(s, a.handler) || !executable(s, a.restorer) ||
        s.write(sp, &a.restorer.to_ne_bytes()).is_err() {
        unsafe { native_finish(139) }
    }
    let mut saved = ThreadContext::EMPTY;
    saved.save(u, fx, unsafe { rdmsr(0xc0000100) });
    state.active = Some((saved, state.mask));
    state.mask |= a.mask | bit(sig);
    u.sp = sp;
    u.regs.rip = a.handler;
    u.regs.rdi = sig;
    u.regs.rflags &= !0x40500; // AC, DF and single-step
}
