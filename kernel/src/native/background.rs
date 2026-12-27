//! Independent, session-owned installed pipelines. Only the private CPL3
//! context crosses CPUs. File and socket grants, pipes, process leases and
//! output stay on the desktop task. A slow AP cannot stall another job.
use super::{diagnostics, print_output, Foreground, Job, ProcessState, Result};
use super::super::service_loan::Mailbox;
use crate::{
    scheduler::{Demand, Entity, Fair, Load, Policy, Wave},
    smp, timer,
};
use alloc::{collections::VecDeque, vec::Vec};

struct Running {
    job: Job,
    next: usize,
    paused: bool,
    // Exactly one mailbox per stage. A missing Service is a live loan;
    // a queued result has returned but has not reached the pipe broker.
    mailboxes: Vec<Mailbox>,
    flight: usize,
}

impl Running {
    fn wait(&self) {
        for mailbox in &self.mailboxes { mailbox.wait(); }
    }

    fn cancel(&mut self) {
        // A cancelled root must retire before its leases, grants or pipes.
        // Never settle discarded results: that could publish a redirection.
        if self.flight == 0 { return; }
        for (stage, child) in self.job.processes.iter_mut().enumerate() {
            if child.service.is_none() {
                child.service = Some(self.mailboxes[stage].cancel().unwrap());
                self.flight -= 1;
            } else if child.result.take().is_none() {
                continue;
            }
            let root = child.service.as_ref().unwrap();
            child.io.lease.account(1, root.elapsed, u64::from(root.migrated));
        }
        assert_eq!(self.flight, 0);
    }
}

struct Receipt {
    output: VecDeque<u8>,
    error: Option<&'static str>,
}

impl Receipt {
    fn print(mut self) {
        print_output(&mut self.output);
        if let Some(error) = self.error { diagnostics::println(error); }
    }
}

struct Entry {
    id: u32,
    name: &'static str,
    service: Entity,
    elapsed: u64,
    cpus: u32,
    peak: usize,
    running: Option<Running>,
    receipt: Option<Receipt>,
}

impl Entry {
    fn settle(&mut self) {
        let run = self.running.as_mut().unwrap();
        assert_eq!(run.flight, 0);
        // Charge every participating CPU, then apply callbacks in stage
        // order. A quick reader must not observe a half-published writer.
        for child in &run.job.processes {
            if child.result.is_none() { continue; }
            let root = child.service.as_ref().unwrap();
            self.cpus |= 1 << root.last_cpu;
            self.elapsed = self.elapsed.saturating_add(root.elapsed);
            self.service.account(root.elapsed);
        }
        if let Err(e) = run.job.settle() {
            run.job.fail(e);
        }
        if run.job.done {
            self.finish();
        }
    }

    fn finish(&mut self) {
        let mut run = self.running.take().unwrap();
        assert_eq!(run.flight, 0);
        let output = run.job.stdout().map(core::mem::take).unwrap_or_default();
        self.receipt = Some(Receipt {
            output,
            error: run.job.error.as_ref().map(|e| e.message),
        });
        // Drop the address spaces, leases, endpoints and grants immediately.
        // Only a bounded result can be collected later by this session.
    }

    fn collect(&mut self) {
        let Some(run) = &mut self.running else { return };
        if run.flight == 0 { return; }
        for (stage, child) in run.job.processes.iter_mut().enumerate() {
            if child.service.is_some() { continue; }
            let Some((root, status)) = run.mailboxes[stage].collect() else { continue };
            child.service = Some(root);
            child.result = Some(status);
            run.flight -= 1;
        }
        if run.flight == 0 { self.settle(); }
    }

    fn candidate(&self, index: usize, election: &Election, extra: bool) -> Option<(usize, u32)> {
        let run = self.running.as_ref()?;
        if run.paused { return None; }
        let planned = &election.order[..election.count];
        let last = planned.iter().rposition(|&(job, _)| job == index);
        if extra != (run.flight != 0 || last.is_some()) { return None; }
        let stages = &run.job.processes;
        let start = if let Some(slot) = last {
            // A local slice settles immediately, with no pending APs.
            if election.wave.cpu(slot) == Some(0) { return None; }
            (planned[slot].1 + stages.len() - run.next) % stages.len() + 1
        } else { 0 };
        for offset in start..stages.len() {
            let i = (run.next + offset) % stages.len();
            let child = &stages[i];
            if child.exited || child.blocked || child.result.is_some() { continue; }
            let Some(root) = child.service.as_ref() else { continue };
            // Reserve CPU 0 for desktop work whenever this stage can run
            // remotely. A one-CPU guest still makes bounded local progress.
            let mask = if root.affinity & !1 != 0 { root.affinity & !1 } else { 1 };
            if mask & election.wave.eligible() != 0 && (!extra || mask != 1) {
                return Some((i, mask));
            }
        }
        None
    }

    fn dispatch(&mut self, stage: usize, cpu: usize) {
        let run = self.running.as_mut().unwrap();
        run.next = (stage + 1) % run.job.processes.len();
        let child = &mut run.job.processes[stage];
        if let Err(e) = child.runnable() {
            run.cancel();
            run.job.fail(e);
            self.finish();
            return;
        }
        if cpu == 0 {
            child.result = Some(child.service.as_mut().unwrap().slice());
            self.peak = self.peak.max(1);
            self.settle();
            return;
        }
        if run.mailboxes[stage].submit(cpu, &mut child.service) {
            run.flight += 1;
            self.peak = self.peak.max(run.flight);
        } else {
            // No transfer took place. Keep the stage eligible for retry.
            run.next = stage;
        }
    }

    fn pause(&mut self, paused: bool, floor: u64) -> Result<()> {
        let run = self.running.as_mut().ok_or("job already finished")?;
        if run.paused == paused { return Ok(()); }
        if !paused { self.service.place(floor, floor, true); }
        for child in &run.job.processes {
            if !child.exited && !child.blocked {
                child.io.lease.state(if paused { ProcessState::Waiting } else { ProcessState::Running });
            }
        }
        run.paused = paused;
        Ok(())
    }

    fn report(&self) {
        let state = match &self.running {
            Some(run) if run.paused => "stopped",
            Some(_) => "running",
            None if self.receipt.as_ref().unwrap().error.is_some() => "failed",
            None => "done",
        };
        diagnostics::record(format_args!(
            "[job] group={} {} {} slices={} runtime_tsc={} cpus={:#x} peak_loans={}\n",
            self.id, self.name, state, self.service.slices(), self.elapsed, self.cpus, self.peak,
        ), true);
    }
}

/// Plan only indices. Keep the roots, mailboxes and grants at their owners
/// until all conflicts between the elected stages have been resolved.
struct Election {
    wave: Wave,
    order: [(usize, usize); crate::cpu::LIMIT],
    count: usize,
}

#[derive(Default)]
pub(super) struct Jobs {
    entries: Vec<Entry>,
    ready: Vec<Demand>,
    fair: Fair,
}

impl Jobs {
    fn start(&mut self, line: &str) -> Result<()> {
        // Uncollected receipts also consume a slot, even though their
        // address spaces and live process registrations have been released.
        if self.entries.len() >= crate::process::limits().processes {
            return Err("collect completed jobs first");
        }
        self.entries.try_reserve(1).map_err(|_| "no job memory")?;
        self.ready.clear();
        self.ready.try_reserve(self.entries.len() + 1).map_err(|_| "no scheduler memory")?;
        let paused = line.strip_prefix("--paused ");
        let job = Job::parse(paused.unwrap_or(line).trim(), 0, true)?;
        let mut mailboxes = Vec::new();
        mailboxes.try_reserve_exact(job.processes.len()).map_err(|_| "no job mailboxes")?;
        for _ in &job.processes {
            mailboxes.push(Mailbox::new().ok_or("no job mailbox")?);
        }
        let leader = job.processes[0].io.lease.info();
        let mut entry = Entry {
            id: leader.group, name: leader.name, service: Entity::NEW, elapsed: 0, cpus: 0, peak: 0,
            running: Some(Running { job, next: 0, paused: false, mailboxes, flight: 0 }),
            receipt: None,
        };
        entry.service.place(0, self.fair.floor, false);
        if paused.is_some() { entry.pause(true, self.fair.floor)?; }
        entry.report();
        self.entries.push(entry);
        Ok(())
    }

    fn remove(&mut self, index: usize) -> Entry {
        let entry = self.entries.remove(index);
        if self.entries.is_empty() { *self = Self::default(); }
        entry
    }

    fn advance(&mut self) {
        if self.entries.is_empty() { return; }
        let start = timer::ticks();
        // Give each competing job a chance before expanding an existing
        // pipeline onto spare APs. Rotate stages within the winning group.
        for _ in 0..64 {
            let mut active = 0;
            for entry in &mut self.entries {
                entry.collect();
                if entry.running.as_ref().is_some_and(|run| !run.paused) { active += 1; }
            }
            if active == 0 { return; }
            if timer::ticks() != start { return; }
            let mut election = Election {
                wave: Wave::new(smp::available_mask()),
                order: [(0, 0); crate::cpu::LIMIT],
                count: 0,
            };
            let mut load = Load::default();
            let mut extra = false;
            while election.wave.free() != 0 {
                self.ready.clear();
                let mut reserved = 0;
                for (index, entry) in self.entries.iter().enumerate() {
                    if let Some((_, allowed)) = entry.candidate(index, &election, extra) {
                        let free = allowed & election.wave.free();
                        if free.is_power_of_two() { reserved |= free; }
                        self.ready.push(Demand { index, id: entry.id.into(), entity: entry.service });
                    }
                }
                if self.ready.is_empty() {
                    if extra || election.wave.free() & !1 == 0 { break; }
                    extra = true;
                    continue;
                }
                let winner = self.fair.address_space(&mut self.ready);
                for demand in &self.ready { self.entries[demand.index].service = demand.entity; }
                let (stage, allowed) = self.entries[winner].candidate(winner, &election, extra).unwrap();
                election.order[election.count] = (winner, stage);
                assert!(election.wave.admit(election.count, allowed, |slot, mut free| {
                    if free & !reserved != 0 { free &= !reserved; }
                    let (job, stage) = election.order[slot];
                    let run = self.entries[job].running.as_ref().unwrap();
                    let root = run.job.processes[stage].service.as_ref().unwrap();
                    smp::LAYOUT.place(&mut load, free, root.last_cpu, Policy::Balanced)
                }));
                election.count += 1;
                if active > 1 && timer::ticks() != start { break; }
            }
            // With a single pipeline publish all APs before collecting
            // returns, even if a PIT edge splits the publications. A failed
            // stage can cancel the rest of its job during dispatch.
            for (slot, &(job, stage)) in election.order[..election.count].iter().enumerate() {
                let entry = &mut self.entries[job];
                if entry.running.is_none() { continue; }
                entry.dispatch(stage, election.wave.cpu(slot).unwrap());
                if active > 1 && timer::ticks() != start { return; }
            }
            if election.count == 0 || timer::ticks() != start { break; }
        }
    }
}

impl Foreground {
    /// Completed user work requires a desktop broker visit before HLT.
    pub(crate) fn jobs_ready() -> bool {
        Mailbox::returned()
    }

    /// Advance background processes even when a modal window owns the keyboard.
    pub(crate) fn advance_jobs(&mut self) {
        self.background.advance();
    }

    /// Retire pending roots before clearing the current account's grants.
    pub(crate) fn end_jobs(&mut self) {
        self.waiting_group = None;
        if !self.background.entries.is_empty() {
            let count = self.background.entries.len();
            for entry in &mut self.background.entries {
                if let Some(run) = &mut entry.running { run.cancel(); }
            }
            smp::drain();
            self.background = Jobs::default();
            assert!(!Self::jobs_ready());
            diagnostics::record(format_args!("[job] session retired groups={count}\n"), false);
        }
    }

    /// Waiting owns the prompt, never the job. Interrupting a wait leaves
    /// the target under the same scheduler, weight and cancellation rules.
    pub(super) fn tick_wait(&mut self, group: u32, lock_session: impl FnOnce()) {
        if let Some(e) = crate::keyboard::foreground_event(false) {
            if e.super_key && matches!(e.key, super::Key::Char(b'l' | b'L')) {
                self.end_jobs();
                lock_session();
            } else {
                crate::keyboard::flush();
                diagnostics::println("wait interrupted");
            }
        } else {
            let jobs = &mut self.background;
            let i = jobs.entries.binary_search_by_key(&group, |e| e.id).unwrap();
            if jobs.entries[i].receipt.is_none() { return; }
            jobs.remove(i).receipt.unwrap().print();
        }
        self.waiting_group = None;
        diagnostics::puts("voryael> ");
    }

    /// Job IDs are monotonic process group IDs in this session's own table.
    pub(crate) fn job_command(&mut self, command: &str, args: &str) -> Result<()> {
        let jobs = &mut self.background;
        match command {
            "bg" => return jobs.start(args.trim()),
            "jobs" if args.is_empty() => {
                if jobs.entries.is_empty() { diagnostics::println("no background jobs"); }
                for entry in &jobs.entries { entry.report(); }
                return Ok(());
            }
            "jobs" => return Err("usage: jobs"),
            _ => {}
        }
        let mut words = args.split_ascii_whitespace();
        let id = words.next().and_then(|s| s.parse::<u32>().ok()).ok_or("expected job group")?;
        let i = jobs.entries.binary_search_by_key(&id, |e| e.id).map_err(|_| "no such job")?;
        let arg = match command {
            "weight" => Some(words.next().and_then(|s| s.parse::<u32>().ok())
                .filter(|n| (64..=4096).contains(n)).ok_or("usage: weight GROUP 64..4096")?),
            "affinity" => Some(words.next().and_then(|s| s.parse::<u32>().ok())
                .filter(|n| *n != 0 && n & !smp::online_mask() == 0)
                .ok_or("usage: affinity GROUP CPU-MASK")?),
            _ => None,
        };
        if words.next().is_some() { return Err("expected one job group"); }
        if let Some(run) = jobs.entries[i].running.as_ref().filter(|run| run.flight != 0) {
            // An explicit stop/cancel/foreground transition must not return
            // while another CPU can still execute this process.
            if !matches!(command, "kill" | "wait") {
                run.wait();
                jobs.entries[i].collect();
            }
        }
        match command {
            "kill" => {
                if let Some(run) = &mut jobs.entries[i].running { run.cancel(); }
                jobs.remove(i);
            }
            "weight" | "affinity" => {
                let entry = &mut jobs.entries[i];
                let run = entry.running.as_mut().ok_or("job already finished")?;
                let arg = arg.unwrap();
                if command == "weight" {
                    entry.service.set_weight(arg).unwrap();
                } else {
                    for child in &mut run.job.processes {
                        child.allowed = arg;
                        child.service.as_mut().unwrap().affinity = arg;
                    }
                }
            }
            "stop" | "cont" => jobs.entries[i].pause(command == "stop", jobs.fair.floor)?,
            "fg" | "wait" => {
                if self.job.is_some() || self.waiting_group.is_some() { return Err("foreground busy"); }
                if command == "wait" && jobs.entries[i].running.is_some() {
                    if jobs.entries[i].running.as_ref().unwrap().paused { return Err("job stopped"); }
                    self.waiting_group = Some(id);
                    return Ok(());
                }
                let mut entry = jobs.remove(i);
                if let Some(receipt) = entry.receipt {
                    receipt.print();
                } else {
                    entry.pause(false, jobs.fair.floor)?;
                    self.job = Some(entry.running.unwrap().job);
                    self.waiting = false;
                    self.prompt = true;
                }
            }
            _ => return Err("unknown job command"),
        }
        Ok(())
    }
}
