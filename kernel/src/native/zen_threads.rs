//! Native ABI threads. Each process owns its root, threads, waits and
//! CPU queues. During a dispatch each register file belongs to exactly one
//! CPU. Concurrent lanes never inspect user bytes or change page tables.
//! The sole BSP lane can borrow the stopped process for bounded local work.
use super::{files, ipc, profile::Profile, zenapp, Space, NX, PAGE};
use crate::{
    cpu, interrupt::InterruptFrame, limine, net::streams::Streams, process::{Lease, ProcessState},
    scheduler::{self, Entity, Fair, Policy}, smp, timer,
};
use alloc::{boxed::Box, vec::Vec};

#[path = "lane.rs"]
mod lane;
#[path = "peers.rs"]
mod peers;
#[path = "threads.rs"]
mod compat;
#[path = "family.rs"]
mod family;
#[path = "socket_poll.rs"]
mod socket_poll;
use lane::Lane;
use peers::Peers;
pub(super) use lane::trap;

const _: () = assert!(cpu::LIMIT <= u32::BITS as usize);
const PAGE_SIZE: u64 = PAGE as u64;

#[derive(Clone, Copy, PartialEq)]
enum State {
    Free,
    Runnable,
    Wait { until: u64 },
    Network { interests: u16, until: u64 },
    Completion { ticket: u64, until: u64 },
    Timed { until: u64, bits: u32 },
    Signal { until: u64, set: u64 },
    Io { timed: bool },
    Control { call: u64, blocked: bool },
    Joining { id: u64, result_ptr: u64 },
    Finished(u64, Usage),
}

/// Retain final counters until join, without keeping the thread's context,
/// mappings, TLS, or a reference to its former CPU queue.
#[derive(Clone, Copy, PartialEq)]
struct Usage {
    affinity: u32,
    elapsed: u64,
    migrations: u64,
    slices: u64,
}

struct Thread {
    state: State,
    id: u64,
    detached: bool,
    // [guard, guard+PAGE) is unmapped. A zombie owns no stack or registers.
    guard: u64,
    top: u64,
    stack_end: u64,
    run: Option<Box<Run>>,
    compat: Option<Box<compat::ThreadInfo>>,
    poll: Option<Box<socket_poll::Poll>>,
}

const FREE: Thread = Thread {
    state: State::Free, id: 0, detached: false, guard: 0, top: 0, stack_end: 0, run: None, compat: None,
    poll: None,
};

impl Thread {
    fn run(&mut self) -> &mut Run { self.run.as_deref_mut().expect("thread loan not returned") }

    fn wake(&mut self) {
        self.poll = None;
        self.state = State::Runnable;
        self.run().waking = true;
    }

    fn result(&mut self, value: i64) { self.run().frame.user.regs.rax = value as u64; }
}

/// The only mobile thread state. No stack pointers into kernel tasks,
/// descriptor tables, user references or device handles go to the AP.
struct Run {
    slot: usize,
    id: u64,
    affinity: u32,
    target: u32,
    policy: Policy,
    previous: Option<usize>,
    waking: bool,
    entity: Entity,
    elapsed: u64,
    migrations: u64,
    frame: ipc::Context,
    fs: u64,
    resume: bool,
}

/// Allocate process-owned records fallibly, including 64-byte XRSTOR state.
pub(super) fn boxed<T>(value: T) -> Result<Box<T>, i64> {
    crate::allocator::try_box_with(-12, || Ok(value))
}

impl Run {
    fn usage(&self) -> Usage {
        Usage { affinity: self.affinity, elapsed: self.elapsed, migrations: self.migrations,
                slices: self.entity.slices() }
    }

    fn new(slot: usize, id: u64, affinity: u32) -> Result<Box<Self>, i64> {
        boxed(Self {
            slot, id, affinity, target: 0, policy: Policy::Balanced, previous: None, waking: false,
            entity: Entity::NEW, elapsed: 0, migrations: 0, fs: 0, resume: false,
            frame: ipc::Context { fx: [0; 832], user: Default::default(), fault: 0 },
        })
    }

    fn register_call(&mut self, f: &mut InterruptFrame, pid: u32) -> bool {
        let result: i64 = match f.rax {
            // The final query in a dispatch has to enter Rust for the
            // budget check. It still requires no broker state. Treating it
            // as a broker request would give it a same-tick continuation,
            // bypassing the election of another runnable thread.
            0 => 1,
            4 => timer::ticks() as i64,
            17 => pid.into(),
            24 => self.id as i64,
            25 => 0,
            84 => u32::try_from(f.rdi).ok().and_then(|w| self.entity.set_weight(w))
                .map_or(-22, i64::from),
            85 => self.entity.slices().min(i64::MAX as u64) as i64,
            97 => self.affinity.into(),
            99 => cpu::slot() as i64,
            106 => self.elapsed.min(i64::MAX as u64) as i64,
            107 => self.migrations.min(i64::MAX as u64) as i64,
            _ => return false,
        };
        f.rax = result as u64;
        true
    }
}

/// Independent of the mutable broker. The first request for user memory,
/// including a fault or exit, interrupts running peers. The join is the
/// retirement fence even when a CPU did not enter its user root.
struct Dispatch {
    pid: u32,
    root: u64,
    local_quanta: u8,
    deadline: u64,
    peers: Peers,
    sole_elf: bool,
}

const LOCAL_TICKS: u8 = 4;

pub(super) struct Group {
    owned: Exclusive,
    lease: Lease,
    lanes: Vec<Lane>,
    waiting: bool,
    short: bool,
    scope: Scope,
    deadline: u64,
    control: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Scope { Standalone, Root, Child }

/// Sole owner of mutable mappings and thread lifecycle. While peers run,
/// only the independent `Run` objects leave this structure.
struct Exclusive {
    // Drop the supervisor window before the compatibility namespace:
    // shared file aliases borrow frames pinned by its inode table.
    space: Space,
    threads: Vec<Thread>,
    last_id: u64,
    limit: usize,
    waiters: crate::wait::Queue,
    io: super::completion::Queue,
    spare: Option<Box<Run>>,
    compat: Option<Box<compat::Process>>,
}

pub(super) enum Turn {
    Running(usize),
    Idle,
    Exit(u64),
}

impl Space {
    pub(super) fn init_thread_tls(&mut self, top: u64) -> Result<(u64, u64), &'static str> {
        // AMD64 static TLS (variant II): the self pointer follows the
        // aligned tdata/tbss block. Untouched tbss reads as zero.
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
        self.ptes.fill(first..last+1, 0);
        // The exclusive trap path can retire a small stack without
        // leaving its process CR3. Invalidate user and supervisor aliases
        // before any frame is recycled. Bulk retirement reloads CR3.
        if cpu::native_slice() && last - first < 31 {
            for addr in (guard + PAGE_SIZE..top).step_by(PAGE) {
                unsafe { core::arch::asm!("invlpg [{}]", in(reg) addr, options(nostack)); }
            }
        }
        self.window.retire_stack(first..last+1);
    }
}

impl Group {
    pub(super) fn load(name: &'static str) -> Result<Self, &'static str> {
        Self::start(name, true)
    }

    pub(super) fn compatibility() -> Result<Self, &'static str> {
        Self::start("runelf", false)
    }

    fn start(name: &'static str, native: bool) -> Result<Self, &'static str> {
        let lease = Lease::new(name, 0, super::identity())?;
        Self::from_start(lease, super::prepare(native)?, native)
    }

    fn from_start(lease: Lease, mut app: super::ImageStart, native: bool) -> Result<Self, &'static str> {
        if native { app.space.enable_swap(crate::process::limits().swap); }
        let mask = smp::online_mask();
        let count = mask.count_ones() as usize;
        let mut run = Run::new(0, 1, mask).map_err(|_| "no main thread")?;
        run.frame.user.regs.rip = app.entry;
        run.frame.user.sp = app.sp;
        run.fs = app.fs;
        let mut threads = Vec::new();
        threads.try_reserve(1).map_err(|_| "no thread table")?;
        threads.push(Thread {
            state: State::Runnable, id: 1, detached: true, stack_end: app.sp + 8,
            run: Some(run), compat: if native { None } else {
                Some(boxed(compat::ThreadInfo::new(0)).map_err(|_| "no signal memory")?)
            }, ..FREE
        });
        let mut lanes = Vec::new();
        lanes.try_reserve_exact(count).map_err(|_| "no scheduler memory")?;
        lanes.resize_with(count, Lane::default);
        let compat = if native { None } else { Some(compat::Process::new(app.space.heap_end)?) };
        let owned = Exclusive {
            space: app.space, threads, last_id: 1, limit: crate::process::limits().threads,
            waiters: Default::default(), spare: None,
            io: super::completion::Queue::new(),
            compat,
        };
        Ok(Self { owned, lease, lanes, waiting: false, short: false, scope: Scope::Standalone,
                  deadline: u64::MAX, control: false })
    }
}

impl Exclusive {
    /// Once the queues have been lent, a remaining runnable register
    /// file needs placement by the broker. Joiners need service only when
    /// their target exits, which always traps. Never defer a timed wait.
    fn can_renew(&self) -> bool {
        // A timerfd can expire even if no thread is waiting on it. Other
        // signal, descriptor and mapping changes require a broker call.
        self.compat.as_ref().is_none_or(|p| !p.files.armed()) &&
        self.threads.iter().all(|t| match t.state {
            State::Runnable => t.run.is_none(),
            State::Joining { .. } | State::Free | State::Finished(..) => true,
            _ => false,
        })
    }

    fn spawn(&mut self, parent: &Run, user: &crate::interrupt::UserFrame, fx: &cpu::State) -> i64 {
        let f = &user.regs;
        let (entry, arg, size) = (f.rdi, f.rsi, f.rdx);
        let space = &mut self.space;
        if !Space::index(entry).is_some_and(|i| space.ptes[i] & (NX | 5) == 5) {
            return -14;
        }
        if !(4096..=8 * 1024 * 1024).contains(&size) { return -22; }
        let slot = self.threads.iter().position(|t| t.state == State::Free).unwrap_or(self.threads.len());
        if slot >= self.limit || self.last_id == i64::MAX as u64 { return -11; }
        if slot == self.threads.len() && self.threads.try_reserve(1).is_err() { return -12; }
        let id = self.last_id + 1;
        // Reuse only the register storage. No TLS base, execution debt,
        // accounting, identifier or pending fault survives the old owner.
        let mut run = if let Some(mut old) = self.spare.take() {
            old.slot = slot;
            old.id = id;
            old.affinity = parent.affinity;
            old.previous = None;
            old.waking = false;
            old.entity = Entity::NEW;
            old.elapsed = 0;
            old.migrations = 0;
            old
        } else {
            let Ok(run) = Run::new(slot, id, parent.affinity) else { return -12 };
            run
        };
        run.frame = ipc::Context { user: *user, fx: *fx, fault: 0 };
        run.policy = parent.policy;
        let tls = space.tls.expect("initialized native TLS");
        let length = (size + tls.size + tls.alignment.max(16) + 32)
            .next_multiple_of(PAGE_SIZE) + PAGE_SIZE;
        let mut top = space.stack_base - PAGE_SIZE;
        let guard = loop {
            let Some(bottom) = top.checked_sub(length).filter(|&b| b >= space.heap_end) else { return -12 };
            if let Some(t) = self.threads.iter().find(|t| t.guard != 0 && t.guard < top && t.top > bottom) {
                top = t.guard;
            } else {
                let first = Space::index(bottom).unwrap();
                let last = Space::index(top - 1).unwrap();
                // Anonymous mappings may exist below earlier workers. Keep
                // both their pages and the new stack's guard disjoint.
                match space.ptes.last_used(first..last+1) {
                    Some(i) => top = bottom + (i - first) as u64 * PAGE_SIZE,
                    None => break bottom,
                }
            }
        };
        let first = Space::index(guard + PAGE_SIZE).unwrap();
        let last = Space::index(top - 1).unwrap();
        if space.stack(first..last+1).is_err() { return -12; }
        let Ok((sp, fs)) = space.init_thread_tls(top) else {
            space.release_stack(guard, top);
            return -12;
        };
        space.stack_floor = space.stack_floor.min(guard);
        run.fs = fs;
        run.resume = true;
        run.frame.user.sp = sp;
        run.frame.user.regs.rip = entry;
        run.frame.user.regs.rdi = arg;
        run.frame.user.regs.rflags = 0x202;
        let thread = Thread {
            state: State::Runnable, id, guard, top, stack_end: sp + 8, detached: false, run: Some(run), ..FREE
        };
        if slot == self.threads.len() { self.threads.push(thread); } else { self.threads[slot] = thread; }
        self.last_id = id;
        id as i64
    }

    fn finish(&mut self, slot: usize, value: u64) {
        let current = core::mem::replace(&mut self.threads[slot], FREE);
        let usage = current.run.as_ref().unwrap().usage();
        if self.spare.is_none() { self.spare = current.run; }
        if current.guard != 0 {
            self.revoke(current.guard + PAGE_SIZE, current.top, true);
            self.space.release_stack(current.guard, current.top);
            if self.space.stack_floor == current.guard {
                self.space.stack_floor = self.threads.iter().filter(|t| t.guard != 0)
                    .map(|t| t.guard).min().unwrap_or(self.space.stack_base - PAGE_SIZE);
            }
        }
        let waiter = self.threads.iter_mut().find(|t|
            matches!(t.state, State::Joining { id, .. } if id == current.id));
        if let Some(waiter) = waiter {
            let mut ok = true;
            if let State::Joining { result_ptr, .. } = waiter.state {
                if result_ptr != 0 && self.space.write(result_ptr, &value.to_ne_bytes()).is_err() {
                    waiter.result(-14);
                    ok = false;
                }
            }
            waiter.wake();
            if ok { return; }
        }
        if !current.detached {
            self.threads[slot] = Thread { state: State::Finished(value, usage), id: current.id, ..FREE };
        }
    }

    fn revoke(&mut self, start: u64, end: u64, unreadable: bool) {
        if start >= end { return; }
        if unreadable {
            self.waiters.revoke(start, end, |slot| {
                let t = &mut self.threads[slot];
                t.result(-14);
                t.wake();
            });
        }
        for t in &mut self.threads {
            if t.poll.as_ref().is_some_and(|p| p.overlaps(start, end)) {
                t.result(-14);
                t.wake();
            }
            if t.compat.as_mut().is_some_and(|info| info.revoke(start, end, unreadable)) {
                t.result(-14);
                t.wake();
            }
            if matches!(t.state, State::Signal { .. }) {
                let info = t.run().frame.user.regs.rsi;
                if info != 0 && info < end && info.saturating_add(128) > start {
                    t.result(-14);
                    t.wake();
                }
            }
            if let State::Control { call: call @ (122 | 123 | 125 | 126 | 128), .. } = t.state {
                let f = &t.run().frame.user.regs;
                let (addr, size) = if matches!(call, 125 | 126) { (f.rdi, 4) } else { (f.rsi, f.rdx) };
                if (unreadable || matches!(call, 123 | 128)) && addr < end && addr.saturating_add(size) > start {
                    t.result(-14);
                    t.wake();
                }
            }
            if let State::Joining { result_ptr, .. } = t.state {
                if result_ptr != 0 && result_ptr < end && result_ptr + 8 > start {
                    // Even a later writable mapping at the same address
                    // cannot receive a stale join result. The join can retry.
                    t.result(-14);
                    t.wake();
                }
            }
        }
    }

    fn interrupt(&mut self, id: u64) -> i64 {
        let Some((slot, thread)) = self.threads.iter_mut().enumerate()
            .find(|(_, t)| t.id == id && t.state != State::Free) else { return -3 };
        if !matches!(thread.state, State::Wait { .. } | State::Network { .. } |
                     State::Completion { .. } | State::Joining { .. } | State::Control { blocked: true, .. }) {
            return -11;
        }
        self.waiters.remove(slot);
        thread.result(-4);
        thread.wake();
        0
    }

    fn join_or_detach(&mut self, current: usize, id: u64, detach: bool, result_ptr: u64) -> i64 {
        let Some(i) = self.threads.iter().position(|t| t.id == id && t.state != State::Free) else { return -3 };
        if !detach && i == current { return -35; }
        if self.threads[i].detached || self.threads.iter().any(|t|
            matches!(t.state, State::Joining { id: target, .. } if target == id)) { return -22; }
        if result_ptr != 0 && !self.space.valid(result_ptr, 8, true) { return -14; }
        if let State::Finished(value, _) = self.threads[i].state {
            if result_ptr != 0 && self.space.write(result_ptr, &value.to_ne_bytes()).is_err() { return -14; }
            self.threads[i] = FREE;
        } else if detach {
            self.threads[i].detached = true;
        } else {
            // Reject indirect join cycles as well as a self-join.
            let mut cursor = i;
            while let State::Joining { id: target, .. } = self.threads[cursor].state {
                if target == self.threads[current].id { return -35; }
                let Some(next) = self.threads.iter().position(|t| t.id == target) else { return -3 };
                cursor = next;
            }
            self.threads[current].state = State::Joining { id, result_ptr };
        }
        0
    }

    /// Only the joined owner can observe another thread. A queued family
    /// operation is still runnable until Family::service actually parks it.
    fn thread_usage(&mut self, slot: usize, f: &InterruptFrame) -> Result<i64, i64> {
        if f.rdx != 7 * 8 { return Err(-22); }
        let t = if f.rdi == 0 { &self.threads[slot] } else {
            self.threads.iter().find(|t| t.id == f.rdi).ok_or(-3i64)?
        };
        let state = match t.state {
            State::Runnable | State::Control { blocked: false, .. } => 1,
            State::Wait { .. } => 2,
            State::Joining { .. } => 3,
            State::Network { .. } => 4,
            State::Completion { .. } => 5,
            State::Control { call: 125, .. } => 6,
            State::Control { call: 88, .. } => 7,
            State::Control { .. } => 8,
            State::Finished(..) => 9,
            State::Free | State::Timed { .. } | State::Signal { .. } | State::Io { .. } => return Err(-3),
        };
        let usage = match t.state {
            State::Finished(_, usage) => usage,
            _ => t.run.as_ref().unwrap().usage(),
        };
        let fields = [t.id, state, u64::from(usage.affinity), usage.elapsed,
                      usage.migrations, usage.slices, u64::from(t.detached)];
        let dst = self.space.output(f.rsi, core::mem::size_of_val(&fields))?;
        for (out, field) in dst.chunks_exact_mut(8).zip(fields) {
            out.copy_from_slice(&field.to_le_bytes());
        }
        Ok(0)
    }

    fn stack_info(&mut self, id: u64, out: u64) -> i64 {
        let Some(thread) = self.threads.iter().find(|t| t.id == id && t.stack_end != 0) else {
            return -3;
        };
        let base = if thread.guard == 0 { self.space.stack_base } else { thread.guard + PAGE_SIZE };
        let mut info = [0; 16];
        info[..8].copy_from_slice(&base.to_le_bytes());
        info[8..].copy_from_slice(&(thread.stack_end - base).to_le_bytes());
        if self.space.write(out, &info).is_ok() { 0 } else { -14 }
    }

    fn expire(&mut self, streams: Option<&Streams>) {
        let now = timer::ticks();
        self.io.progress(streams, now);
        let mut serviced = false;
        let mut cancelled = false;
        for thread in &mut self.threads {
            let result = match thread.state {
                State::Wait { until } if now >= until => -110,
                State::Completion { ticket, until } => {
                    if !serviced {
                        self.io.disk();
                        serviced = true;
                    }
                    match self.io.ready(ticket) {
                        -11 if now < until => continue,
                        -11 => -110,
                        value => value,
                    }
                }
                State::Network { interests, until } => {
                    let streams = streams.expect("network grant");
                    if let Some(p) = thread.poll.as_mut() {
                        let Some(n) = p.sample(streams, &mut self.space, now >= until) else { continue };
                        n
                    } else {
                        let ready = streams.events(interests);
                        if ready == 0 && now < until { continue; }
                        ready
                    }
                }
                _ => continue,
            };
            cancelled |= matches!(thread.state, State::Wait { .. } | State::Network { .. });
            thread.result(result);
            thread.wake();
        }
        if cancelled {
            self.waiters.retain(|i| matches!(self.threads[i].state,
                State::Wait { .. } | State::Network { .. }));
        }
    }
}

impl Group {
    /// Constrained threads first. Balance free threads only when there
    /// is an idle CPU, a topology preference, or a more loaded queue.
    /// Plan without moving any register files. All processes contribute to
    /// the same load calculation before the per-CPU process election.
    fn plan(&mut self, available: u32, pinned: bool, load: &mut scheduler::Load) -> u32 {
        let mut mask = 0;
        for thread in &mut self.owned.threads {
            if thread.state != State::Runnable { continue; }
            let run = thread.run();
            let allowed = run.affinity & available;
            if allowed == 0 { run.target = 0; continue; }
            if allowed.is_power_of_two() != pinned { continue; }
            let dest = smp::LAYOUT.place(load, allowed, run.previous.unwrap_or(0), run.policy);
            run.target = 1 << dest;
            mask |= run.target;
        }
        mask
    }

    /// Recompute the root's demand after a placement pass. Zero targets
    /// belong to threads whose entire affinity is temporarily unavailable.
    fn adjust(&mut self, visit: &mut scheduler::Adjust<'_>) -> u32 {
        let mut mask = 0;
        for thread in &mut self.owned.threads {
            if thread.state != State::Runnable { continue; }
            let run = thread.run();
            if run.target == 0 { continue; }
            visit(run.affinity, run.previous.unwrap_or(0), run.policy, &mut run.target);
            mask |= run.target;
        }
        mask
    }

    fn lend(&mut self, mask: u32) -> Result<u64, ()> {
        let mut migrations = 0;
        for thread in &mut self.owned.threads {
            if thread.state != State::Runnable { continue; }
            let run = thread.run();
            if run.target & mask == 0 { continue; }
            let dest = run.target.trailing_zeros() as usize;
            if run.previous != Some(dest) || run.waking {
                let old = run.previous.map_or(0, |p| self.lanes[p].fair.floor);
                run.entity.place(old, self.lanes[dest].fair.floor, run.waking);
                if run.previous.is_some_and(|p| p != dest) {
                    migrations += 1;
                    run.migrations = run.migrations.saturating_add(1);
                }
                run.previous = Some(dest);
                run.waking = false;
            }
            let ready = &mut self.lanes[dest].ready;
            ready.try_reserve(1).map_err(|_| ())?;
            ready.push(thread.run.take().unwrap());
        }
        Ok(migrations)
    }

    fn dispatch(&mut self, slot: usize, f: &InterruptFrame, streams: Option<&mut Streams>,
                profile: Option<&mut Profile>,
                window: &mut impl FnMut(&mut Space, &InterruptFrame) -> i64) -> i64 {
        match f.rax {
            7 | 38 | 62 | 63 if self.scope == Scope::Child => -13,
            87..=89 | 122..=128 if self.scope != Scope::Standalone => {
                self.owned.threads[slot].state = State::Control { call: f.rax, blocked: false };
                self.control = true;
                0
            }
            119 if self.scope != Scope::Standalone => self.owned.space.shared_map(f.rdi, f.rsi),
            120 if self.scope != Scope::Standalone => {
                let Some(end) = self.owned.space.shared_unmap(f.rdi) else { return -22 };
                self.owned.revoke(f.rdi, end, true);
                0
            }
            121 if self.scope != Scope::Standalone => self.owned.space.shared_pages() as i64,
            11 if streams.is_some() => 0,
            12..=14 | 16 => zenapp::stream_call(&mut self.owned.space, f, streams.is_some()),
            17 => self.lease.id().into(),
            20 => {
                let parent = self.owned.threads[slot].run.take().unwrap();
                let id = self.owned.spawn(&parent, &parent.frame.user, &parent.frame.fx);
                self.owned.threads[slot].run = Some(parent);
                id
            }
            22 | 23 | 28 => self.owned.join_or_detach(slot, f.rdi, f.rax == 23, if f.rax == 28 { f.rsi } else { 0 }),
            26 => self.owned.park(slot, f.rdi, f.rsi as u32, State::Wait { until: f.rdx }),
            27 => self.owned.wake(f, |_| {}),
            29 => self.owned.stack_info(f.rdi, f.rsi),
            30..=37 | 90 | 109 | 114 | 115 => profile.ok_or(-13i64)
                .and_then(|p| p.call(&mut self.owned.io, &mut self.owned.space, f)).unwrap_or_else(|e| e),
            116 => {
                if profile.is_none() { return -13; }
                let Some(end) = self.owned.space.unmap_file(f.rdi) else { return -22 };
                self.owned.revoke(f.rdi, end, true);
                0
            }
            132 => {
                let Some(profile) = profile else { return -13 };
                match profile.refresh_file(&self.owned.io, &mut self.owned.space, f.rdi, f.rsi) {
                    Ok(end) => { self.owned.revoke(f.rdi, end, true); 0 }
                    Err(e) => e,
                }
            }
            91 | 92 if profile.is_none() && streams.is_none() => -13,
            91 | 92 => self.owned.io.collect(&mut self.owned.space, f).unwrap_or_else(|e| e),
            40..=43 => {
                let result = self.owned.space.anonymous_call(f);
                let replace = f.rax == 40 && f.r10 == 1;
                let lost_write = f.rax == 41 && f.rdx != 3;
                if result >= 0 && (replace || lost_write || f.rax >= 42) {
                    let end = f.rdi + f.rsi.next_multiple_of(PAGE_SIZE);
                    self.owned.revoke(f.rdi, end, !lost_write || f.rdx == 0);
                }
                result
            }
            50..=60 => {
                let Some(s) = streams else { return -13 };
                let result = zenapp::tcp_call(s, &mut self.owned.space, f);
                if result == 0 && matches!(f.rax, 54 | 60) {
                    self.owned.io.closed(f.rdi);
                    for (i, t) in self.owned.threads.iter_mut().enumerate() {
                        if matches!(t.state, State::Network { interests, .. }
                            if f.rdi < 8 && interests & (0x101u16 << f.rdi) != 0)
                            || t.poll.as_ref().is_some_and(|p| p.watches(f.rdi)) {
                            self.owned.waiters.remove(i);
                            t.result(-9);
                            t.wake();
                        }
                    }
                }
                result
            }
            61 => {
                if streams.is_none() { return -13; }
                let Ok(interests) = u16::try_from(f.rdi) else { return -22 };
                self.owned.park(slot, f.rdx, f.r10 as u32, State::Network { interests, until: f.rsi })
            }
            130 => streams.ok_or(-13i64)
                .and_then(|s| self.owned.poll_sockets(slot, s, f)).unwrap_or_else(|e| e),
            62 | 64..=69 => window(&mut self.owned.space, f),
            86 => self.lease.info().parent.into(),
            98 => match smp::affinity(f.rdi) {
                Ok(mask) => { self.owned.threads[slot].run().affinity = mask; 0 }
                Err(e) => e,
            },
            103 => self.lease.info().group.into(),
            104 => self.lease.info().session.into(),
            105 => {
                let policy = match f.rdi {
                    0 => Policy::Balanced,
                    1 => Policy::Performance,
                    2 => Policy::Efficiency,
                    _ => return -22,
                };
                core::mem::replace(&mut self.owned.threads[slot].run().policy, policy) as i64
            }
            108 => self.owned.interrupt(f.rdi),
            133 => self.owned.thread_usage(slot, f).unwrap_or_else(|e| e),
            110 => {
                if profile.is_none() && streams.is_none() { return -13; }
                let ready = self.owned.io.ready(f.rdi);
                if ready != -11 || f.rsi == 0 { return ready; }
                if timer::ticks() >= f.rsi { return -110; }
                self.owned.threads[slot].state = State::Completion { ticket: f.rdi, until: f.rsi };
                0
            }
            111 | 112 => streams.ok_or(-13i64)
                .and_then(|s| self.owned.io.socket(s, &mut self.owned.space, f)).unwrap_or_else(|e| e),
            _ => zenapp::dispatch(&mut self.owned.space, f),
        }
    }

    /// The caller can service I/O, paint or sleep after *every* turn.
    /// Complete faults before syscalls: two CPUs may have faulted on the
    /// same zero PTE, and a peer's unmap can retire the entire interval.
    pub(super) fn turn(&mut self, streams: Option<&mut Streams>, profile: Option<&mut Profile>,
                       window: impl FnMut(&mut Space, &InterruptFrame) -> i64) -> Turn {
        // An idle wait can wake on the launch deadline itself. Do not retry
        // parked operations or publish another user interval in that case.
        if timer::ticks() >= self.deadline { return Turn::Exit(512); }
        let compat = self.owned.compat.is_some();
        let elf_threads = if compat {
            match self.owned.resume_elf() {
                Ok(live) => live,
                Err(code) => return Turn::Exit(code),
            }
        } else {
            self.owned.expire(streams.as_deref());
            0
        };
        let available = smp::available_mask();
        let mut load = scheduler::Load::default();
        let mut mask = self.plan(available, true, &mut load) | self.plan(available, false, &mut load);
        smp::LAYOUT.balance(&mut load, |visit| mask = self.adjust(visit));
        if mask == 0 {
            if self.owned.threads.iter().all(|t| matches!(t.state, State::Free | State::Finished(..))) {
                return Turn::Exit(0);
            }
            if compat && !self.owned.threads.iter().any(|t| match t.state {
                State::Runnable => true,
                State::Io { timed } => timed || self.owned.compat.as_ref().unwrap().files.armed(),
                State::Timed { until, .. } | State::Signal { until, .. } => until != u64::MAX,
                _ => false,
            }) {
                crate::diagnostics::serial_puts("[runelf] no runnable threads\n");
                return Turn::Exit(513);
            }
            if !self.waiting { self.lease.state(ProcessState::Waiting); self.waiting = true; }
            return Turn::Idle;
        }
        if self.waiting { self.lease.state(ProcessState::Running); self.waiting = false; }
        let Ok(migrations) = self.lend(mask) else { return Turn::Exit(517) };
        let compute = self.scope == Scope::Root && streams.is_none() && profile.is_none();
        let mut job = self.job(mask, if compute { LOCAL_TICKS } else { 1 });
        // ELF cloning, delivery and all multi-threaded descriptor calls
        // trap to the owner. Never retain a queue over timer/IO service.
        job.sole_elf = elf_threads == 1;
        let elf_compute = elf_threads > 1;
        if !self.short && (compute && mask != 1 || elf_compute) && self.owned.can_renew() {
            job.peers.until = job.deadline.min(timer::ticks().saturating_add(LOCAL_TICKS.into()));
        }
        if mask == 1 {
            self.lanes[0].execute(&job, &job.peers, Some(&mut self.owned));
        } else {
            smp::on_cpus(&mut self.lanes, mask, |lane| lane.execute(&job, &job.peers, None));
        }
        // A fast broker caller must not cancel the same late queue forever.
        self.short = !job.peers.joined();
        self.retire(mask, migrations, streams, profile, window)
    }

    fn job(&self, mask: u32, local_quanta: u8) -> Dispatch {
        // Short by default. Family and ELF renewals require a separate
        // joined-owner check after placement.
        Dispatch {
            pid: if self.owned.compat.is_some() { 0 } else { self.lease.id() },
            root: self.owned.space.root.physical(0), local_quanta, deadline: self.deadline,
            peers: Peers::new(mask, 0), sole_elf: false,
        }
    }

    /// All participating CPUs are on their kernel roots. A multi-process
    /// round uses this same fault, copy-out and syscall path for each owner.
    fn retire(&mut self, mask: u32, migrations: u64, mut streams: Option<&mut Streams>,
              mut profile: Option<&mut Profile>,
              mut window: impl FnMut(&mut Space, &InterruptFrame) -> i64) -> Turn {
        let compat = self.owned.compat.is_some();
        // Even a terminating syscall or fault consumes its final slice.
        // Include all joined lanes before returning on the first fatal trap.
        let mut elapsed = 0u64;
        let mut active = mask;
        while active != 0 {
            elapsed = elapsed.saturating_add(self.lanes[active.trailing_zeros() as usize].elapsed);
            active &= active - 1;
        }
        // Joins include CPUs which may have arrived after the last tick.
        // Charge service but never start a pending syscall after expiry.
        if timer::ticks() >= self.deadline {
            self.lease.account(0, elapsed, migrations);
            return Turn::Exit(512);
        }
        let mut pending = [0usize; cpu::LIMIT];
        let mut count = 0;
        let mut used = mask;
        while used != 0 {
            let cpu = used.trailing_zeros() as usize;
            used &= used - 1;
            let lane = &mut self.lanes[cpu];
            if let Some(status) = lane.exit.take() {
                self.lease.account(0, elapsed, migrations);
                return Turn::Exit(status);
            }
            for run in lane.ready.drain(..) {
                let index = run.slot;
                self.owned.threads[index].run = Some(run);
            }
            if let Some(slot) = lane.pending.take() {
                let frame = &self.owned.threads[slot].run().frame;
                let f = &frame.user.regs;
                if f.vector == 256 {
                    if f.rax == if compat { 231 } else { 1 } {
                        self.lease.account(0, elapsed, migrations);
                        return Turn::Exit(f.rdi & 255);
                    }
                    pending[count] = slot;
                    count += 1;
                    continue;
                }
                if f.vector == 14 {
                    if self.owned.space.low_memory() {
                        self.owned.space.trim_private(frame.fault as u64);
                    }
                    let mut resolved = self.owned.space.resolve_fault(frame.fault as u64, f.error_code);
                    if resolved.is_err() && resolved != Err(super::swap::READ_ERROR) {
                        crate::allocator::reclaim();
                        crate::fs::reclaim_clean();
                        // Failed allocations have rolled back. No loan or
                        // alias reference survives this joined boundary.
                        self.owned.space.reclaim_pressure(compat);
                        resolved = self.owned.space.resolve_fault(frame.fault as u64, f.error_code);
                    }
                    match resolved {
                        Ok(true) => continue,
                        Err(reason) => {
                            self.lease.account(0, elapsed, migrations);
                            return Turn::Exit(if reason == super::swap::READ_ERROR { 518 } else { 517 });
                        }
                        Ok(false) => {}
                    }
                }
                crate::crash::application(f);
                self.lease.account(0, elapsed, migrations);
                return Turn::Exit(256 + f.vector);
            }
        }
        let mut broker = 0;
        for &slot in &pending[..count] {
            if timer::ticks() >= self.deadline {
                self.lease.account(0, elapsed, migrations);
                return Turn::Exit(512);
            }
            let f = self.owned.threads[slot].run().frame.user.regs;
            if compat {
                if let Err(code) = self.owned.elf_call(slot, &f) {
                    self.lease.account(0, elapsed, migrations);
                    return Turn::Exit(code);
                }
            } else if f.rax == 21 {
                self.owned.finish(slot, f.rdi);
            } else {
                if matches!(f.rax, 11..=14 | 16 | 30..=37 | 50..=62 | 64..=69 | 90..=92 | 109..=112 | 114..=116 | 130 | 132) {
                    broker += 1;
                }
                let result = self.dispatch(slot, &f, streams.as_deref_mut(), profile.as_deref_mut(), &mut window);
                self.owned.threads[slot].result(result);
            }
        }
        let live = self.owned.threads.iter().filter(|t| t.run.is_some()).count();
        self.lease.account(live, elapsed, migrations);
        if live == 0 { Turn::Exit(0) } else { Turn::Running(broker) }
    }

    pub(super) fn run(self) -> u64 {
        let native = self.owned.compat.is_none();
        let network = native && limine::cmdline().split_ascii_whitespace().any(|s| s == "zenapp-network");
        let mut streams = network.then(Streams::default);
        let mut profile = (native && limine::cmdline().split_ascii_whitespace().any(|s| s == "zenapp-profile"))
            .then(Profile::new);
        let budget = crate::process::limits().run_ticks as u64;
        let start = timer::ticks();
        let status = self.run_program(&mut streams, &mut profile, start, budget);
        if status == 512 && limine::cmdline().split_ascii_whitespace().any(|arg| arg == "coretest") {
            crate::diagnostics::record(format_args!(
                "[process] launch timeout: budget={budget} elapsed={}\n",
                timer::ticks().saturating_sub(start)), false);
        }
        if network {
            crate::net::disconnect();
            crate::net::poll();
        }
        if profile.is_some() {
            drop(profile);
            smp::drain();
        }
        status
    }

    fn run_program(mut self, streams: &mut Option<Streams>, profile: &mut Option<Profile>,
                   mut tick: u64, budget: u64) -> u64 {
        let deadline = tick.saturating_add(budget);
        self.deadline = deadline;
        if self.owned.compat.is_none() { self.scope = Scope::Root; }
        loop {
            let completed = smp::completions();
            if let Some(s) = streams.as_mut() {
                if crate::net::pending() || timer::ticks() != tick { s.poll(); }
            }
            let turn = self.turn(streams.as_mut(), profile.as_mut(), |s, f| zenapp::dispatch(s, f));
            if let Turn::Exit(code) = turn {
                if limine::cmdline().split_ascii_whitespace().any(|arg| arg == "coretest") {
                    for (cpu, lane) in self.lanes.iter().enumerate() {
                        if lane.renewals != 0 {
                            crate::diagnostics::record(format_args!(
                                "[smp] local elections: cpu={cpu} epochs={} switches={}\n",
                                lane.renewals, lane.rotations), false);
                        }
                    }
                }
                return code;
            }
            if self.control {
                return family::run(self, streams.as_mut(), profile.as_mut(), deadline);
            }
            let now = timer::ticks();
            if now >= deadline { return 512; }
            if now != tick || !matches!(turn, Turn::Running(0)) {
                if let Some(streams) = streams.as_mut() { streams.poll(); }
                tick = now;
            }
            if matches!(turn, Turn::Idle) {
                // Boot runner only. IRQs enabled, kernel root, no loans.
                crate::task::idle_until_event(|| (streams.is_some() && crate::net::pending())
                    || smp::completions() != completed || timer::ticks() != tick);
            }
        }
    }
}
