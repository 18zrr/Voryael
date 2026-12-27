//! PID-indexed snapshots. A PID is never reused, even if its owner has
//! already been reaped. Only the launcher can put a child into a job.
use alloc::vec::Vec;

/// Resource ceilings, independent of both CPU masks and physical RAM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Simultaneously registered address spaces.
    pub processes: usize,
    /// Live threads plus joinable zombies in one address space.
    pub threads: usize,
    /// Launch budget for a single foreground pipeline.
    pub stages: usize,
    /// File descriptors in one compatibility process, including stdio.
    pub descriptors: usize,
    /// Outstanding process-local storage and socket completions.
    pub io: usize,
    /// Simultaneous TCP descriptors, including connections draining a FIN.
    pub sockets: usize,
    /// Outstanding process-owned DNS requests.
    pub queries: usize,
    /// Open profile handles and entries the broker may create in BrowserData.
    pub profile_files: usize,
    /// Queued messages in a native parent/child mailbox.
    pub messages: usize,
    /// The original paired-service ABI defaults to eight messages.
    pub paired_messages: usize,
    /// Pending realtime or payload-bearing signals across an ELF launch.
    pub signals: usize,
    /// Optional per-address-space page slots on a persistent account disk.
    pub swap: usize,
    /// Private compatibility temporary file data, in 4 KiB pages per process.
    pub tmp_pages: usize,
    /// Absolute wall-time budget for one boot launch including all descendants.
    pub run_ticks: usize,
}

impl Limits {
    /// Default policy for media without an explicit resource configuration.
    pub const DEFAULT: Self = Self { processes: 1024, threads: 512, stages: 64, descriptors: 1024,
                                     io: 8, sockets: 8, queries: 8, profile_files: 16,
                                     messages: 32, paired_messages: 8, swap: 0, tmp_pages: 4096,
                                     signals: 128, run_ticks: 9000 };
    /// Bound the space needed for a single completion service pass.
    pub const SOCKETS: usize = 256;

    /// Parse each administrator option once. Ambiguous or invalid input
    /// cannot raise the default policy.
    pub fn parse(line: &str) -> Option<Self> {
        let mut policy = Self::DEFAULT;
        let mut seen = 0;
        for arg in line.split_ascii_whitespace() {
            let Some((name, value)) = arg.split_once('=') else { continue };
            let (field, bit, limit) = match name {
                "max-procs" => (&mut policy.processes, 1, 65536),
                "max-threads" => (&mut policy.threads, 2, 4096),
                "max-stages" => (&mut policy.stages, 4, 256),
                "max-fds" => (&mut policy.descriptors, 8, 16384),
                "max-io" => (&mut policy.io, 16, 256),
                "swap-pages" => (&mut policy.swap, 32, 32768),
                "max-messages" => (&mut policy.messages, 64, 1024),
                "max-sockets" => (&mut policy.sockets, 128, Self::SOCKETS),
                "max-queries" => (&mut policy.queries, 256, 128),
                "max-profile-files" => (&mut policy.profile_files, 512, 256),
                "tmp-pages" => (&mut policy.tmp_pages, 1024, 32768),
                "max-run-ticks" => (&mut policy.run_ticks, 2048, Self::DEFAULT.run_ticks),
                "max-signals" => (&mut policy.signals, 4096, 4096),
                _ => continue,
            };
            if seen & bit != 0 { return None; }
            seen |= bit;
            let min = usize::from(!matches!(name, "swap-pages" | "tmp-pages"));
            *field = value.parse().ok().filter(|n| (min..=limit).contains(n))?;
        }
        if policy.descriptors < 3 { return None; }
        if seen & 64 != 0 { policy.paired_messages = policy.messages; }
        policy.stages = policy.stages.min(policy.processes);
        Some(policy)
    }
}

/// Reserve a descriptor before creating its backing object. The caller has
/// exclusive ownership through publication. A failed operation leaves an
/// empty slot for the next attempt; a close never renumbers other handles.
#[cfg(any(test, feature = "native-run"))]
pub(crate) fn vacant<T>(slots: &mut Vec<Option<T>>, limit: usize) -> Result<usize, i64> {
    if let Some(i) = slots.iter().take(limit).position(Option::is_none) { return Ok(i); }
    if slots.len() >= limit { return Err(-24); }
    slots.try_reserve(1).map_err(|_| -12i64)?;
    let i = slots.len();
    slots.push(None);
    Ok(i)
}

/// Application state at the last broker handoff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessState {
    /// Runnable, including execution on one or more CPUs.
    Running,
    /// Blocked waiting for an event, I/O or a peer.
    Waiting,
    /// Exited, awaiting the supervisor's final cleanup.
    Terminated,
}

/// Public inventory data; execution registers and mappings stay with their owners.
#[derive(Debug, Clone, Copy)]
pub struct Process {
    pub id: u32,
    pub name: &'static str,
    pub state: ProcessState,
    pub parent: u32,
    pub uid: u16,
    pub group: u32,
    pub session: u32,
    pub threads: usize,
    pub runtime_tsc: u64,
    pub migrations: u64,
    pub stack_pointer: usize,
    pub program_counter: usize,
}

impl Process {
    /// Create a new session and process group led by `id`.
    pub fn new(id: u32, name: &'static str) -> Self {
        Self {
            id, name, state: ProcessState::Running, parent: 0, uid: 0,
            group: id, session: id, threads: 1, runtime_tsc: 0, migrations: 0,
            stack_pointer: 0, program_counter: 0,
        }
    }
}

/// Grow the inventory on demand. Monotonic insertion keeps it sorted and
/// allows binary lookup even after arbitrary parent/child teardown.
pub struct ProcessManager {
    pub(crate) processes: Vec<Process>,
    pub(crate) limits: Limits,
    next_id: u32,
}

impl ProcessManager {
    /// Empty registry, requiring no allocator during early boot.
    pub const fn new() -> Self {
        Self { processes: Vec::new(), limits: Limits::DEFAULT, next_id: 1 }
    }

    /// Create a top-level kernel process. Zero denotes resource exhaustion.
    pub fn create_process(&mut self, name: &'static str) -> u32 {
        self.register(name, 0, 0, None).unwrap_or(0)
    }

    /// Start a job or join its existing leader. A terminal's children form
    /// separate process groups within its session. A pipeline started by
    /// the desktop directly has no user parent and shares the first stage's SID.
    pub(crate) fn register(&mut self, name: &'static str, parent: u32, uid: u16,
                           leader: Option<u32>) -> Option<u32> {
        if self.processes.len() >= self.limits.processes || self.next_id > i32::MAX as u32 {
            return None;
        }
        let id = self.next_id;
        let mut p = Process { parent, uid, ..Process::new(id, name) };
        if parent != 0 {
            let owner = self.get_process(parent)?;
            if owner.uid != uid || owner.state == ProcessState::Terminated { return None; }
            p.session = owner.session;
        }
        if let Some(group) = leader {
            let first = self.get_process(group)?;
            if first.uid != uid || first.parent != parent || first.group != group
                || first.state == ProcessState::Terminated
                || (parent != 0 && first.session != p.session) { return None; }
            p.group = group;
            p.session = first.session;
        }
        self.processes.try_reserve(1).ok()?;
        self.processes.push(p);
        self.next_id += 1;
        Some(id)
    }

    /// Fork stays in the caller's job, even if its original leader has
    /// exited. Only the existing owner supplies the identity and group.
    pub(crate) fn fork(&mut self, parent: u32) -> Option<u32> {
        let p = *self.get_process(parent)?;
        let id = self.register(p.name, parent, p.uid, None)?;
        self.get_mut(id)?.group = p.group;
        Some(id)
    }

    /// Release parental authority at exit, even if a zombie stays visible
    /// until its own parent consumes the status.
    pub(crate) fn exit(&mut self, id: u32) {
        let index = self.index(id).expect("live process");
        self.processes[index].state = ProcessState::Terminated;
        self.processes[index].threads = 0;
        for child in &mut self.processes[index + 1..] {
            if child.parent == id { child.parent = 0; }
        }
    }

    fn index(&self, id: u32) -> Option<usize> {
        self.processes.binary_search_by_key(&id, |p| p.id).ok()
    }

    /// Look up a live lease or a zombie still owned by its supervisor.
    pub fn get_process(&self, id: u32) -> Option<&Process> {
        self.index(id).map(|i| &self.processes[i])
    }

    pub(crate) fn get_mut(&mut self, id: u32) -> Option<&mut Process> {
        self.index(id).map(|i| &mut self.processes[i])
    }

    /// Reap an identity. Children are adopted by the kernel without
    /// changing their group, account, session or inherited capabilities.
    pub fn terminate_process(&mut self, id: u32) -> bool {
        let Some(i) = self.index(id) else { return false };
        self.processes.remove(i);
        for child in &mut self.processes[i..] {
            if child.parent == id { child.parent = 0; }
        }
        if self.processes.is_empty() { self.processes = Vec::new(); }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_jobs_enforce_policy_and_never_resurrect_stale_pids() {
        let mut manager = ProcessManager::new();
        manager.limits = Limits::parse("test max-threads=128 max-procs=83").unwrap();
        let parent = manager.register("Terminal", 0, 1000, None).unwrap();
        let leader = manager.register("echo", parent, 1000, None).unwrap();
        assert!(manager.register("wrong uid", parent, 1001, None).is_none());
        assert!(manager.register("wrong job", 0, 1000, Some(leader)).is_none());
        for _ in 2..83 {
            let id = manager.register("upper", parent, 1000, Some(leader)).unwrap();
            let row = manager.get_process(id).unwrap();
            assert_eq!((row.parent, row.group, row.session), (parent, leader, parent));
        }
        assert_eq!(manager.create_process("limit"), 0);
        assert!(manager.terminate_process(parent));
        assert!(!manager.terminate_process(parent));
        assert!(manager.processes.iter().all(|p| p.parent == 0 && p.session == parent));
        manager.get_mut(leader).unwrap().state = ProcessState::Terminated;
        assert!(manager.register("zombie", leader, 1000, None).is_none());
        for id in (2..=83).rev() { assert!(manager.terminate_process(id)); }
        for id in 84..10084 {
            assert_eq!(manager.create_process("short"), id);
            assert!(manager.terminate_process(id));
            assert!(manager.get_process(id).is_none());
        }
        assert_eq!(manager.processes.capacity(), 0);
        manager.next_id = i32::MAX as u32;
        assert_eq!(manager.create_process("last"), i32::MAX as u32);
        assert_eq!(manager.create_process("wrapped"), 0);
    }

    #[test]
    fn exiting_parent_loses_authority_before_its_own_reap() {
        let mut table = ProcessManager::new();
        let leader = table.register("first", 0, 1000, None).unwrap();
        let parent = table.fork(leader).unwrap();
        let child = table.fork(parent).unwrap();
        table.exit(parent);
        assert!(table.fork(parent).is_none());
        assert_eq!(table.get_process(parent).unwrap().threads, 0);
        let row = table.get_process(child).unwrap();
        assert_eq!((row.parent, row.uid, row.group, row.session), (0, 1000, leader, leader));
        assert!(table.terminate_process(parent));
        assert!(table.terminate_process(leader));
        let later = table.fork(child).unwrap();
        let row = table.get_process(later).unwrap();
        assert_eq!((row.parent, row.uid, row.group, row.session), (child, 1000, leader, leader));
    }

    #[test]
    fn descriptor_growth_and_reuse_preserve_other_handles() {
        let mut slots = Vec::new();
        for id in 0..Limits::SOCKETS {
            assert_eq!(vacant(&mut slots, Limits::SOCKETS), Ok(id));
            assert_eq!(vacant(&mut slots, Limits::SOCKETS), Ok(id));
            slots[id] = Some(id);
        }
        assert_eq!(vacant(&mut slots, Limits::SOCKETS), Err(-24));
        slots[117] = None;
        assert_eq!(vacant(&mut slots, 8), Err(-24));
        assert_eq!(vacant(&mut slots, Limits::SOCKETS), Ok(117));
        assert_eq!(slots.len(), Limits::SOCKETS);
        for (i, &v) in slots.iter().enumerate() { assert_eq!(v, (i != 117).then_some(i)); }
    }

    #[test]
    fn boot_deadline_may_only_be_shortened() {
        assert_eq!(Limits::parse("").unwrap().run_ticks, 9000);
        for n in [1, 96, 9000] {
            let limits = Limits::parse(&alloc::format!("max-run-ticks={n} max-threads=2")).unwrap();
            assert_eq!((limits.run_ticks, limits.threads), (n, 2));
        }
        for arg in ["0", "-1", "9001", "18446744073709551616", "2 max-run-ticks=1"] {
            assert_eq!(Limits::parse(&alloc::format!("max-run-ticks={arg}")), None);
        }
    }

    #[test]
    fn reject_invalid_or_ambiguous_boot_limits() {
        assert_eq!(Limits::parse("tmp-pages=0").unwrap().tmp_pages, 0);
        assert_eq!(Limits::parse("tmp-pages=32768").unwrap().tmp_pages, 32768);
        assert!(Limits::parse("tmp-pages=32769").is_none());
        assert!(Limits::parse("tmp-pages=1024 tmp-pages=1024").is_none());
        for line in ["max-threads=0", "max-procs=-1", "max-stages=257",
                     "max-threads=1 max-threads=2", "max-procs=65537", "max-fds=2",
                     "max-fds=16385", "max-fds=128 max-fds=64", "max-io=0",
                     "max-io=257", "max-io=8 max-io=12", "swap-pages=32769",
                     "swap-pages=1 swap-pages=0", "swap-pages=-1", "max-messages=0",
                     "max-messages=1025", "max-messages=1 max-messages=2",
                     "max-signals=0", "max-signals=4097", "max-signals=8 max-signals=1",
                     "max-sockets=0", "max-sockets=257", "max-sockets=7 max-sockets=8",
                     "max-queries=129", "max-queries=0", "max-queries=2 max-queries=2",
                     "max-profile-files=0", "max-profile-files=257",
                     "max-profile-files=24 max-profile-files=25"] {
            assert_eq!(Limits::parse(line), None);
        }
        assert_eq!(Limits::parse("max-procs=8 max-stages=32").unwrap().stages, 8);
        assert_eq!(Limits::parse("max-fds=129").unwrap().descriptors, 129);
        assert_eq!(Limits::parse("max-io=128").unwrap().io, 128);
        let limits = Limits::parse("max-profile-files=144 max-sockets=256 max-queries=77").unwrap();
        assert_eq!((limits.profile_files, limits.sockets, limits.queries), (144, 256, 77));
        assert_eq!(Limits::parse("").unwrap().paired_messages, 8);
        assert_eq!(Limits::parse("max-messages=1024").unwrap().paired_messages, 1024);
        assert_eq!(Limits::parse("max-signals=4096").unwrap().signals, 4096);
        assert_eq!(Limits::parse("").unwrap().swap, 0);
        assert_eq!(Limits::parse("swap-pages=0").unwrap().swap, 0);
        assert_eq!(Limits::parse("swap-pages=32768").unwrap().swap, 32768);
    }
}
