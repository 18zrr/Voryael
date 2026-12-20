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
}
static QUEUES: [Mailbox; LIMIT] = [const { Mailbox {
    queued: AtomicPtr::new(ptr::null_mut()),
    completed: AtomicU64::new(0),
} }; LIMIT];

// Each remote payload is exclusively borrowed from publication to completion.
// The producer cannot unwind (panic=abort); timeouts must be fatal as well.
struct Request<'a, T> {
    actor: &'a mut T,
    run: fn(&mut T) -> u64,
    result: Option<u64>,
}

unsafe fn invoke<T: Send>(raw: *mut ()) {
    let req = &mut *raw.cast::<Request<'_, T>>();
    req.result = Some((req.run)(req.actor));
}

pub(super) fn take() -> bool {
    let queue = &QUEUES[crate::cpu::slot()];
    let p = queue.queued.load(Acquire);
    if p.is_null() { return false; }
    // Both worker lanes are done and the local timer is masked. A pending
    // wake or flush never enters another worker while this request is live.
    unsafe { ((*p).call)((*p).payload) };
    log::trace::count(log::trace::Counter::Remote);
    queue.completed.fetch_add(1, Relaxed);
    queue.queued.store(ptr::null_mut(), Release);
    true
}

static PEAK: AtomicUsize = AtomicUsize::new(0);
pub(crate) fn peak() -> usize { PEAK.load(Relaxed) }

/// Run each supplied actor exactly once. A wave uses distinct online CPUs;
/// conflicts wait for the next wave. The ordered results are safe to hand
/// to the broker only after all APs have retired their address spaces.
#[cfg(feature = "native-run")]
pub(crate) fn scoped<T: Send, const N: usize>(
    actors: [Option<&mut T>; N], affinity: fn(&T) -> u32, run: fn(&mut T) -> u64,
) -> ([Option<u64>; N], u32) {
    const { assert!(N <= 4); }
    assert!(crate::cpu::slot() == 0 && interrupt::interrupts_enabled());
    let _submitter = crate::cpu::Pin::new();
    let online = online_mask();
    if online == 1 {
        let mut used = 0;
        let results = actors.map(|actor| actor.map(|a| {
            assert_ne!(affinity(a) & 1, 0);
            used = 1;
            run(a)
        }));
        PEAK.fetch_max(used as usize, Relaxed);
        return (results, used);
    }
    let mut requests = actors.map(|item| item.map(|actor| Request { actor, run, result: None }));
    let mut placements = 0;
    loop {
        let mut jobs = [const { Job { call: invoke::<T>, payload: ptr::null_mut() } }; N];
        let mut used = 0u32;
        let mut local = None;
        // Keep disjoint element borrows until publication. Never reborrow the
        // entire array, including for completion inspection, while an AP runs.
        for (request, job) in requests.iter_mut().zip(&mut jobs) {
            let Some(req) = request else { continue };
            if req.result.is_some() { continue; }
            let allowed = affinity(req.actor) & online;
            assert_ne!(allowed, 0);
            let free = allowed & !used;
            if free & 1 != 0 {
                local = Some(req);
                used |= 1;
            } else if free != 0 {
                let mut candidates = free;
                let mut i = candidates.trailing_zeros() as usize;
                let mut least = QUEUES[i].completed.load(Relaxed);
                while least != 0 {
                    candidates &= candidates - 1;
                    if candidates == 0 { break; }
                    let next = candidates.trailing_zeros() as usize;
                    let load = QUEUES[next].completed.load(Relaxed);
                    if load < least { i = next; least = load; }
                }
                used |= 1 << i;
                job.payload = ptr::from_mut(req).cast();
                assert!(QUEUES[i].queued.compare_exchange(ptr::null_mut(), job, Release, Relaxed).is_ok());
                send(CPUS[i].id.load(Relaxed), WAKE);
            }
        }
        if used == 0 { break; }
        if let Some(req) = local { req.result = Some(run(req.actor)); }
        let mut remote = used & !1;
        while remote != 0 {
            let i = remote.trailing_zeros() as usize;
            remote &= remote - 1;
            if !wait(|| QUEUES[i].queued.load(Acquire).is_null()) {
                panic!("remote dispatch timeout");
            }
        }
        PEAK.fetch_max(used.count_ones() as usize, Relaxed);
        placements |= used;
    }
    (requests.map(|r| r.map(|request| request.result.unwrap())), placements)
}

/// Arm a bounded one-shot quantum for a CPL3 actor on an AP. The BSP uses
/// PIT instead. Mask before dropping the AP's private capture pointer.
pub(crate) fn quantum(armed: bool) {
    if crate::cpu::slot() == 0 { return; }
    if armed {
        write(0x320, TIMER);
        write(0x380, 250_000);
    } else {
        write(0x320, 1 << 16 | TIMER);
        write(0x380, 0);
    }
}
