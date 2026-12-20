//! Native ABI threads share one address space. The BSP chooses the next
//! thread and its allowed CPUs at a trap; no kernel stack or lock migrates.
use super::{native_finish, rdmsr, stack_address, wrmsr, Space, ThreadContext, DEADLINE, NX, PAGE};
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
    Wait { until: u64 },
    #[cfg(feature = "native-run")]
    Network { interests: u16, until: u64 },
    Joining { id: u64, result_ptr: u64 },
    Finished(u64),
}

#[derive(Clone, Copy)]
struct Thread {
    state: State,
    id: u64,
    affinity: u32,
    detached: bool,
    // [guard, guard+PAGE) is unmapped. No userspace stack is used by exit.
    guard: u64,
    top: u64,
    // Exclusive upper bound of the usable stack below TLS and its padding.
    stack_end: u64,
}

const FREE: Thread = Thread {
    state: State::Free, id: 0, affinity: 1, detached: false, guard: 0, top: 0, stack_end: 0,
};

struct Group {
    threads: [Thread; COUNT],
    contexts: [ThreadContext; COUNT],
    current: usize,
    last_id: u64,
    queue: crate::scheduler::Queue<COUNT>,
    waiters: crate::wait::Waiters<COUNT>,
    ready: u32,
    timed: u32,
}

static mut GROUP: Group = Group {
    threads: [FREE; COUNT], contexts: [ThreadContext::EMPTY; COUNT],
    current: 0, last_id: 0, queue: crate::scheduler::Queue::new(),
    waiters: crate::wait::Waiters::new(), ready: 0, timed: 0,
};

// Only called from the loader with no app running, or from the native trap
// handler with interrupts masked. Kernel-mode IRQs do not access the group.
fn group() -> &'static mut Group { unsafe { &mut *addr_of_mut!(GROUP) } }

pub(super) fn init(initial_sp: u64) {
    let g = group();
    g.threads.fill(FREE);
    g.contexts.fill(ThreadContext::EMPTY);
    g.current = 0;
    g.last_id = 1;
    g.queue = crate::scheduler::Queue::new();
    g.waiters = crate::wait::Waiters::new();
    g.ready = 1;
    g.timed = 0;
    g.threads[0] = Thread {
        state: State::Runnable, id: 1, affinity: crate::smp::online_mask(),
        detached: true, stack_end: initial_sp + 8, ..FREE
    };
}

pub(super) fn affinity() -> u32 {
    let g = group();
    g.threads[g.current].affinity
}

/// Queue clock belongs to the BSP even when a borrowed CPL3 slice runs on
/// an AP. Do not compare timestamps taken by different CPUs.
pub(super) fn account(entering: bool) {
    let queue = &mut group().queue;
    let now = crate::task::timestamp();
    if entering { queue.resume(now); } else { queue.pause(now); }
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
        let first = Space::index(guard + PAGE_SIZE).unwrap();
        let last = Space::index(top - 1).unwrap();
        self.ptes[first..=last].fill(0);
        if last - first < 31 {
            for addr in (guard + PAGE_SIZE..top).step_by(PAGE) {
                unsafe { asm!("invlpg [{}]", in(reg) addr, options(nostack)) };
            }
        }
        self.window.retire(first..last+1);
    }
}

impl Group {
    fn state(&mut self, i: usize, state: State) {
        self.threads[i].state = state;
        self.ready = (self.ready & !(1 << i)) | (u32::from(state == State::Runnable) << i);
        self.timed = (self.timed & !(1 << i)) | (u32::from(matches!(state, State::Wait { .. })) << i);
    }

    fn spawn(&mut self, space: &mut Space, user: &UserFrame, fx: &crate::cpu::State) -> i64 {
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
        let first = Space::index(guard + PAGE_SIZE).unwrap();
        let last = Space::index(top - 1).unwrap();
        if space.fresh_writable(first..last+1).is_err() { return -12; }
        let (sp, fs) = space.init_thread_tls(top).expect("reserved native TLS");
        let mut frame = *user;
        frame.sp = sp;
        frame.regs.rip = entry;
        frame.regs.rdi = arg;
        frame.regs.rflags = 0x202;
        self.queue.reset(slot);
        self.contexts[slot].save(&frame, fx, fs);
        self.ready |= 1 << slot;
        self.threads[slot] = Thread {
            state: State::Runnable,
            id, affinity: self.threads[self.current].affinity, guard, top, stack_end: sp + 8, detached: false,
        };
        self.last_id = id;
        id as i64
    }

    fn finish(&mut self, space: &mut Space, value: u64) {
        let current = self.threads[self.current];
        if current.guard != 0 { space.release_stack(current.guard, current.top); }
        let waiter = self.threads.iter().position(|t| matches!(t.state, State::Joining { id, .. } if id == current.id));
        let reap = current.detached || waiter.is_some();
        if let Some(i) = waiter {
            let waiter = &mut self.threads[i];
            if let State::Joining { result_ptr, .. } = waiter.state {
                if result_ptr != 0 && space.write(result_ptr, &value.to_ne_bytes()).is_err() {
                    self.contexts[i].stopped().regs.rax = -14i64 as u64;
                }
            }
            self.state(i, State::Runnable);
        }
        self.ready &= !(1 << self.current);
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
        else {
            // Reject indirect join cycles as well as a self-join.
            let mut cursor = i;
            while let State::Joining { id: target, .. } = self.threads[cursor].state {
                if target == self.threads[self.current].id { return -35; }
                let Some(next) = self.threads.iter().position(|t| t.id == target) else { return -3 };
                cursor = next;
            }
            self.state(self.current, State::Joining { id, result_ptr });
        }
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
        let mut timed = self.timed;
        while timed != 0 {
            let i = timed.trailing_zeros() as usize;
            timed &= timed - 1;
            if matches!(self.threads[i].state, State::Wait { until, .. } if until <= now) {
                self.waiters.remove(i);
                self.state(i, State::Runnable);
                let frame = if i == self.current { &mut *user } else { self.contexts[i].stopped() };
                frame.regs.rax = -110i64 as u64;
            }
        }
    }

    fn next_runnable(&mut self) -> Option<usize> {
        debug_assert_eq!(self.ready, self.threads.iter().enumerate().fold(0, |mask, (i, t)| {
            mask | (u32::from(t.state == State::Runnable) << i)
        }));
        self.queue.pick_at(self.current, self.ready, crate::task::timestamp())
    }

    fn select(&mut self, i: usize, user: &mut UserFrame, fx: &mut crate::cpu::State, fs: u64) -> u64 {
        if i == self.current { return fs; }
        if !matches!(self.threads[self.current].state, State::Free | State::Finished(_)) {
            self.contexts[self.current].save(user, fx, fs);
        }
        self.current = i;
        self.contexts[i].restore(user, fx)
    }

    fn switch(&mut self, user: &mut UserFrame, fx: &mut crate::cpu::State) {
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

pub(super) fn schedule(user: &mut UserFrame, fx: &mut crate::cpu::State) { group().switch(user, fx); }

#[cfg(feature = "native-run")]
pub(super) fn wait_network(space: &Space, user: &mut UserFrame, fx: &mut crate::cpu::State) {
    let f = &mut user.regs;
    let Ok(interests) = u16::try_from(f.rdi) else { f.rax = -22i64 as u64; return };
    if f.rdx != 0 {
        if f.rdx % 4 != 0 { f.rax = -22i64 as u64; return; }
        let Some(word) = space.data(f.rdx, 4) else { f.rax = -14i64 as u64; return };
        if word != (f.r10 as u32).to_ne_bytes() { f.rax = -11i64 as u64; return; }
    }
    let g = group();
    if f.rdx != 0 { g.waiters.park(g.current, f.rdx); }
    g.state(g.current, State::Network { interests, until: f.rsi });
    // wake_u32 may wake this thread before any descriptor is ready.
    f.rax = -11i64 as u64;
    super::pause(fx);
}

/// Poll sleeping network workers after the broker has serviced the NIC. At
/// this point FS belongs to the kernel; only change the app's saved FS.
#[cfg(feature = "native-run")]
pub(super) fn resume_network(user: &mut UserFrame, fx: &mut crate::cpu::State,
                             streams: &crate::net::streams::Streams) -> bool {
    let g = group();
    let now = timer::ticks();
    g.expire(user, now);
    for (i, thread) in g.threads.iter_mut().enumerate() {
        let State::Network { interests, until, .. } = thread.state else { continue };
        let result = streams.events(interests);
        if result == 0 && now < until { continue; }
        g.waiters.remove(i);
        let frame = if i == g.current { &mut *user } else { g.contexts[i].stopped() };
        frame.regs.rax = result as u64;
        thread.state = State::Runnable;
        g.ready |= 1 << i;
    }
    let Some(i) = g.next_runnable() else { return false };
    let fs = g.select(i, user, fx, super::USER_FS.load(super::Ordering::Relaxed));
    super::USER_FS.store(fs, super::Ordering::Relaxed);
    true
}

pub(super) fn dispatch(space: &mut Space, user: &mut UserFrame, fx: &mut crate::cpu::State) {
    let g = group();
    let f = user.regs;
    let result = match f.rax {
        20 => g.spawn(space, user, fx),
        21 => { g.finish(space, f.rdi); 0 }
        22 | 23 | 28 => g.join_or_detach(space, f.rdi, f.rax == 23, if f.rax == 28 { f.rsi } else { 0 }),
        24 => g.threads[g.current].id as i64,
        29 => g.stack_info(space, f.rdi, f.rsi),
        84 => u32::try_from(f.rdi).ok().and_then(|w| g.queue.weight(g.current, w))
            .map_or(-22, i64::from),
        85 => g.queue.slices(g.current).min(i64::MAX as u64) as i64,
        97 => g.threads[g.current].affinity.into(),
        98 => match crate::smp::affinity(f.rdi) {
            Ok(mask) => { g.threads[g.current].affinity = mask; 0 }
            Err(e) => e,
        },
        25 => 0, // yield
        26 => {
            if f.rdi % 4 != 0 { -22 }
            else if let Some(value) = space.data(f.rdi, 4) {
                if value != (f.rsi as u32).to_ne_bytes() { -11 }
                else {
                    g.waiters.park(g.current, f.rdi);
                    g.state(g.current, State::Wait { until: f.rdx });
                    0
                }
            } else { -14 }
        }
        27 => {
            if f.rdi % 4 != 0 || !space.valid(f.rdi, 4, false) { -14 }
            else {
                let ready = g.waiters.wake(f.rdi, f.rsi as usize);
                let mut wake = ready;
                while wake != 0 {
                    g.state(wake.trailing_zeros() as usize, State::Runnable);
                    wake &= wake - 1;
                }
                ready.count_ones() as i64
            }
        }
        _ => -38,
    };
    user.regs.rax = result as u64;
    if f.rax == 25 || g.threads[g.current].state != State::Runnable { g.switch(user, fx); }
}
