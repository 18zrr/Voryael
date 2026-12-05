//! Native ABI threads share one address space. All switches occur at CPL3
//! trap boundaries on the boot CPU; no kernel stack or lock migrates.
use super::{native_finish, rdmsr, stack_address, wrmsr, Space, DEADLINE, NX, PAGE};
use crate::{interrupt::UserFrame, timer};
use core::arch::asm;
use core::ptr::addr_of_mut;

const COUNT: usize = 32;
const PAGE_SIZE: u64 = PAGE as u64;
const FS_BASE: u32 = 0xc0000100;

#[derive(Clone, Copy, PartialEq)]
enum State {
    Free,
    Runnable,
    Wait { address: u64, until: u64 },
    #[cfg(feature = "native-run")]
    Network { interests: u16, address: u64, until: u64 },
    Joining { id: u64, result_ptr: u64 },
    Finished(u64),
}

#[derive(Clone, Copy)]
struct Context {
    frame: UserFrame,
    fx: [u8; 512],
    fs: u64,
}

#[derive(Clone, Copy)]
struct Thread {
    state: State,
    context: Option<Context>,
    id: u64,
    detached: bool,
    // [guard, guard+PAGE) is unmapped. No userspace stack is used by exit.
    guard: u64,
    top: u64,
    // Exclusive upper bound of the usable stack below TLS and its padding.
    stack_end: u64,
}

const FREE: Thread = Thread {
    state: State::Free, context: None, id: 0, detached: false, guard: 0, top: 0, stack_end: 0,
};

struct Group {
    threads: [Thread; COUNT],
    current: usize,
    last_id: u64,
}

static mut GROUP: Group = Group { threads: [FREE; COUNT], current: 0, last_id: 0 };

// Only called from the loader with no app running, or from the native trap
// handler with interrupts masked. Kernel-mode IRQs do not access the group.
fn group() -> &'static mut Group { unsafe { &mut *addr_of_mut!(GROUP) } }

pub(super) fn init(initial_sp: u64) {
    let g = group();
    g.threads.fill(FREE);
    g.current = 0;
    g.last_id = 1;
    g.threads[0] = Thread {
        state: State::Runnable, id: 1, detached: true, stack_end: initial_sp + 8, ..FREE
    };
}

pub(super) fn stack_floor() -> u64 {
    group().threads.iter().filter(|t| t.guard != 0).map(|t| t.guard)
        .min().unwrap_or(stack_address() - PAGE_SIZE)
}

impl Space {
    pub(super) fn init_thread_tls(&mut self, top: u64) -> Result<(u64, u64), &'static str> {
        // AMD64 static TLS (variant II): the self pointer follows the
        // aligned tdata/tbss block. map() has already cleared the BSS.
        let tls = self.tls.ok_or("no native TLS template")?;
        let fs = (top - 8) & !(tls.alignment.max(16) - 1);
        let base = fs - tls.size;
        self.write(base, tls.data)?;
        self.write(fs, &fs.to_le_bytes())?;
        Ok(((base & !15) - 8, fs))
    }

    fn release_stack(&mut self, guard: u64, top: u64) {
        for addr in (guard + PAGE_SIZE..top).step_by(PAGE) {
            self.ptes[Space::index(addr).unwrap()] = 0;
            unsafe { asm!("invlpg [{}]", in(reg) addr, options(nostack)) };
        }
    }
}

impl Group {
    fn spawn(&mut self, space: &mut Space, user: &UserFrame, fx: &[u8; 512]) -> i64 {
        let (entry, arg, size) = (user.regs.rdi, user.regs.rsi, user.regs.rdx);
        if !Space::index(entry).is_some_and(|i| space.ptes[i] & (NX | 5) == 5) {
            return -14;
        }
        if !(4096..=8 * 1024 * 1024).contains(&size) { return -22; }
        let Some(slot) = self.threads.iter().position(|t| t.state == State::Free) else { return -11 };
        let Some(id) = self.last_id.checked_add(1).filter(|v| *v <= i64::MAX as u64) else { return -11 };
        let tls = space.tls.expect("initialized native TLS");
        let length = (size + tls.size + tls.alignment.max(16) + 32)
            .next_multiple_of(PAGE_SIZE) + PAGE_SIZE;
        let mut top = stack_address() - PAGE_SIZE;
        let guard = loop {
            let Some(bottom) = top.checked_sub(length).filter(|&b| b >= space.heap_end) else { return -12 };
            if let Some(t) = self.threads.iter().find(|t| t.guard != 0 && t.guard < top && t.top > bottom) {
                top = t.guard;
            } else {
                let first = Space::index(bottom).unwrap();
                let last = Space::index(top - 1).unwrap();
                // Anonymous mappings may exist below earlier workers. Keep
                // both their pages and the new stack's guard disjoint.
                match space.ptes[first..=last].iter().rposition(|pte| *pte != 0) {
                    Some(i) => top = bottom + i as u64 * PAGE_SIZE,
                    None => break bottom,
                }
            }
        };
        for addr in (guard + PAGE_SIZE..top).step_by(PAGE) {
            space.map(addr, true, false).expect("reserved native thread stack");
            unsafe { asm!("invlpg [{}]", in(reg) addr, options(nostack)) };
        }
        let (sp, fs) = space.init_thread_tls(top).expect("reserved native TLS");
        let mut frame = *user;
        frame.sp = sp;
        frame.regs.rip = entry;
        frame.regs.rdi = arg;
        frame.regs.rflags = 0x202;
        self.threads[slot] = Thread {
            state: State::Runnable, context: Some(Context { frame, fx: *fx, fs }),
            id, guard, top, stack_end: sp + 8, detached: false,
        };
        self.last_id = id;
        id as i64
    }

    fn finish(&mut self, space: &mut Space, value: u64) {
        let current = self.threads[self.current];
        if current.guard != 0 { space.release_stack(current.guard, current.top); }
        let waiter = self.threads.iter_mut().find(|t| matches!(t.state, State::Joining { id, .. } if id == current.id));
        let reap = current.detached || waiter.is_some();
        if let Some(waiter) = waiter {
            if let State::Joining { result_ptr, .. } = waiter.state {
                if result_ptr != 0 && space.write(result_ptr, &value.to_ne_bytes()).is_err() {
                    waiter.context.as_mut().unwrap().frame.regs.rax = -14i64 as u64;
                }
            }
            waiter.state = State::Runnable;
        }
        self.threads[self.current] = if reap { FREE } else {
            Thread { state: State::Finished(value), id: current.id, ..FREE }
        };
        if self.threads.iter().all(|t| matches!(t.state, State::Free | State::Finished(_))) {
            unsafe { native_finish(0) };
        }
    }

    fn join_or_detach(&mut self, space: &mut Space, id: u64, detach: bool, result_ptr: u64) -> i64 {
        let Some(i) = self.threads.iter().position(|t| t.id == id && t.state != State::Free) else { return -3 };
        if self.threads[i].detached || self.threads.iter().any(|t| matches!(t.state, State::Joining { id: target, .. } if target == id)) { return -22; }
        if result_ptr != 0 && !space.valid(result_ptr, 8, true) { return -14; }
        if let State::Finished(value) = self.threads[i].state {
            if result_ptr != 0 && space.write(result_ptr, &value.to_ne_bytes()).is_err() { return -14; }
            self.threads[i] = FREE;
        }
        else if detach { self.threads[i].detached = true; }
        else if i == self.current { return -35; }
        else { self.threads[self.current].state = State::Joining { id, result_ptr }; }
        0
    }

    fn stack_info(&self, space: &mut Space, id: u64, out: u64) -> i64 {
        let Some(thread) = self.threads.iter().find(|t| t.id == id && t.stack_end != 0) else {
            return -3;
        };
        let base = if thread.guard == 0 { stack_address() } else { thread.guard + PAGE_SIZE };
        let mut info = [0; 16];
        info[..8].copy_from_slice(&base.to_le_bytes());
        info[8..].copy_from_slice(&(thread.stack_end - base).to_le_bytes());
        if space.write(out, &info).is_ok() { 0 } else { -14 }
    }

    fn expire(&mut self, user: &mut UserFrame, now: u64) {
        for (i, t) in self.threads.iter_mut().enumerate() {
            if matches!(t.state, State::Wait { until, .. } if until <= now) {
                t.state = State::Runnable;
                let frame = if i == self.current { &mut *user } else { &mut t.context.as_mut().unwrap().frame };
                frame.regs.rax = -110i64 as u64;
            }
        }
    }

    fn next_runnable(&self) -> Option<usize> {
        (1..=COUNT).map(|n| (self.current + n) % COUNT)
            .find(|&i| self.threads[i].state == State::Runnable)
    }

    fn select(&mut self, i: usize, user: &mut UserFrame, fx: &mut [u8; 512], fs: u64) -> u64 {
        if i == self.current { return fs; }
        let old = &mut self.threads[self.current];
        if !matches!(old.state, State::Free | State::Finished(_)) {
            old.context = Some(Context { frame: *user, fx: *fx, fs });
        }
        let ctx = self.threads[i].context.take().unwrap();
        *user = ctx.frame;
        *fx = ctx.fx;
        self.current = i;
        ctx.fs
    }

    fn switch(&mut self, user: &mut UserFrame, fx: &mut [u8; 512]) {
        loop {
            let now = timer::ticks();
            if now >= unsafe { DEADLINE } { unsafe { native_finish(512) }; }
            self.expire(user, now);
            if let Some(i) = self.next_runnable() {
                if i != self.current {
                    let fs = self.select(i, user, fx, unsafe { rdmsr(FS_BASE) });
                    unsafe { wrmsr(FS_BASE, fs) };
                }
                return;
            }
            if super::BOOT_NETWORK.load(super::Ordering::Relaxed) { super::pause(fx); }
            // All boot-app threads are parked. PIT IRQs advance time and the
            // process watchdog; an IRQ on this kernel stack cannot reschedule.
            unsafe { asm!("sti", "hlt", "cli", options(nostack)) };
        }
    }
}

pub(super) fn schedule(user: &mut UserFrame, fx: &mut [u8; 512]) { group().switch(user, fx); }

#[cfg(feature = "native-run")]
pub(super) fn wait_network(space: &Space, user: &mut UserFrame, fx: &mut [u8; 512]) {
    let f = &mut user.regs;
    let Ok(interests) = u16::try_from(f.rdi) else { f.rax = -22i64 as u64; return };
    if f.rdx != 0 {
        if f.rdx % 4 != 0 { f.rax = -22i64 as u64; return; }
        let Some(word) = space.data(f.rdx, 4) else { f.rax = -14i64 as u64; return };
        if word != (f.r10 as u32).to_ne_bytes() { f.rax = -11i64 as u64; return; }
    }
    let g = group();
    g.threads[g.current].state = State::Network { interests, until: f.rsi, address: f.rdx };
    // wake_u32 may wake this thread before any descriptor is ready.
    f.rax = -11i64 as u64;
    super::pause(fx);
}

/// Poll sleeping network workers after the broker has serviced the NIC. At
/// this point FS belongs to the kernel; only change the app's saved FS.
#[cfg(feature = "native-run")]
pub(super) fn resume_network(user: &mut UserFrame, fx: &mut [u8; 512],
                             streams: &crate::net::streams::Streams) -> bool {
    let g = group();
    let now = timer::ticks();
    g.expire(user, now);
    for (i, thread) in g.threads.iter_mut().enumerate() {
        let State::Network { interests, until, .. } = thread.state else { continue };
        let result = streams.events(interests);
        if result == 0 && now < until { continue; }
        let frame = if i == g.current { &mut *user } else { &mut thread.context.as_mut().unwrap().frame };
        frame.regs.rax = result as u64;
        thread.state = State::Runnable;
    }
    let Some(i) = g.next_runnable() else { return false };
    let fs = g.select(i, user, fx, super::USER_FS.load(super::Ordering::Relaxed));
    super::USER_FS.store(fs, super::Ordering::Relaxed);
    true
}

pub(super) fn dispatch(space: &mut Space, user: &mut UserFrame, fx: &mut [u8; 512]) {
    let g = group();
    let f = user.regs;
    let result = match f.rax {
        20 => g.spawn(space, user, fx),
        21 => { g.finish(space, f.rdi); 0 }
        22 | 23 | 28 => g.join_or_detach(space, f.rdi, f.rax == 23, if f.rax == 28 { f.rsi } else { 0 }),
        24 => g.threads[g.current].id as i64,
        29 => g.stack_info(space, f.rdi, f.rsi),
        25 => 0, // yield
        26 => {
            if f.rdi % 4 != 0 { -22 }
            else if let Some(value) = space.data(f.rdi, 4) {
                if value != (f.rsi as u32).to_ne_bytes() { -11 }
                else {
                    g.threads[g.current].state = State::Wait { address: f.rdi, until: f.rdx };
                    0
                }
            } else { -14 }
        }
        27 => {
            if f.rdi % 4 != 0 || !space.valid(f.rdi, 4, false) { -14 }
            else {
                let mut woke = 0;
                for t in g.threads.iter_mut().filter(|t| match t.state {
                    State::Wait {address, ..} => address == f.rdi,
                    #[cfg(feature = "native-run")]
                    State::Network {address, ..} => address == f.rdi,
                    _ => false,
                }).take(f.rsi as usize) {
                    t.state = State::Runnable;
                    woke += 1;
                }
                woke
            }
        }
        _ => -38,
    };
    user.regs.rax = result as u64;
    if f.rax == 25 || g.threads[g.current].state != State::Runnable { g.switch(user, fx); }
}
