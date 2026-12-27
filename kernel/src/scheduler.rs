//! EEVDF-inspired scheduling. Native queues keep one entity with each
//! thread. Fixed kernel worker queues share the same service arithmetic.
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
const NORMAL: u32 = 1024;
const SCALE: u64 = 1 << 26;
const REQUEST: u64 = 4096;

#[derive(Clone, Copy)]
pub(crate) struct Entity {
    weight: u32,
    deadline_step: u64,
    service: u64,
    slices: u64,
}

impl Entity {
    pub(crate) const NEW: Self = Self {
        weight: NORMAL, deadline_step: SCALE / NORMAL as u64, service: 0, slices: 0,
    };

    pub(crate) fn set_weight(&mut self, weight: u32) -> Option<u32> {
        if !(64..=4096).contains(&weight) { return None; }
        self.deadline_step = SCALE / weight as u64;
        Some(core::mem::replace(&mut self.weight, weight))
    }

    /// Unprivileged ELF threads can give up priority. Five nice steps
    /// halve the share, staying within the native 64..=4096 weight range.
    /// Keep all service already charged, including debt from the old weight.
    #[cfg(any(test, feature = "native-run"))]
    pub(crate) fn nice(&mut self, value: u8) {
        assert!(value <= 19);
        const FIRST: [u32; 5] = [NORMAL, 891, 776, 676, 588];
        let weight = FIRST[value as usize % 5] >> (value / 5);
        self.set_weight(weight).expect("nice weight");
    }

    pub(crate) fn slices(&self) -> u64 { self.slices }

    fn charge(&mut self, cost: u64) {
        self.service += (self.deadline_step * cost).div_ceil(REQUEST);
        self.slices = self.slices.saturating_add(1);
    }

    /// Only subtract samples read on this same CPU inside a dispatch.
    pub(crate) fn account(&mut self, elapsed: u64) {
        self.charge((elapsed >> 12).clamp(1, REQUEST * 4));
    }

    /// Carry relative debt across CPUs with unrelated queue clocks. A
    /// sleeper rejoins at the local frontier with at most a quarter of one
    /// request of credit. Never give it credit proportional to sleep time.
    pub(crate) fn place(&mut self, previous_floor: u64, floor: u64, waking: bool) {
        let debt = self.service.saturating_sub(previous_floor);
        let credit = if waking { self.deadline_step / 4 } else { 0 };
        self.service = floor.saturating_add(debt).saturating_sub(credit);
    }
}

/// CPU-local virtual time and last tie winner. The ready list contains
/// only eligible *placements*; compute service eligibility here on the
/// owning CPU. A timer or a voluntary yield can choose a local successor
/// without acquiring any other CPU's lock.
#[derive(Default)]
pub(crate) struct Fair {
    pub(crate) floor: u64,
    previous: u64,
}

impl Fair {
    pub(crate) fn pick<T>(&mut self, ready: &mut [T], entity: fn(&mut T) -> (&mut Entity, u64)) -> usize {
        assert!(!ready.is_empty());
        // A sole runnable entity is always eligible. With two positive
        // weights only the lesser service is below the weighted mean,
        // unless both are equal. In that case compare deadlines and
        // rotate exact ties just as in the general election below.
        if ready.len() <= 2 {
            let (a, first) = entity(&mut ready[0]);
            let (left, step) = (a.service, a.deadline_step);
            let (minimum, index, id) = if ready.len() == 1 {
                (left, 0, first)
            } else {
                let (b, second) = entity(&mut ready[1]);
                let right = (b.service, b.deadline_step);
                let choose_second = right < (left, step)
                    || (right == (left, step) && first == self.previous);
                (left.min(b.service), usize::from(choose_second),
                 if choose_second { second } else { first })
            };
            self.previous = id;
            self.advance(ready, entity, minimum);
            return index;
        }
        let mut total = 0u128;
        let mut weight = 0u64;
        let mut minimum = u64::MAX;
        let mut start = 0;
        for (i, task) in ready.iter_mut().enumerate() {
            let (t, id) = entity(task);
            if id == self.previous { start = i + 1; }
            minimum = minimum.min(t.service);
            total += u128::from(t.service) * u128::from(t.weight);
            weight += u64::from(t.weight);
        }
        let mut deadline = u64::MAX;
        let mut chosen = 0;
        for offset in 0..ready.len() {
            let mut i = start + offset;
            if i >= ready.len() { i -= ready.len(); }
            let (t, id) = entity(&mut ready[i]);
            if u128::from(t.service) * u128::from(weight) <= total
                && t.service + t.deadline_step < deadline {
                deadline = t.service + t.deadline_step;
                chosen = i;
                self.previous = id;
            }
        }
        self.advance(ready, entity, minimum);
        chosen
    }

    fn advance<T>(&mut self, ready: &mut [T], entity: fn(&mut T) -> (&mut Entity, u64), minimum: u64) {
        self.floor = minimum;
        if minimum >= 1 << 48 {
            for task in ready { entity(task).0.service -= minimum; }
            self.floor = 0;
        }
    }

    /// Resolve contention between address spaces independently on each
    /// CPU. Otherwise a process receiving its first CPU every turn can
    /// starve its own threads pinned to a different, contested CPU.
    pub(crate) fn address_space(&mut self, ready: &mut [Demand]) -> usize {
        let winner = self.pick(ready, |d| (&mut d.entity, d.id));
        ready[winner].index
    }
}

/// One candidate per address space on this CPU, regardless of thread count.
pub(crate) struct Demand {
    pub(crate) index: usize,
    pub(crate) id: u64,
    pub(crate) entity: Entity,
}

/// CPUID topology for a logical CPU. Unknown CPUs use distinct core IDs
/// and no hybrid preference. The package and core IDs include all high bits.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Topology {
    pub(crate) core: u32,
    pub(crate) package: u32,
    pub(crate) kind: u8,
}

/// Advisory placement. These policies never override hard affinity or
/// leave a runnable thread idle behind another on a busy processor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Policy {
    #[default]
    Balanced,
    Performance,
    Efficiency,
}

/// Place a loan on a free AP. Only a *returning* actor has state to reuse.
/// Within a group of eight completions prefer its old CPU, then the least
/// serviced CPU. A new process must not inherit another's locality credit.
pub(crate) fn remote(mut free: u32, previous: usize, completed: impl Fn(usize) -> u64) -> usize {
    debug_assert!(free != 0 && free & 1 == 0);
    if free.is_power_of_two() { return free.trailing_zeros() as usize; }
    let mut best = (u64::MAX, true, u64::MAX, usize::MAX);
    while free != 0 {
        let i = free.trailing_zeros() as usize;
        free &= free - 1;
        let load = completed(i);
        best = best.min((load / 8, i != previous, load, i));
        if load == 0 && (i == previous || previous == 0) { break; }
    }
    best.3
}

/// Immutable after the BSP publishes the online mask. Avoid copying a
/// topology vector into every process or scanning all siblings per CPU.
pub(crate) struct Layout {
    cores: [AtomicU32; 32],
    packages: [AtomicU32; 32],
    performance: AtomicU32,
    efficiency: AtomicU32,
}

/// One shared placement pass across all participating address spaces.
#[derive(Default)]
pub(crate) struct Load {
    depth: [u32; 32],
    used: u32,
    allowed: u32,
    crowded: u32,
    cores: u32,
    packages: u32,
}

/// Affinity, previous CPU, policy and the planned single-bit target.
pub(crate) type Adjust<'a> = dyn FnMut(u32, usize, Policy, &mut u32) + 'a;

/// A preference may narrow the mask; it may never empty or enlarge it.
#[inline]
fn prefer(candidates: u32, preferred: u32) -> u32 {
    let matched = candidates & preferred;
    if matched != 0 { matched } else { candidates }
}

impl Layout {
    pub(crate) const fn new() -> Self {
        Self {
            cores: [const { AtomicU32::new(0) }; 32],
            packages: [const { AtomicU32::new(0) }; 32],
            performance: AtomicU32::new(0),
            efficiency: AtomicU32::new(0),
        }
    }

    pub(crate) fn init(&self, cpus: &[Topology]) {
        let (mut performance, mut efficiency) = (0, 0);
        for (i, cpu) in cpus.iter().enumerate() {
            let (mut core, mut package) = (0, 0);
            for (j, other) in cpus.iter().enumerate() {
                if cpu.package == other.package {
                    package |= 1 << j;
                    if cpu.core == other.core { core |= 1 << j; }
                }
            }
            self.cores[i].store(core, Relaxed);
            self.packages[i].store(package, Relaxed);
            match cpu.kind {
                0x20 => efficiency |= 1 << i,
                0x40 => performance |= 1 << i,
                _ => {}
            }
        }
        self.performance.store(performance, Relaxed);
        self.efficiency.store(efficiency, Relaxed);
    }

    pub(crate) fn masks(&self, i: usize) -> (u32, u32) {
        let bit = 1 << i;
        (self.cores[i].load(Relaxed) | bit, self.packages[i].load(Relaxed) | bit)
    }

    /// Honor affinity and queue depth before considering power or locality.
    /// Balanced and performance spread over physical cores. Efficiency
    /// packs work on the requested class, occupied packages and SMT peers.
    fn select(&self, load: &Load, mask: u32, previous: usize, policy: Policy) -> usize {
        debug_assert_ne!(mask, 0);
        if mask.is_power_of_two() { return mask.trailing_zeros() as usize; }
        let mut candidates = mask & !load.used;
        if candidates == 0 {
            let mut min = u32::MAX;
            let mut pending = mask;
            while pending != 0 {
                let i = pending.trailing_zeros() as usize;
                pending &= pending - 1;
                let depth = load.depth[i];
                if depth < min { min = depth; candidates = 0; }
                if depth == min { candidates |= 1 << i; }
            }
        }
        if policy == Policy::Efficiency {
            candidates = prefer(candidates, !self.performance.load(Relaxed));
            candidates = prefer(candidates, self.efficiency.load(Relaxed));
            candidates = prefer(candidates, load.packages);
            candidates = prefer(candidates, load.cores);
        } else {
            candidates = prefer(candidates, !load.cores);
            if policy == Policy::Performance {
                candidates = prefer(candidates, !self.efficiency.load(Relaxed));
                candidates = prefer(candidates, self.performance.load(Relaxed));
            }
        }
        if candidates & (1 << previous) != 0 { return previous; }
        prefer(candidates, self.packages[previous].load(Relaxed)).trailing_zeros() as usize
    }

    pub(crate) fn place(&self, load: &mut Load, mask: u32, previous: usize, policy: Policy) -> usize {
        let cpu = self.select(load, mask, previous, policy);
        let (core, package) = self.masks(cpu);
        load.cores |= core;
        load.packages |= package;
        load.allowed |= mask;
        load.crowded |= load.used & (1 << cpu);
        load.used |= 1 << cpu;
        load.depth[cpu] += 1;
        cpu
    }

    /// Once the initial placements are complete, try to fill idle CPUs
    /// by moving a chain of eligible threads. No running thread is moved.
    /// Each scan must visit the same planned targets, including every root.
    pub(crate) fn balance(&self, load: &mut Load, mut scan: impl FnMut(&mut Adjust<'_>)) {
        while load.crowded != 0 && load.allowed & !load.used != 0 {
            let mut edges = [0u32; 32];
            scan(&mut |mask, _, _, target| {
                edges[target.trailing_zeros() as usize] |= mask & load.allowed;
            });
            let Some(path) = Path::find(load.crowded, load.used, &edges) else { break };
            let mut moves = [0u32; 32];
            let mut dest = path.end;
            while load.crowded & (1 << dest) == 0 {
                let cpu = path.parent[dest] as usize;
                moves[cpu] = 1 << dest;
                dest = cpu;
            }
            // Each source occurs once on a simple path. Moving any one
            // matching thread preserves coverage of the intermediate CPUs.
            scan(&mut |mask, previous, policy, target| {
                let i = target.trailing_zeros() as usize;
                let mut dest = moves[i];
                if mask & dest == 0 { return; }
                moves[i] = 0;
                if dest & load.used == 0 {
                    // The last thread can fill any of its idle CPUs. Use
                    // the original topology and locality tie-break here.
                    let idle = mask & load.allowed & !load.used;
                    let cpu = self.select(load, idle, previous, policy);
                    dest = 1 << cpu;
                    let (core, package) = self.masks(cpu);
                    load.cores |= core;
                    load.packages |= package;
                    load.used |= dest;
                }
                load.depth[i] -= 1;
                if load.depth[i] == 1 { load.crowded &= !*target; }
                load.depth[dest.trailing_zeros() as usize] += 1;
                *target = dest;
            });
            debug_assert_eq!(moves, [0; 32]);
        }
    }
}

struct Path {
    parent: [u8; 32],
    end: usize,
}

impl Path {
    /// Multi-source breadth-first search, bounded by the CPU count even
    /// with thousands of runnable threads. Each success fills one more CPU.
    fn find(roots: u32, used: u32, edges: &[u32; 32]) -> Option<Self> {
        let mut parent = [0u8; 32];
        let mut wave = roots;
        let mut seen = wave;
        while wave != 0 {
            let mut next = 0;
            while wave != 0 {
                let cpu = wave.trailing_zeros() as usize;
                wave &= wave - 1;
                let mut new = edges[cpu] & !seen;
                seen |= new;
                next |= new;
                while new != 0 {
                    parent[new.trailing_zeros() as usize] = cpu as u8;
                    new &= new - 1;
                }
            }
            let idle = next & !used;
            if idle != 0 {
                return Some(Self { parent, end: idle.trailing_zeros() as usize });
            }
            wave = next;
        }
        None
    }
}

/// One service per available CPU. Unlike a thread queue, an admitted
/// service must run this turn. Resolve conflicts before lending any root.
pub(crate) struct Wave {
    free: u32,
    eligible: u32,
    // Both directions use compact indices. Only occupied CPUs have edges.
    owner: [u8; 32],
    choices: [u32; 32],
    target: [u8; 32],
}

impl Wave {
    pub(crate) fn new(available: u32) -> Self {
        Self { free: available, eligible: available, owner: [0; 32],
               choices: [0; 32], target: [32; 32] }
    }

    pub(crate) fn free(&self) -> u32 { self.free }

    /// Include occupied CPUs whose planned owners can still move. An
    /// election must never advance its tie breaker for an impossible loan.
    pub(crate) fn eligible(&self) -> u32 { self.eligible }

    pub(crate) fn cpu(&self, slot: usize) -> Option<usize> {
        let cpu = self.target[slot];
        (cpu < 32).then_some(cpu as usize)
    }

    fn assign(&mut self, slot: usize, cpu: usize, mask: u32) {
        self.owner[cpu] = slot as u8;
        self.choices[cpu] = mask;
        self.target[slot] = cpu as u8;
    }

    // Work back from idle CPUs. A saturated set stays saturated as more
    // actors arrive, so its members never need to be reconsidered.
    fn refresh(&mut self) {
        let mut pending = self.eligible & !self.free;
        self.eligible = self.free;
        while pending != 0 && self.eligible != 0 {
            let before = pending;
            let mut scan = pending;
            while scan != 0 {
                let i = scan.trailing_zeros() as usize;
                scan &= scan - 1;
                if self.choices[i] & self.eligible != 0 {
                    self.eligible |= 1 << i;
                    pending &= !(1 << i);
                }
            }
            if pending == before { break; }
        }
    }

    /// Add in election order. Only the service filling a previously idle
    /// CPU needs a new locality decision. Earlier winners keep their turns.
    pub(crate) fn admit(&mut self, slot: usize, allowed: u32,
                        choose: impl FnOnce(usize, u32) -> usize) -> bool {
        let mask = allowed & self.eligible;
        if mask == 0 || self.free == 0 { return false; }
        assert!(self.cpu(slot).is_none());
        let mut dest;
        if mask & self.free != 0 {
            dest = choose(slot, mask & self.free);
            assert_ne!(mask & self.free & (1 << dest), 0);
            self.free &= !(1 << dest);
        } else {
            let path = Path::find(mask, !self.free, &self.choices).expect("reachable idle CPU");
            let mut from = path.parent[path.end] as usize;
            let idle = self.choices[from] & self.free;
            dest = choose(self.owner[from] as usize, idle);
            assert_ne!(idle & (1 << dest), 0);
            self.free &= !(1 << dest);
            loop {
                self.assign(self.owner[from] as usize, dest, self.choices[from]);
                dest = from;
                if mask & (1 << dest) != 0 { break; }
                from = path.parent[dest] as usize;
            }
        }
        self.assign(slot, dest, mask);
        self.refresh();
        true
    }
}

/// One owner under a local interrupt mask. Slot indices are not public IDs.
pub(crate) struct Queue<const N: usize> {
    tasks: [Entity; N],
    active: u32,
    floor: u64,
    running: bool,
    since: Option<u64>,
    elapsed: u64,
}

impl<const N: usize> Queue<N> {
    pub(crate) const fn new() -> Self {
        assert!(N > 0 && N <= 32);
        Self { tasks: [Entity::NEW; N], active: 0, floor: 0, running: true,
               since: None, elapsed: 0 }
    }

    /// Retire the previous identity before a slot is reused.
    pub(crate) fn reset(&mut self, slot: usize) {
        self.active &= !(1 << slot);
        self.tasks[slot] = Entity::NEW;
    }

    /// Return the old weight on success. A zero-share class is never valid.
    pub(crate) fn weight(&mut self, slot: usize, weight: u32) -> Option<u32> {
        self.tasks[slot].set_weight(weight)
    }

    pub(crate) fn slices(&self, slot: usize) -> u64 { self.tasks[slot].slices }

    pub(crate) fn resume(&mut self, now: u64) {
        self.since = Some(now);
    }

    pub(crate) fn pause(&mut self, now: u64) {
        if let Some(start) = self.since.take() {
            self.elapsed = self.elapsed.saturating_add(now.saturating_sub(start));
        }
    }

    /// Only subtract samples from the same clock. A short yield has a
    /// nonzero cost, while a VM deschedule or long pinned section cannot
    /// leave more than four nominal requests of debt. Exclude broker waits.
    pub(crate) fn pick_at(&mut self, current: usize, runnable: u32, now: u64) -> Option<usize> {
        self.pause(now);
        let cost = (core::mem::take(&mut self.elapsed) >> 12).clamp(1, REQUEST * 4);
        if runnable != 0 { self.resume(now); }
        self.select(current, runnable, cost)
    }

    pub(crate) fn pick(&mut self, current: usize, runnable: u32) -> Option<usize> {
        self.select(current, runnable, REQUEST)
    }

    /// Charge the outgoing request. An entity is eligible when its virtual
    /// service is no greater than the weighted mean of runnable service.
    /// Earliest virtual deadline wins; ties rotate away from the caller.
    fn select(&mut self, current: usize, runnable: u32, cost: u64) -> Option<usize> {
        // The last thread can block the whole group. Polling its deadline
        // after HLT is not another dispatch and must not accrue service debt.
        if self.running {
            self.tasks[current].charge(cost);
        }
        self.running = runnable != 0;
        let mut total = 0u64;
        let mut weight = 0u64;
        let mut minimum = u64::MAX;
        let mut mask = runnable;
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            let t = &mut self.tasks[i];
            // A sleeper may retain debt, but cannot accumulate unlimited
            // credit while absent and then starve continuously ready peers.
            if self.active & (1 << i) == 0 { t.service = t.service.max(self.floor); }
            minimum = minimum.min(t.service);
            total += t.service * t.weight as u64;
            weight += t.weight as u64;
        }
        self.active = runnable;
        if weight == 0 { return None; }
        self.floor = minimum;
        let mut best = None;
        let mut deadline = u64::MAX;
        // Rotate only the ready set. A two-thread group need not inspect
        // thirty empty slots at every voluntary handoff.
        let start = (current + 1) as u32;
        let mut candidates = runnable.rotate_right(start);
        while candidates != 0 {
            let i = ((candidates.trailing_zeros() + start) & 31) as usize;
            candidates &= candidates - 1;
            let t = self.tasks[i];
            // Compare against the mean without division. Normalization
            // below and the 32 * 4096 weight bound keep this within u64.
            if t.service * weight > total { continue; }
            let end = t.service + t.deadline_step;
            if end < deadline {
                best = Some(i);
                deadline = end;
            }
        }
        // Keep weighted sums bounded even for a machine with years of uptime.
        if minimum >= 1 << 36 {
            for t in &mut self.tasks { t.service = t.service.saturating_sub(minimum); }
            self.floor = 0;
        }
        best
    }
}
