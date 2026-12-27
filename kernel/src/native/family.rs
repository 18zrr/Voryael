//! A boot launch can own a tree of independent processes. Each retains
//! its own address space, local run queues, thread IDs and wait state.
//! CPU loans across the tree all join before any broker reads shared bytes.
use super::{boxed, cpu, ipc, scheduler::{Demand, Entity, Fair}, smp, timer,
            Dispatch, Group, InterruptFrame, Lane, Lease, Peers, ProcessState, Profile, Scope, State,
            Streams, Turn, LOCAL_TICKS, zenapp};
use crate::{diagnostics as log, native::ImageStart};
use alloc::{boxed::Box, collections::VecDeque, vec::Vec};

struct Member {
    pid: u32,
    parent: u32,
    group: Option<Box<Group>>,
    // Drop the entire VM at exit. Only identity and status survive to wait.
    zombie: Option<(Lease, u64)>,
    inbox: VecDeque<(u32, ipc::Message)>,
    service: Vec<Entity>,
    active: u32,
    planned: u32,
    mask: u32,
    migrations: u64,
    job: Option<Dispatch>,
}

impl Member {
    fn new(group: Group, parent: u32) -> Result<Self, i64> {
        let mut service = Vec::new();
        service.try_reserve_exact(group.lanes.len()).map_err(|_| -12i64)?;
        service.resize(group.lanes.len(), Entity::NEW);
        Ok(Self {
            pid: group.lease.id(), parent, group: Some(boxed(group)?), zombie: None,
            inbox: VecDeque::new(), service, active: 0, planned: 0, mask: 0, migrations: 0, job: None,
        })
    }

    fn group(&mut self) -> &mut Group { self.group.as_deref_mut().expect("live family member") }

    fn demand(&self, index: usize, cpu: usize, floor: u64) -> Demand {
        let mut entity = self.service[cpu];
        if self.active & (1 << cpu) == 0 {
            entity.place(floor, floor, entity.slices() != 0);
        }
        Demand { index, id: self.pid.into(), entity }
    }

    fn weight(&mut self, value: u64) -> Result<i64, i64> {
        let weight = u32::try_from(value).map_err(|_| -22i64)?;
        let old = self.service[0].set_weight(weight).ok_or(-22i64)?;
        for entity in &mut self.service[1..] { entity.set_weight(weight); }
        Ok(i64::from(old))
    }
}

struct Family {
    members: Vec<Member>,
    ready: Vec<Demand>,
    shared: crate::wait::Queue,
    fair: [Fair; cpu::LIMIT],
    limit: usize,
    peak: usize,
    parallel: usize,
    created: usize,
    previous_compute: bool,
    extended: u64,
    rotations: u64,
}

impl Group {
    fn fork(&mut self, slot: usize) -> Result<Self, i64> {
        // A live peer, outstanding join or worker stack would leave the
        // child with thread-owned synchronization state and no matching TID.
        if slot != 0 || self.owned.threads[0].id != 1
            || self.owned.threads[1..].iter().any(|t| t.state != State::Free) {
            return Err(-16);
        }
        let lease = self.lease.fork()?;
        let space = self.owned.space.fork()?;
        let end = self.owned.threads[0].stack_end;
        let caller = self.owned.threads[0].run();
        let app = ImageStart {
            space, entry: caller.frame.user.regs.rip, sp: caller.frame.user.sp, fs: caller.fs,
        };
        let mut child = Self::from_start(lease, app, true).map_err(|_| -12i64)?;
        child.scope = Scope::Child;
        child.deadline = self.deadline;
        child.owned.threads[0].stack_end = end;
        let run = child.owned.threads[0].run();
        run.frame = caller.frame;
        run.frame.user.regs.rax = 0;
        run.affinity = caller.affinity;
        run.policy = caller.policy;
        run.resume = true;
        Ok(child)
    }
}

impl Family {
    fn find(&self, pid: u64) -> Option<usize> {
        let pid = u32::try_from(pid).ok()?;
        self.members.binary_search_by_key(&pid, |m| m.pid).ok()
    }

    fn exit(&mut self, index: usize, code: u64) {
        let member = &mut self.members[index];
        let Group { lease, .. } = *member.group.take().unwrap();
        lease.exit();
        member.inbox = VecDeque::new();
        member.service = Vec::new();
        member.planned = 0;
        member.active = 0;
        if member.parent != 0 { member.zombie = Some((lease, code)); }
        let pid = member.pid;
        for child in &mut self.members[index + 1..] {
            if child.parent == pid {
                child.parent = 0;
                child.zombie = None;
                child.inbox.retain(|(sender, _)| *sender != pid);
            }
        }
    }

    /// Snapshot fixed-width values before touching the destination. Queries
    /// are limited to the caller or one of its still-owned direct children.
    fn usage(&mut self, i: usize, f: &InterruptFrame) -> Result<i64, i64> {
        let pid = self.members[i].pid;
        let j = if f.rdi == 0 { i } else { self.find(f.rdi).ok_or(-3i64)? };
        let target = &self.members[j];
        if j != i && target.parent != pid { return Err(-13); }
        let (p, resident, shared, swapped, tickets) = if let Some(g) = &target.group {
            let space = &g.owned.space;
            (g.lease.info(), space.window.resident() + space.file_pages(), space.shared_pages(),
             space.swapped_pages(), g.owned.io.len())
        } else {
            (target.zombie.as_ref().ok_or(-3i64)?.0.info(), 0, 0, 0, 0)
        };
        let state = match p.state {
            ProcessState::Running => 1,
            ProcessState::Waiting => 2,
            ProcessState::Terminated => 3,
        };
        let fields = [u64::from(p.id), u64::from(p.parent), u64::from(p.group), u64::from(p.session),
                      state, p.threads as u64, p.runtime_tsc, p.migrations, resident as u64,
                      shared as u64, swapped as u64, tickets as u64, target.inbox.len() as u64];
        let mut bytes = [0; 13 * 8];
        if f.rdx != bytes.len() as u64 { return Err(-22); }
        for (out, field) in bytes.chunks_exact_mut(8).zip(fields) {
            out.copy_from_slice(&field.to_le_bytes());
        }
        self.members[i].group().owned.space.write(f.rsi, &bytes).map_err(|_| -14i64)?;
        Ok(0)
    }

    fn control(&mut self, i: usize, slot: usize, call: u64, blocked: bool,
               f: &InterruptFrame) -> Result<Option<i64>, i64> {
        let pid = self.members[i].pid;
        let result = match call {
            87 => {
                self.members.try_reserve(1).map_err(|_| -12i64)?;
                let group = self.members[i].group().fork(slot)?;
                let child = Member::new(group, pid)?;
                let id = child.pid;
                self.members.push(child);
                self.created += 1;
                self.peak = self.peak.max(self.members.len());
                i64::from(id)
            }
            88 | 89 => {
                let j = self.find(f.rdi).filter(|&j| self.members[j].parent == pid).ok_or(-10i64)?;
                if call == 89 {
                    if self.members[j].group.is_none() { return Err(-3); }
                    if !matches!(f.rsi, 9 | 15) { return Err(-22); }
                    self.exit(j, 128 + f.rsi);
                    return Ok(Some(0));
                }
                if f.rsi > 1 { return Err(-22); }
                if let Some((_, status)) = self.members[j].zombie.take() {
                    self.members[i].inbox.retain(|(sender, _)| u64::from(*sender) != f.rdi);
                    status as i64
                } else if self.members[j].group.is_none() {
                    return Err(-10);
                } else if f.rsi == 0 { return Ok(None); } else { return Err(-11); }
            }
            122 | 123 | 127 => {
                let j = self.find(f.rdi).ok_or(-3i64)?;
                let peer = self.members[j].pid;
                if self.members[j].parent != pid && self.members[i].parent != peer { return Err(-13); }
                if call == 127 {
                    if f.rsi == 0 || f.rsi & !7 != 0 { return Err(-22); }
                    let mut events = 0;
                    if self.members[i].inbox.iter().any(|(id, _)| *id == peer) { events |= 1; }
                    if self.members[j].group.is_none() { events |= 4; }
                    else if self.members[j].inbox.len() < self.limit { events |= 2; }
                    // Report peer closure even if the caller only requested
                    // readable or writable. Any final messages remain queued.
                    events &= f.rsi | 4;
                    if events != 0 { return Ok(Some(events as i64)); }
                    if f.rdx == 0 { return Err(-11); }
                    if timer::ticks() >= f.rdx { return Err(-110); }
                    return Ok(None);
                }
                let n = f.rdx as usize;
                if n == 0 || n > ipc::MAX_MESSAGE { return Err(-22); }
                if call == 122 {
                    if self.members[j].group.is_none() { return Err(-32); }
                    let inbox = &mut self.members[j].inbox;
                    if inbox.len() >= self.limit { return Err(-11); }
                    inbox.try_reserve(1).map_err(|_| -12i64)?;
                    let mut msg = ipc::Message { len: n, bytes: [0; ipc::MAX_MESSAGE] };
                    let bytes = self.members[i].group().owned.space.data(f.rsi, n).ok_or(-14i64)?;
                    msg.bytes[..n].copy_from_slice(bytes);
                    self.members[j].inbox.push_back((pid, msg));
                    n as i64
                } else {
                    if f.r10 > 1 { return Err(-22); }
                    let live = self.members[j].group.is_some();
                    let me = &mut self.members[i];
                    let Some(k) = me.inbox.iter().position(|(id, _)| *id == peer) else {
                        if !live { return Ok(Some(0)); }
                        if f.r10 == 0 { return Err(-11); }
                        if !me.group().owned.space.valid(f.rsi, n, true) { return Err(-14); }
                        return Ok(None);
                    };
                    let msg = me.inbox[k].1;
                    if msg.len > n { return Err(-28); }
                    me.group().owned.space.write(f.rsi, &msg.bytes[..msg.len]).map_err(|_| -14i64)?;
                    me.inbox.remove(k);
                    msg.len as i64
                }
            }
            124 => self.members[i].weight(f.rdi)?,
            125 => {
                if !blocked {
                    let space = &mut self.members[i].group().owned.space;
                    let key = space.shared_word(f.rdi)?;
                    if space.data(f.rdi, 4).ok_or(-14i64)? != (f.rsi as u32).to_ne_bytes() {
                        return Err(-11);
                    }
                    if timer::ticks() >= f.rdx { return Err(-110); }
                    // Monotonic PIDs and thread slots are internal identities.
                    // Both fit in 32 bits on this x86_64-only ABI.
                    self.shared.park((pid as usize) << 32 | slot, key)?;
                } else if timer::ticks() >= f.rdx { return Err(-110); }
                return Ok(None);
            }
            126 => {
                let key = self.members[i].group().owned.space.shared_word(f.rdi)?;
                let members = &mut self.members;
                self.shared.wake_matching(key, f.rsi as usize, |token, _| {
                    let Some(t) = shared_waiter(members, token) else { return false };
                    t.result(0);
                    t.wake();
                    true
                }) as i64
            }
            128 => self.usage(i, f)?,
            _ => return Err(-38),
        };
        Ok(Some(result))
    }

    fn service(&mut self, deadline: u64) {
        // No physical wait key is consulted across an unmap, timeout, kill
        // or interruption. A replacement at the same VA is a new object.
        self.shared.retain(|token| shared_waiter(&mut self.members, token).is_some());
        // Visit new calls in deterministic PID/TID-slot order before
        // retrying parked operations. A wake never borrows a live root.
        for retry in [false, true] {
            for i in 0..self.members.len() {
                let Some(g) = self.members[i].group.as_mut() else { continue };
                if !g.control { continue; }
                let count = g.owned.threads.len();
                if retry { g.control = false; }
                for slot in 0..count {
                    let t = &mut self.members[i].group().owned.threads[slot];
                    let State::Control { call, blocked } = t.state else { continue };
                    if blocked != retry { continue; }
                    if timer::ticks() >= deadline { return; }
                    let f = t.run().frame.user.regs;
                    let result = self.control(i, slot, call, blocked, &f).unwrap_or_else(Some);
                    let group = self.members[i].group();
                    let t = &mut group.owned.threads[slot];
                    if let Some(code) = result {
                        t.result(code);
                        if blocked { t.wake(); } else { t.state = State::Runnable; }
                    } else {
                        t.state = State::Control { call, blocked: true };
                        group.control = true;
                    }
                }
            }
        }
        self.members.retain(|m| m.group.is_some() || m.zombie.is_some());
    }

    fn dispatch(&mut self, mut streams: Option<&mut Streams>, profile: Option<&mut Profile>) -> Turn {
        let deadline = self.members[0].group().deadline;
        if timer::ticks() >= deadline { return Turn::Exit(512); }
        self.service(deadline);
        if timer::ticks() >= deadline { return Turn::Exit(512); }
        for (i, m) in self.members.iter_mut().enumerate() {
            if let Some(g) = m.group.as_mut() {
                g.owned.expire(if i == 0 { streams.as_deref() } else { None });
            }
        }
        // Expiry may have launched deferred work. Take the CPU set
        // after that transition, before publishing any new loan.
        let Ok(used) = self.schedule() else { return Turn::Exit(517) };
        if used == 0 { self.previous_compute = false; return Turn::Idle; }
        // Avoid interrupting unrelated address spaces on every short fault
        // or syscall. Only extend after a compute turn, and only while all
        // live roots have won every CPU they requested.
        let mut extend = self.previous_compute && streams.is_none() && profile.is_none();
        let mut participants = 0;
        for m in &mut self.members {
            if m.mask == 0 {
                if m.group.is_some() { extend = false; }
                continue;
            }
            let g = m.group.as_mut().unwrap();
            let Ok(migrations) = g.lend(m.mask) else { return Turn::Exit(517) };
            extend = extend && m.mask == m.planned && g.owned.can_renew();
            m.migrations = migrations;
            m.job = Some(g.job(m.mask, 1));
            participants += 1;
        }
        if participants > 1 { self.parallel += 1; }
        let now = timer::ticks();
        let cohort = extend.then(|| Peers::new(used, deadline.min(now.saturating_add(LOCAL_TICKS.into()))));
        let mut before = 0;
        let mut loans: [Option<(&mut Lane, &Dispatch)>; cpu::LIMIT] = core::array::from_fn(|_| None);
        for m in &mut self.members {
            let Some(job) = m.job.as_ref() else { continue };
            // Split off only elected lanes in increasing CPU order. No
            // iteration ever borrows a lane already present in `loans`.
            let mut selected = m.mask;
            let mut remaining = &mut m.group.as_mut().unwrap().lanes[..];
            let mut first = 0;
            while selected != 0 {
                let cpu = selected.trailing_zeros() as usize;
                let (lane, tail) = remaining[cpu-first..].split_first_mut().unwrap();
                if extend { before += lane.rotations; }
                loans[cpu] = Some((lane, job));
                remaining = tail;
                first = cpu + 1;
                selected &= selected - 1;
            }
        }
        // Even a lone loan here has no direct broker access. Another
        // process may own a writable view into a shared segment.
        smp::on_cpus(&mut loans, used, |loan| {
            let (lane, job) = loan.as_mut().unwrap();
            lane.execute(job, cohort.as_ref().unwrap_or(&job.peers), None);
        });
        if extend { self.extended += 1; }
        self.previous_compute = cohort.as_ref().is_none_or(Peers::joined) && timer::ticks() != now;
        let mut after = 0;
        let mut profile = profile;
        for i in 0..self.members.len() {
            let m = &mut self.members[i];
            let Some(job) = m.job.take() else { continue };
            assert!(job.peers.joined());
            let g = m.group.as_mut().unwrap();
            let mut selected = m.mask;
            while selected != 0 {
                let cpu = selected.trailing_zeros() as usize;
                let lane = &g.lanes[cpu];
                if extend { after += lane.rotations; }
                self.previous_compute &= lane.elapsed != 0 && lane.pending.is_none() && lane.exit.is_none();
                if lane.elapsed != 0 { m.service[cpu].account(lane.elapsed); }
                selected &= selected - 1;
            }
            let turn = g.retire(m.mask, m.migrations,
                if i == 0 { streams.take() } else { None },
                if i == 0 { profile.take() } else { None }, zenapp::dispatch);
            if let Turn::Exit(code) = turn {
                if i == 0 { return turn; }
                self.exit(i, code);
            }
        }
        if extend { self.rotations += after - before; }
        Turn::Running(1)
    }

    /// First place threads across *all* address spaces, with hard CPU
    /// constraints first. Each occupied CPU then elects a root by weighted
    /// service on its own clock. Local lanes select threads inside that root.
    fn schedule(&mut self) -> Result<u32, ()> {
        let available = smp::available_mask();
        let mut load = crate::scheduler::Load::default();
        let mut used = 0;
        let mut contested = 0;
        for pinned in [true, false] {
            for m in &mut self.members {
                if pinned {
                    m.mask = 0;
                    m.active = m.planned;
                    m.planned = 0;
                }
                let Some(g) = m.group.as_mut() else { continue };
                m.planned |= g.plan(available, pinned, &mut load);
                if !pinned {
                    contested |= used & m.planned;
                    used |= m.planned;
                    if g.waiting != (m.planned == 0) {
                        let state = if m.planned == 0 { ProcessState::Waiting } else { ProcessState::Running };
                        g.lease.state(state);
                        g.waiting = m.planned == 0;
                    }
                }
            }
        }
        // A route may cross address spaces. Recompute both masks before
        // electing a root, while the broker still owns every register file.
        smp::LAYOUT.balance(&mut load, |visit| {
            used = 0;
            contested = 0;
            for m in &mut self.members {
                let Some(g) = m.group.as_mut() else { continue };
                m.planned = g.adjust(visit);
                contested |= used & m.planned;
                used |= m.planned;
            }
        });
        // A CPU requested by exactly one root needs no candidate list.
        // Run the same election on a singleton to advance the service
        // floor and remember the tie winner for the next contested turn.
        if used != contested {
            for (index, m) in self.members.iter_mut().enumerate() {
                let mut sole = m.planned & !contested;
                m.mask = sole;
                while sole != 0 {
                    let cpu = sole.trailing_zeros() as usize;
                    sole &= sole - 1;
                    let fair = &mut self.fair[cpu];
                    let mut demand = m.demand(index, cpu, fair.floor);
                    fair.address_space(core::slice::from_mut(&mut demand));
                    m.service[cpu] = demand.entity;
                }
            }
        }
        if contested == 0 { return Ok(used); }
        self.ready.clear();
        self.ready.try_reserve(self.members.len()).map_err(|_| ())?;
        let mut pending = contested;
        while pending != 0 {
            let cpu = pending.trailing_zeros() as usize;
            let bit = 1 << cpu;
            pending &= !bit;
            let fair = &mut self.fair[cpu];
            self.ready.clear();
            for (index, m) in self.members.iter().enumerate() {
                if m.planned & bit == 0 { continue; }
                self.ready.push(m.demand(index, cpu, fair.floor));
            }
            let winner = fair.address_space(&mut self.ready);
            self.members[winner].mask |= bit;
            for d in &self.ready { self.members[d.index].service[cpu] = d.entity; }
        }
        Ok(used)
    }
}

pub(super) fn run(root: Group, mut streams: Option<&mut Streams>, mut profile: Option<&mut Profile>,
                  deadline: u64) -> u64 {
    let mut family = Family {
        members: Vec::new(), ready: Vec::new(), shared: Default::default(),
        fair: core::array::from_fn(|_| Fair::default()),
        limit: crate::process::limits().messages, peak: 1, parallel: 0, created: 0,
        previous_compute: false, extended: 0, rotations: 0,
    };
    if family.members.try_reserve(1).is_err() { return 517; }
    let Ok(owner) = Member::new(root, 0) else { return 517 };
    family.members.push(owner);
    let result = loop {
        let tick = timer::ticks();
        let completed = smp::completions();
        if tick >= deadline { break 512; }
        if let Some(s) = streams.as_mut() { s.poll(); }
        match family.dispatch(streams.as_deref_mut(), profile.as_deref_mut()) {
            Turn::Exit(code) => break code,
            Turn::Idle => crate::task::idle_until_event(|| timer::ticks() != tick
                || smp::completions() != completed || streams.is_some() && crate::net::pending()),
            Turn::Running(_) => {}
        }
    };
    if crate::limine::cmdline().split_ascii_whitespace().any(|arg| arg == "coretest") {
        log::record(format_args!("[smp] family elections: rounds={} switches={}\n",
                                 family.extended, family.rotations), false);
    }
    log::serial_puts("[process] forked=");
    log::serial_put_dec(family.created as u64);
    log::serial_puts(" peak=");
    log::serial_put_dec(family.peak as u64);
    log::serial_puts(" parallel rounds=");
    log::serial_put_dec(family.parallel as u64);
    log::serial_puts("\n");
    result
}

fn shared_waiter(members: &mut [Member], token: usize) -> Option<&mut super::Thread> {
    let pid = (token >> 32) as u32;
    let index = members.binary_search_by_key(&pid, |m| m.pid).ok()?;
    let group = members[index].group.as_mut()?;
    let thread = group.owned.threads.get_mut(token as u32 as usize)?;
    matches!(thread.state, State::Control { call: 125, blocked: true }).then_some(thread)
}
