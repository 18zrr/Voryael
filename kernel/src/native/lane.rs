//! A CPU borrows one run queue for a bounded interval. Switching between
//! its threads on RSP0 preserves CR3, the AP timer and the kernel continuation.
//! A broker call saves the last context and returns on the kernel root.
use super::{cpu, ipc, smp, timer, Dispatch, Exclusive, Fair, InterruptFrame, Run, State, Thread};
use crate::{interrupt::{self, UserFrame}, native, task};
use alloc::{boxed::Box, vec::Vec};
use core::{ptr, sync::atomic::{AtomicPtr, Ordering::*}};

impl Exclusive {
    pub(super) fn park(&mut self, slot: usize, key: u64, expected: u32, state: State) -> i64 {
        if key % 4 != 0 { return -22; }
        if key != 0 || matches!(state, State::Wait { .. }) {
            let Some(value) = self.space.data(key, 4) else { return -14 };
            if value != expected.to_ne_bytes() { return -11; }
            // Both the local lane and the joined broker can service a wake
            // before the next expiry sweep. Never publish an expired wait.
            if matches!(state, State::Wait { until } if timer::ticks() >= until) {
                return -110;
            }
            if let Err(e) = self.waiters.park(slot, key) { return e; }
        }
        self.threads[slot].state = state;
        if matches!(state, State::Network { .. }) { -11 } else { 0 }
    }

    pub(super) fn wake(&mut self, f: &InterruptFrame, mut enqueue: impl FnMut(&mut Thread)) -> i64 {
        // An aligned four-byte word cannot span leaves. Apply the same
        // software permissions as Space::valid, including swapped pages.
        if f.rdi % 4 != 0 || !native::Space::index(f.rdi)
            .is_some_and(|i| native::anonymous::permits(self.space.ptes[i], false)) {
            return -14;
        }
        self.waiters.wake(f.rdi, f.rsi as usize, |i| {
            let t = &mut self.threads[i];
            t.wake();
            enqueue(t);
        }) as i64
    }
}

#[derive(Default)]
#[repr(align(64))]
pub(super) struct Lane {
    pub(super) ready: Vec<Box<Run>>,
    pub(super) fair: Fair,
    continuation: Option<(u64, u64)>,
    pub(super) pending: Option<usize>,
    pub(super) exit: Option<u64>,
    pub(super) elapsed: u64,
    pub(super) renewals: u64,
    pub(super) rotations: u64,
}

struct Execution<'a> {
    lane: &'a mut Lane,
    job: &'a Dispatch,
    peers: &'a super::Peers,
    exclusive: Option<&'a mut Exclusive>,
    current: usize,
    since: u64,
    tick: u64,
    quanta: u8,
    rebalance: bool,
}

#[repr(align(64))]
struct Local(AtomicPtr<()>);
static CURRENT: [Local; cpu::LIMIT] =
    [const { Local(AtomicPtr::new(ptr::null_mut())) }; cpu::LIMIT];

impl Lane {
    fn pick(&mut self) -> usize {
        self.fair.pick(&mut self.ready, |r| (&mut r.entity, r.id))
    }

    /// Enqueue a new or woken local context. An AP's service clock must
    /// be translated by the broker before migration.
    fn admit(&mut self, t: &mut Thread) -> bool {
        let run = t.run();
        if run.affinity & 1 == 0 || run.previous.is_some_and(|p| p != 0)
            || self.ready.len() == self.ready.capacity() { return false; }
        let mut run = t.run.take().unwrap();
        let old = if run.previous.is_some() { self.fair.floor } else { 0 };
        run.entity.place(old, self.fair.floor, run.waking);
        run.previous = Some(0);
        run.waking = false;
        self.ready.push(run);
        true
    }

    pub(super) fn execute(&mut self, job: &Dispatch, peers: &super::Peers, exclusive: Option<&mut Exclusive>) {
        let cpu = cpu::slot();
        self.elapsed = 0;
        let status = interrupt::without_interrupts(|| {
            let _pin = cpu::Pin::new();
            // A delayed AP can first see its mailbox after this interval
            // has expired. Leave the register file untouched for retirement.
            let tick = timer::ticks();
            if tick >= job.deadline || !peers.enter(cpu, tick) {
                return ipc::SLICE;
            }
            let current = self.continuation.take().and_then(|(id, when)| {
                if when != tick { return None; }
                self.ready.iter().position(|r| r.id == id)
            }).unwrap_or_else(|| self.pick());
            let r = &mut self.ready[current];
            debug_assert_ne!(r.affinity & (1 << cpu), 0);
            let (entry, sp, fs, tid) = (r.frame.user.regs.rip, r.frame.user.sp, r.fs, r.id);
            let resume = if r.resume { ptr::from_mut(&mut r.frame) as usize } else { 0 };
            let local = &CURRENT[cpu].0;
            let mut active = Execution {
                lane: self, job, peers, exclusive, current, tick, since: task::timestamp(),
                quanta: job.local_quanta, rebalance: false,
            };
            // SAFETY: this CPU is pinned. Until native_enter returns only
            // the trap handler may access active, and no CPL0 interrupt
            // can re-enter it. IRET reads the initial frame before any trap.
            unsafe {
                let old_fs = native::rdmsr(0xc0000100);
                native::wrmsr(0xc0000100, fs);
                native::wrmsr(0xc0000102, 0);
                cpu::scalar_gate(job.pid, tid);
                // This per-CPU slot has no other writer. IF remains clear
                // until native_enter publishes the user frame via IRET.
                assert!(local.load(Relaxed).is_null());
                local.store(ptr::from_mut(&mut active).cast(), Relaxed);
                smp::quantum(true);
                let code = native::native_enter(entry, sp, job.root, resume);
                smp::quantum(false);
                peers.leave(cpu);
                local.store(ptr::null_mut(), Relaxed);
                cpu::scalar_gate(0, 0);
                native::wrmsr(0xc0000100, old_fs);
                code
            }
        });
        if status != ipc::SLICE { self.exit = Some(status); }
        // A CPU that exhausted its trap allowance must not sit idle for
        // the remainder of an extended interval. Request a fresh election.
        if peers.multiple && (self.pending.is_some() || self.exit.is_some() || peers.until != 0) {
            let active = peers.stop();
            if active != 0 { smp::reschedule(active); }
        }
    }
}

impl Run {
    fn save(&mut self, user: &UserFrame, fx: &cpu::State) {
        self.resume = true;
        cpu::copy_state(&mut self.frame.fx, fx);
        self.frame.user = *user;
        self.fs = unsafe { native::rdmsr(0xc0000100) };
    }
}

impl Execution<'_> {
    /// Return true to resume on RSP0, false to join the broker. Both paths
    /// drop all borrows/guards before assembly can leave this stack.
    fn handle(&mut self, user: &mut UserFrame, fx: &mut cpu::State) -> bool {
        let mut stop = cpu::end_of_slice() || self.peers.stopped();
        let tick = timer::ticks();
        let parallel = self.peers.until != 0;
        stop |= if parallel { tick >= self.peers.until } else { tick != self.tick };
        // With a single ELF thread there is no competing entity to elect
        // between completed stream operations. Keep one continuous clock
        // interval (including the copies) until a scheduling boundary.
        // Every syscall still consumes its budget and increments GS:568.
        if !stop && self.job.sole_elf && user.regs.vector == 256 && user.regs.rax <= 1 {
            if let Some(owner) = self.exclusive.as_mut() {
                if let Some(value) = owner.compat.as_mut().unwrap().files.quick(&mut owner.space, &user.regs) {
                    user.regs.rax = value as u64;
                    return true;
                }
            }
        }
        let now = task::timestamp();
        let elapsed = now.saturating_sub(self.since);
        let lane = &mut self.lane;
        let r = &mut lane.ready[self.current];
        r.elapsed = r.elapsed.saturating_add(elapsed);
        lane.elapsed = lane.elapsed.saturating_add(elapsed);
        r.entity.account(elapsed);
        let redistribute = core::mem::take(&mut self.rebalance);
        let mut rotate = false;
        let mut renewed = false;
        let mut parked = false;
        let mut broker = false;
        let f = &mut user.regs;
        match f.vector {
            32 => {
                timer::tick();
                interrupt::eoi(32);
                self.tick = timer::ticks();
                if parallel {
                    stop |= self.tick >= self.peers.until;
                    renewed = !stop;
                    rotate = true;
                } else if let Some(owner) = self.exclusive.as_ref().filter(|_| !redistribute) {
                    // A single native boot thread can keep its root across
                    // ticks. Recheck on each IRQ: a local spawn can introduce
                    // peers without an intervening broker call. Accounting,
                    // election, stop requests and the trap budget still apply.
                    if self.tick >= self.job.deadline {
                        stop = true;
                    } else if self.job.local_quanta > 1 && owner.threads.len() == 1 {
                        rotate = true;
                    } else if self.quanta > 1 && owner.can_renew() {
                        self.quanta -= 1;
                        rotate = true;
                    } else { stop = true; }
                } else { stop = true; }
            }
            243 => {
                smp::device_eoi();
                stop = true;
            }
            242 => {
                smp::device_eoi();
                if parallel && tick != self.tick {
                    self.tick = tick;
                    renewed = !stop;
                }
                rotate = true;
                if !stop { smp::quantum(true); }
            }
            14 => {
                let addr = crate::page_table::fault_address();
                r.frame.fault = addr;
                if let Some(owner) = self.exclusive.as_mut().filter(|o| !o.space.low_memory()) {
                    match owner.space.resolve_fault(addr as u64, f.error_code) {
                        Ok(true) => {}
                        Ok(false) => broker = true,
                        // Only the joined broker, with interrupts restored,
                        // can reclaim heap spans or drop clean file data.
                        Err(_) => broker = true,
                    }
                } else { broker = true; }
            }
            256 => {
                let number = f.rax;
                if self.job.pid == 0 {
                    // Compatibility calls use different numbers and never
                    // enter the native scalar or thread management paths.
                    match number {
                        24 => { f.rax = 0; rotate = true; }
                        186 => f.rax = r.id,
                        _ => broker = true,
                    }
                } else if r.register_call(f, self.job.pid) {
                    rotate = number == 25;
                } else if let Some(owner) = self.exclusive.as_mut().filter(|owner|
                    owner.threads.len() <= 32 && matches!(number, 20..=23 | 28) && owner.space.swapped_pages() == 0) {
                    let slot = r.slot;
                    if number == 20 {
                        let tls = owner.space.tls.unwrap();
                        // Keep large clears and unbounded scans off RSP0.
                        if f.rdx > 65536 || tls.size + tls.alignment > 16384 ||
                            owner.space.stack_floor < owner.space.map_base + (128 << 20) {
                            broker = true;
                        } else {
                            let id = owner.spawn(r, user, fx);
                            user.regs.rax = id as u64;
                            if id > 0 {
                                let t = owner.threads.iter_mut().find(|t| t.id == id as u64).unwrap();
                                let mobile = t.run().affinity != 1;
                                stop |= !lane.admit(t);
                                // Keep the creator running until the next
                                // trap. If it blocks, the child inherits the
                                // local CPU without an unnecessary IPI pair.
                                self.rebalance = mobile;
                            }
                        }
                    } else if number == 21 {
                        let t = &mut owner.threads[slot];
                        if t.top - t.guard > 96 * 1024 {
                            broker = true;
                        } else {
                            t.run = Some(lane.ready.swap_remove(self.current));
                            owner.finish(slot, f.rdi);
                            for t in &mut owner.threads {
                                if t.state == State::Runnable && t.run.is_some() {
                                    stop |= !lane.admit(t);
                                }
                            }
                            if lane.ready.is_empty() || stop { return false; }
                            parked = true;
                            rotate = true;
                        }
                    } else {
                        let result = owner.join_or_detach(slot, f.rdi, number == 23,
                                                          if number == 28 { f.rsi } else { 0 });
                        f.rax = result as u64;
                        if matches!(owner.threads[slot].state, State::Joining { .. }) {
                            r.save(user, fx);
                            owner.threads[slot].run = Some(lane.ready.swap_remove(self.current));
                            if lane.ready.is_empty() || stop { return false; }
                            parked = true;
                            rotate = true;
                        }
                    }
                } else if let Some(owner) = self.exclusive.as_mut()
                    .filter(|o| matches!(number, 26 | 27) && o.space.swapped_pages() == 0) {
                    if number == 26 {
                        let result = owner.park(r.slot, f.rdi, f.rsi as u32, State::Wait { until: f.rdx });
                        f.rax = result as u64;
                        if result == 0 {
                            r.save(user, fx);
                            let slot = r.slot;
                            owner.threads[slot].run = Some(lane.ready.swap_remove(self.current));
                            if lane.ready.is_empty() || stop { return false; }
                            parked = true;
                            rotate = true;
                        }
                    } else {
                        f.rax = owner.wake(f, |t| {
                            // A cross-CPU wakeup or a full queue requires
                            // placement by the broker after returning.
                            if t.run().affinity != 1 || lane.ready.len() == lane.ready.capacity() {
                                stop = true;
                                return;
                            }
                            stop |= !lane.admit(t);
                        }) as u64;
                    }
                } else { broker = true; }
            }
            _ => broker = true,
        }
        if redistribute && lane.ready.len() > 1 { stop = true; }
        if parked && stop { return false; }
        if broker || stop {
            let r = &mut lane.ready[self.current];
            r.save(user, fx);
            if broker {
                lane.pending = Some(r.slot);
                // A broker operation at the budget boundary does not
                // entitle its caller to another consecutive dispatch.
                if !stop { lane.continuation = Some((r.id, self.tick)); }
            }
            return false;
        }
        let mut refresh_tid = redistribute || self.rebalance;
        if rotate {
            let next = lane.pick();
            if renewed {
                lane.renewals = lane.renewals.saturating_add(1);
                lane.rotations = lane.rotations.saturating_add(u64::from(next != self.current));
            }
            if parked || next != self.current {
                if !parked { lane.ready[self.current].save(user, fx); }
                self.current = next;
                refresh_tid = true;
                let r = &lane.ready[next];
                debug_assert!(r.resume);
                *user = r.frame.user;
                cpu::copy_state(fx, &r.frame.fx);
                unsafe { native::wrmsr(0xc0000100, r.fs); }
                crate::diagnostics::trace::count(crate::diagnostics::trace::Counter::Switch);
            }
        }
        if refresh_tid {
            cpu::scalar_thread(self.job.pid, if self.rebalance { 0 } else { lane.ready[self.current].id });
        }
        // Charge synchronous work to the caller. A switch must start a
        // fresh interval after restoring the successor, on this same CPU.
        self.since = if rotate { task::timestamp() } else { now };
        true
    }
}

pub(in crate::native) fn trap(user: &mut UserFrame, fx: &mut cpu::State) -> bool {
    if !matches!(user.regs.vector, 0..=32 | 242 | 243 | 256) { return false; }
    let active = CURRENT[cpu::slot()].0.load(Relaxed).cast::<Execution<'_>>();
    // SAFETY: only execute registers a lane, with either ABI. Separate
    // foreground/service actors are intercepted by ipc::capturing first.
    // Its suspended continuation outlives this interrupt and pins the CPU.
    let resume = unsafe { active.as_mut().expect("native thread loan").handle(user, fx) };
    if !resume { unsafe { native::native_finish(ipc::SLICE) } }
    true
}
