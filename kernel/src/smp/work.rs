//! One bounded handoff per CPU. Only the BSP submits; it joins every borrow
//! before returning to a broker. The AP consumes it with both lanes quiescent.
use super::*;
use core::sync::atomic::AtomicPtr;

struct Job {
    call: unsafe fn(*mut ()),
    payload: *mut (),
}

#[repr(align(64))]
struct Mailbox {
    queued: AtomicPtr<Job>,
    completed: AtomicU64,
    polling: AtomicBool,
    waiting: AtomicBool,
    direct: AtomicU64,
    halts: AtomicU64,
    notifications: AtomicU64,
}
static QUEUES: [Mailbox; LIMIT] = [const { Mailbox {
    queued: AtomicPtr::new(ptr::null_mut()),
    completed: AtomicU64::new(0),
    polling: AtomicBool::new(false),
    waiting: AtomicBool::new(false),
    direct: AtomicU64::new(0),
    halts: AtomicU64::new(0),
    notifications: AtomicU64::new(0),
} }; LIMIT];

pub(super) fn handoffs() -> (u64, u64) {
    QUEUES.iter().fold((0, 0), |(total, direct), queue| {
        (total + queue.completed.load(Relaxed), direct + queue.direct.load(Relaxed))
    })
}

pub(crate) fn join_counts() -> (u64, u64) {
    QUEUES.iter().fold((0, 0), |(halts, ipis), q| {
        (halts + q.halts.load(Relaxed), ipis + q.notifications.load(Relaxed))
    })
}

// Each counter has a single writer, even across a task switch: the AP
// writes completions and notifications, the pinned BSP writes the rest.
fn increment(counter: &AtomicU64) {
    counter.store(counter.load(Relaxed).wrapping_add(1), Relaxed);
}

// Each remote payload is exclusively borrowed from publication to completion.
// The producer cannot unwind (panic=abort); timeouts must be fatal as well.
struct Request<'a, T> {
    actor: &'a mut T,
    run: fn(&mut T) -> u64,
    allowed: u32,
    previous: usize,
    result: Option<u64>,
}

unsafe fn invoke<T: Send>(raw: *mut ()) {
    let req = &mut *raw.cast::<Request<'_, T>>();
    req.result = Some((req.run)(req.actor));
}

pub(super) fn take() -> bool {
    let queue = &QUEUES[crate::cpu::slot()];
    // Paired with the publisher's SeqCst exchange/check below. Once we
    // withdraw polling, either this load sees the new loan, or its sender
    // observes polling=false and sends an IPI before the next STI; HLT.
    let p = queue.queued.load(SeqCst);
    if p.is_null() { return false; }
    // Both worker lanes are done and the local timer is stopped. A pending
    // wake or flush never enters another worker while this request is live.
    unsafe { ((*p).call)((*p).payload) };
    log::trace::count(log::trace::Counter::Remote);
    increment(&queue.completed);
    queue.polling.store(true, Relaxed);
    // Nothing below this exchange may access the job or its payload.
    // The BSP publishes waiting before its final queued check. Either it
    // observes completion or this AP sees the request for a wakeup.
    let parked = queue.waiting.load(Relaxed);
    queue.queued.swap(ptr::null_mut(), SeqCst);
    if parked || queue.waiting.load(SeqCst) {
        increment(&queue.notifications);
        wake(1);
    }
    // Many short user slices return to this AP immediately after the
    // broker drains a queue. Only spin after completing real work, for
    // a bounded interval. No borrowed request survives the release above.
    for _ in 0..64 {
        if !queue.queued.load(Relaxed).is_null() { break; }
        spin_loop();
    }
    queue.polling.store(false, SeqCst);
    true
}

/// Short handoffs generally finish before the BSP leaves this spin.
/// For a longer slice, wait on the completing AP's IPI. The regular PIT
/// continues to enforce the same 300-tick deadline throughout the join.
fn join_remote(queue: &Mailbox) {
    let start = timer::ticks();
    for _ in 0..128 {
        if queue.queued.load(Acquire).is_null() { return; }
        spin_loop();
    }
    queue.waiting.store(true, SeqCst);
    loop {
        interrupt::disable_interrupts();
        if queue.queued.load(SeqCst).is_null() {
            queue.waiting.store(false, SeqCst);
            interrupt::enable_interrupts();
            return;
        }
        if timer::ticks().wrapping_sub(start) > 300 {
            panic!("remote dispatch timeout");
        }
        queue.halts.store(queue.halts.load(Relaxed).wrapping_add(1), Release);
        // STI; HLT is indivisible with respect to the completion IPI.
        // A late IPI from an earlier loan is harmless: recheck the slot.
        idle::halt(idle::Reason::Wait);
    }
}

/// Boot-only test. Force each AP to finish immediately after the final
/// readiness check, then join a second wave before sampling the IPI count.
pub(crate) fn exercise_joins() {
    let remote = online_mask() & !1;
    if remote == 0 { return; }
    let mut visits = [0u64; LIMIT];
    let (halts, sent) = join_counts();
    for i in 1..LIMIT {
        if remote & (1 << i) == 0 { continue; }
        let queue = &QUEUES[i];
        let before = queue.halts.load(Relaxed);
        on_cpus(&mut visits, 1 << i, |counter| {
            assert_eq!(crate::cpu::slot(), i);
            assert!(wait(|| queue.halts.load(Acquire) != before));
            *counter = 1;
        });
    }
    on_cpus(&mut visits, remote, |counter| {
        assert_eq!(*counter, 1);
        *counter += 1;
    });
    let (after, ipis) = join_counts();
    let aps = u64::from(remote.count_ones());
    assert!(after - halts >= aps && ipis - sent >= aps);
    assert_eq!(visits.iter().sum::<u64>(), aps * 2);
    log::record(format_args!("[smp] parked joins: APs={aps} halts={} notifications={}\n",
        after - halts, ipis - sent), false);
    if remote & 6 == 6 {
        // The first actor would take CPU 0, stranding CPU 1. Both of
        // the others need 0 or 2. Verify actual execution and copyback.
        let mut actors = [3u32, 5, 5];
        let (results, used) = scoped(actors.each_mut().map(Some), |mask| (*mask, 0), |mask| {
            let cpu = crate::cpu::slot();
            assert_ne!(*mask & (1 << cpu), 0);
            *mask = 1 << cpu;
            cpu as u64
        });
        assert_eq!(used, 7);
        assert_eq!(actors, results.map(|cpu| 1u32 << cpu.unwrap()));
        assert_eq!(results[0], Some(1));
        assert!(matches!(results[1..], [Some(0), Some(2)] | [Some(2), Some(0)]));
        log::record(format_args!("[smp] overlapping service masks: CPUs=0,1,2\n"), false);
    }
}

static PEAK: AtomicUsize = AtomicUsize::new(0);
pub(crate) fn peak() -> usize { PEAK.load(Relaxed) }

/// # Safety
/// The pinned BSP must keep the job and its exclusive payload alive and
/// untouched until `join_wave` acquires this CPU's completion.
unsafe fn publish(cpu: usize, job: &mut Job) {
    let queue = &QUEUES[cpu];
    assert!(queue.queued.compare_exchange(ptr::null_mut(), job, SeqCst, Relaxed).is_ok());
    if queue.polling.load(SeqCst) {
        increment(&queue.direct);
    } else {
        send(CPUS[cpu].id.load(Relaxed), WAKE);
    }
}

fn join_wave(used: u32) {
    let mut remote = used & !1;
    while remote != 0 {
        let i = remote.trailing_zeros() as usize;
        remote &= remote - 1;
        join_remote(&QUEUES[i]);
    }
    PEAK.fetch_max(used.count_ones() as usize, Relaxed);
}

/// Execute independent CPU-local queues on their owning processors. The
/// caller has already elected a lane per CPU. Publish that placement
/// directly, without building a second set of candidates or result slots.
pub(crate) fn on_cpus<T: Send, F: Fn(&mut T) + Sync>(lanes: &mut [T], mask: u32, op: F) {
    assert!(mask != 0 && mask & !online_mask() == 0);
    assert_eq!(crate::cpu::slot(), 0);
    assert!((u32::BITS - mask.leading_zeros()) as usize <= lanes.len());
    let _pin = crate::cpu::Pin::new();
    if mask == 1 { op(&mut lanes[0]); return; }
    assert!(interrupt::interrupts_enabled());
    struct Lane<'a, T, F>(&'a mut T, &'a F);
    unsafe fn apply<T: Send, F: Fn(&mut T) + Sync>(raw: *mut ()) {
        let lane = &mut *raw.cast::<Lane<'_, T, F>>();
        (lane.1)(lane.0);
    }
    let mut remaining = mask;
    while remaining != 0 {
        let used = remaining & available_mask();
        if used == 0 {
            crate::task::idle_until_event(|| remaining & available_mask() != 0);
            continue;
        }
        let mut loans = [const { core::mem::MaybeUninit::uninit() }; LIMIT];
        let mut jobs = [const { core::mem::MaybeUninit::uninit() }; LIMIT];
        let mut local = None;
        for (i, ((data, loan), job)) in lanes.iter_mut().zip(&mut loans).zip(&mut jobs).enumerate() {
            if used & (1 << i) == 0 { continue; }
            if i == 0 { local = Some(data); continue; }
            let payload = ptr::from_mut(loan.write(Lane(data, &op))).cast();
            let job = job.write(Job { call: apply::<T, F>, payload });
            // SAFETY: the three iterators yield disjoint elements. No
            // array is reborrowed until the whole wave has returned.
            unsafe { publish(i, job); }
        }
        if let Some(data) = local { op(data); }
        join_wave(used);
        remaining &= !used;
    }
}

/// Run each supplied actor exactly once. A wave uses distinct online CPUs;
/// conflicts wait for the next wave. The ordered results are safe to hand
/// to the broker only after all APs have retired their address spaces.
pub(crate) fn scoped<T: Send, const N: usize>(
    actors: [Option<&mut T>; N], placement: fn(&T) -> (u32, usize), run: fn(&mut T) -> u64,
) -> ([Option<u64>; N], u32) {
    const { assert!(N <= LIMIT); }
    assert!(crate::cpu::slot() == 0 && interrupt::interrupts_enabled());
    let _submitter = crate::cpu::Pin::new();
    let online = online_mask();
    if online == 1 {
        let mut used = 0;
        let results = actors.map(|actor| actor.map(|a| {
            assert_ne!(placement(a).0 & 1, 0);
            used = 1;
            run(a)
        }));
        PEAK.fetch_max(used as usize, Relaxed);
        return (results, used);
    }
    let mut requests = actors.map(|item| item.map(|actor| {
        let (mask, previous) = placement(actor);
        let allowed = mask & online;
        assert_ne!(allowed, 0);
        Request { actor, run, allowed, previous, result: None }
    }));
    let mut placements = 0;
    loop {
        let available = available_mask();
        let mut wave = crate::scheduler::Wave::new(available);
        let mut waiting = false;
        // Reserve hard pins first, including actors temporarily restricted
        // to one CPU by deferred work. Leave no pointers in the plan.
        for pinned in [true, false] {
            for (slot, request) in requests.iter().enumerate() {
                if wave.free() == 0 { break; }
                let Some(req) = request else { continue };
                if req.result.is_some() { continue; }
                let mask = req.allowed & available;
                if mask == 0 { waiting = true; continue; }
                if mask.is_power_of_two() != pinned { continue; }
                wave.admit(slot, mask, |owner, free| {
                    if free & 1 != 0 { return 0; }
                    let previous = requests[owner].as_ref().unwrap().previous;
                    crate::scheduler::remote(free, previous, |i| QUEUES[i].completed.load(Relaxed))
                });
            }
        }
        let used = available & !wave.free();
        if used == 0 {
            if !waiting { break; }
            // An actor pinned solely to the I/O CPU cannot be moved.
            // Its loan has not been published. Recheck under CLI to avoid
            // losing the completion IPI immediately before the halt.
            crate::task::idle_until_event(|| available_mask() != available);
            continue;
        }
        let mut jobs = [const { Job { call: invoke::<T>, payload: ptr::null_mut() } }; N];
        let mut local = None;
        // Keep disjoint element borrows until publication. Never reborrow the
        // entire array, including for completion inspection, while an AP runs.
        for (slot, (request, job)) in requests.iter_mut().zip(&mut jobs).enumerate() {
            let Some(i) = wave.cpu(slot) else { continue };
            let req = request.as_mut().unwrap();
            if i == 0 {
                local = Some(req);
            } else {
                job.payload = ptr::from_mut(req).cast();
                // SAFETY: only this job points to req. Both remain live
                // in their disjoint slots until join_wave below.
                unsafe { publish(i, job); }
            }
        }
        if let Some(req) = local { req.result = Some(run(req.actor)); }
        join_wave(used);
        placements |= used;
    }
    (requests.map(|r| r.map(|request| request.result.unwrap())), placements)
}

/// Arm a bounded one-shot quantum for a CPL3 actor on an AP. The BSP uses
/// PIT instead. Stop the one-shot before dropping the private capture
/// pointer. A late interrupt on kernel CR3 is acknowledged normally.
pub(crate) fn quantum(armed: bool) {
    if crate::cpu::slot() == 0 { return; }
    write(0x380, if armed { 250_000 } else { 0 });
}
