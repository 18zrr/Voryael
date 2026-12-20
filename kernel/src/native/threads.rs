//! Small thread group for Linux startup. Context switches only at a user
//! trap boundary; every thread has its own general registers, FPU and TLS.
use super::*;
use crate::interrupt::UserFrame;
#[path = "signals.rs"]
mod signals;

#[derive(Clone,Copy)]
struct Thread {
    saved: ThreadContext,
    tid: u32,
    affinity: u32,
    clear: u64,
    wait: u64,
    poll_until: Option<u64>,
    expires: Option<u64>,
    signals: signals::State,
}
const SLEEP: u64 = u64::MAX;
const FREE: Thread = Thread { saved: ThreadContext::EMPTY, tid:0, affinity:1, clear:0, wait:0, poll_until:None,
    expires: None, signals: signals::State::NEW };
static mut GROUP: [Thread;16] = [FREE;16];
static mut CURRENT: usize = 0;
static mut ID: u32 = 1;
static mut QUEUE: crate::scheduler::Queue<16> = crate::scheduler::Queue::new();
static mut WAITERS: crate::wait::Waiters<16> = crate::wait::Waiters::new();

unsafe fn group() -> &'static mut [Thread;16] {
    &mut *addr_of_mut!(GROUP)
}

pub(super) fn schedule(u: &mut UserFrame,fx:&mut crate::cpu::State) {
    unsafe {
        let g = group();
        let cur = CURRENT;
        loop {
            let mut ready = 0;
            let mut timed = false;
            let mut now = None;
            for (i,t) in g.iter_mut().enumerate() {
                if t.tid == 0 { continue; }
                if let Some(end) = t.expires {
                    if *now.get_or_insert_with(timer::monotonic) >= end {
                        let f = if i == cur { &mut *u } else { t.saved.stopped() };
                        f.regs.rax = if t.wait == SLEEP { 0 } else { -110i64 as u64 };
                        (*addr_of_mut!(WAITERS)).remove(i);
                        t.wait = 0;
                        t.expires = None;
                    } else { timed = true; }
                }
                if t.wait == 0 { ready |= 1 << i; }
            }
            if let Some(i) = (*addr_of_mut!(QUEUE)).pick_at(cur, ready, crate::task::timestamp()) {
                if cur == i { return; }
                if g[cur].tid!=0 {
                    g[cur].saved.save(u, fx, rdmsr(0xc0000100));
                }
                wrmsr(0xc0000100, g[i].saved.restore(u, fx));
                CURRENT=i;
                return;
            }
            if timed && timer::ticks() < DEADLINE {
                // Native entry is pinned. The PIT advances time, but no
                // other CPU or nested IRQ can access this thread group.
                asm!("sti", "hlt", "cli", options(nostack));
                continue;
            }
            log::serial_puts("[runelf] no runnable threads\n");
            native_finish(513);
        }
    }
}

pub(super) fn init() {
    unsafe {
        group().fill(FREE);
        CURRENT = 0;
        ID = 1;
        QUEUE = crate::scheduler::Queue::new();
        (*addr_of_mut!(QUEUE)).resume(crate::task::timestamp());
        WAITERS = crate::wait::Waiters::new();
        signals::reset();
        group()[0].tid=1;
        group()[0].affinity = crate::smp::online_mask();
    }
    files::reset();
    pipes::reset();
}

pub(super) fn affinity() -> u32 {
    unsafe { group()[CURRENT].affinity }
}

pub(super) fn getcpu(s: &mut Space, cpu: u64, node: u64, origin: u32) -> i64 {
    if [cpu, node].iter().any(|&p| p != 0 && !s.valid(p, 4, true)) { return -14; }
    if cpu != 0 { s.write(cpu, &origin.to_ne_bytes()).unwrap(); }
    if node != 0 { s.write(node, &0u32.to_ne_bytes()).unwrap(); }
    0
}

fn placement(s: &mut Space, g: &mut [Thread; 16], cur: usize, f: &interrupt::InterruptFrame) -> i64 {
    let target = if f.rdi == 0 { cur } else {
        let Some(i) = g.iter().position(|t| t.tid != 0 && t.tid as u64 == f.rdi)
            else { return -3 };
        i
    };
    if f.rax == 204 {
        if f.rsi < 8 || f.rsi % 8 != 0 { return -22; }
        return if s.write(f.rdx, &(g[target].affinity as u64).to_ne_bytes()).is_ok() { 8 } else { -14 };
    }
    let len = f.rsi.min(4) as usize;
    let Some(bytes) = s.data(f.rdx, len) else { return -14 };
    let mut mask = [0; 4];
    mask[..len].copy_from_slice(bytes);
    match crate::smp::affinity(u32::from_ne_bytes(mask).into()) {
        Ok(mask) => { g[target].affinity = mask; 0 }
        Err(e) => e,
    }
}

pub(super) fn poll_wait(timeout: i32, ready: bool, u: &mut UserFrame,
                        fx: &mut crate::cpu::State) -> bool {
    let now = timer::ticks();
    let current = unsafe { &mut group()[CURRENT] };
    let until = *current.poll_until.get_or_insert_with(|| if timeout < 0 {
        u64::MAX
    } else {
        now.saturating_add((timeout as u64).div_ceil(10))
    });
    if ready || now >= until {
        current.poll_until = None;
        return false;
    }
    // Re-read descriptor ownership and revalidate the user array on retry.
    u.regs.rip -= 2;
    let others = unsafe { group().iter().any(|t| t.saved.frame.is_some() && t.wait == 0) };
    if !others { unsafe { asm!("sti", "hlt", "cli", options(nostack)) }; }
    schedule(u, fx);
    true
}

pub(super) fn cancel_poll() {
    // A peer may have unmapped the descriptor array during a retry.
    unsafe { group()[CURRENT].poll_until = None; }
}

pub(super) fn retry_after(key:u64,u:&mut UserFrame,fx:&mut crate::cpu::State) {
    // Resume at the SYSCALL instruction. Arguments remain in their Linux ABI registers.
    unsafe {
        group()[CURRENT].wait=key;
        (*addr_of_mut!(WAITERS)).park(CURRENT, key);
    }
    u.regs.rip-=2;
    schedule(u,fx);
}

pub(super) fn wake(key:u64) {
    notify(unsafe { group() }, key, usize::MAX);
}

fn notify(g: &mut [Thread;16], key: u64, n: usize) -> i64 {
    let mask = unsafe { (*addr_of_mut!(WAITERS)).wake(key, n) };
    for (i, t) in g.iter_mut().enumerate() {
        if mask & (1 << i) != 0 { t.wait = 0; t.expires = None; }
    }
    mask.count_ones().into()
}

fn deadline(s: &Space, ptr: u64, absolute: bool, clock: u64) -> Result<u64, i64> {
    let bytes = s.data(ptr, 16).ok_or(-14i64)?;
    let secs = u64::from_le_bytes(bytes[..8].try_into().unwrap());
    let ns = u64::from_le_bytes(bytes[8..].try_into().unwrap());
    if secs > i64::MAX as u64 || ns >= 1_000_000_000 { return Err(-22); }
    let duration = secs.saturating_mul(1_000_000_000).saturating_add(ns);
    let now = timer::monotonic();
    let delta = if absolute { duration.saturating_sub(timer::time(clock, false)?) } else { duration };
    Ok(now.saturating_add(delta))
}

pub(super) fn deliver(s:&mut Space,u:&mut UserFrame,fx:&mut crate::cpu::State) {
    unsafe { signals::deliver(s, &mut group()[CURRENT], u, fx); }
}

pub(super) fn call(s:&mut Space,u:&mut UserFrame,fx:&mut crate::cpu::State) {
    unsafe {
        let g=group();
        let cur=CURRENT;
        if matches!(u.regs.rax, 13..=15 | 62 | 127 | 200 | 234) {
            signals::call(s, g, cur, u, fx);
            return;
        }
        let f=&mut u.regs;
        let result:i64 = match f.rax {
            24 => { f.rax = 0; schedule(u,fx); return; }
            35 | 230 => {
                let (ptr, flags, clock) = if f.rax == 35 { (f.rdi,0,1) } else { (f.rdx,f.rsi,f.rdi) };
                if !matches!(clock, 0 | 1 | 7) || flags > 1 { -22 }
                else {
                    match deadline(s, ptr, flags == 1, clock) {
                        Err(e) => e,
                        Ok(end) => {
                            g[cur].expires = Some(end);
                            g[cur].wait = SLEEP;
                            f.rax = 0;
                            schedule(u,fx);
                            return;
                        }
                    }
                }
            }
            186 => g[cur].tid as i64,
            218 => {g[cur].clear=f.rdi; g[cur].tid as i64}
            231 => native_finish(f.rdi&255),
            60 => {
                let ptr=g[cur].clear;
                if ptr!=0 && s.write(ptr,&0u32.to_le_bytes()).is_ok() {
                    notify(g, ptr, usize::MAX);
                }
                g[cur]=FREE;
                if g.iter().all(|t| t.tid==0) {native_finish(f.rdi&255);}
                schedule(u,fx);
                return;
            }
            56 => {
                // Support pthread-style shared VM/files/signal handlers only.
                let flags=f.rdi;
                let required=0x100|0x200|0x400|0x800|0x10000;
                if flags & required!=required || flags & !(required|0x40000|0x80000|0x100000|0x200000|0x400000|0x1000000)!=0 {
                    -22
                } else if !f.rsi.checked_sub(8).is_some_and(|p|s.valid(p,8,true))
                    || (flags&0x80000!=0 && !s.valid(f.r8,8,true))
                    || (flags&0x100000!=0 && !s.valid(f.rdx,4,true))
                    || (flags&0x1000000!=0 && !s.valid(f.r10,4,true)) { -14 }
                else if let Some(slot)=g.iter().position(|t|t.tid==0) {
                    if ID == i32::MAX as u32 { f.rax = -11i64 as u64; return; }
                    ID+=1;
                    let tid=ID;
                    if flags&0x100000!=0 {s.write(f.rdx,&tid.to_ne_bytes()).unwrap();}
                    if flags&0x1000000!=0 {s.write(f.r10,&tid.to_ne_bytes()).unwrap();}
                    let clear=if flags&0x200000!=0 {f.r10} else {0};
                    let fs=if flags&0x80000!=0 {f.r8} else {rdmsr(0xc0000100)};
                    let sp=f.rsi;
                    let mut frame=*u;
                    frame.regs.rax=0; frame.sp=sp;
                    (*addr_of_mut!(QUEUE)).reset(slot);
                    g[slot]=Thread {tid,clear,affinity:g[cur].affinity,..FREE};
                    g[slot].saved.save(&frame,fx,fs);
                    g[slot].signals.mask = g[cur].signals.mask;
                    tid as i64
                } else {-11}
            }
            203 | 204 => placement(s, g, cur, f),
            202 => {
                let op=f.rsi&127;
                if f.rdi%4!=0 || f.rsi & !0x1ff != 0 { -22 }
                else if f.rsi & 256 != 0 && op != 9 { -38 }
                else if let Some(value)=s.data(f.rdi,4) {
                    match op {
                        0|9 if value!=(f.rdx as u32).to_le_bytes() => -11,
                        9 if f.r9!=0xffff_ffff => -38,
                        0|9 => {
                            if f.r10 != 0 {
                                match deadline(s, f.r10, op == 9, u64::from(f.rsi & 256 == 0)) {
                                    Ok(end) => g[cur].expires = Some(end),
                                    Err(e) => { f.rax = e as u64; return; }
                                }
                            }
                            (*addr_of_mut!(WAITERS)).park(cur, f.rdi);
                            g[cur].wait=f.rdi;
                            f.rax=0;
                            schedule(u,fx);
                            return;
                        }
                        1|10 if op==1 || f.r9==0xffff_ffff => {
                            notify(g, f.rdi, f.rdx as usize)
                        }
                        _=>-38,
                    }
                } else {-14}
            }
            _=>-38,
        };
        u.regs.rax=result as u64;
    }
}
