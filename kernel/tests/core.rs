//! Host tests exercise the production algorithms, not the privileged entries.
#[path = "../src/sync.rs"]
mod sync;
#[path = "../src/scheduler.rs"]
mod scheduler;
#[path = "../src/paging/buddy.rs"]
mod buddy;
#[path = "../src/paging/pool.rs"]
mod pool;
#[path = "../src/memory.rs"]
mod memory;
#[path = "../src/allocator/slab.rs"]
mod slab;
#[path = "../src/pci/dmar.rs"]
mod dmar;
#[path = "../src/acpi/inventory.rs"]
mod inventory;
#[path = "../src/wait.rs"]
mod wait;

#[test]
fn fifo_waiters_isolate_keys_and_retire_timed_out_slots() {
    let mut list = wait::Waiters::<32>::new();
    for i in (0..32).rev() { list.park(i, 1 + (i % 2) as u64); }
    list.remove(31);
    list.park(31, 2);
    assert_eq!(list.wake(2, 0), 0);
    assert_eq!(list.wake(2, 2), 1 << 29 | 1 << 27);
    assert_eq!(list.wake(1, usize::MAX), 0x5555_5555);
    list.park(1, 3);
    assert_eq!(list.wake(2, 14), 0x82aa_aaa8);
    assert_eq!(list.wake(3, 1), 2);
    assert_eq!(list.wake(2, 1), 0);
}

#[test]
fn firmware_inventory_honors_strings_unknowns_and_capacity_multiplier() {
    let mut data = vec![0; 22];
    data[..2].copy_from_slice(&[22,22]);
    data[10..12].copy_from_slice(&8500u16.to_le_bytes());
    data[21] = 5;
    data.extend_from_slice(b"model\0\0");
    let mut probe = [0; 22];
    probe[..2].copy_from_slice(&[28,22]);
    probe[21] = 128;
    data.extend_from_slice(&probe);
    data.extend_from_slice(&[0,0,127,4,0,0,0,0]);
    let v = inventory::parse(&data).unwrap();
    assert_eq!((v.batteries, v.design_mwh, v.probes, v.nominal_deci_c), (1, Some(42500), 1, None));
    for n in 0..data.len() { assert!(inventory::parse(&data[..n]).is_none()); }
}

#[test]
fn dmar_requires_one_complete_include_all_unit() {
    let mut t = [0u8; 72];
    t[50] = 24;
    t[52] = 1;
    t[56..64].copy_from_slice(&0xfed90000u64.to_le_bytes());
    t[64..66].copy_from_slice(&[3, 8]);
    assert_eq!(dmar::unit(&t).unwrap().base, 0xfed90000);
    for n in 0..t.len() { assert_eq!(dmar::unit(&t[..n]), None); }
    for (offset, bad) in [(50,16), (52,0), (54,1), (56,1), (64,1), (65,0), (65,10)] {
        let mut row = t;
        row[offset] = bad;
        assert_eq!(dmar::unit(&row), None);
    }
    t[52] = 0;
    t[64] = 1;
    t[70] = 31;
    t[71] = 7;
    let u = dmar::unit(&t).unwrap();
    assert!(u.covers(0, 31, 7));
    assert!(!u.covers(0, 31, 6) && !u.covers(1, 31, 7));
}

#[test]
fn slab_holes_alignment_and_return_to_heap() {
    use std::alloc::Layout;
    let mut arena = vec![0u8; 1024 * 1024];
    let mut pool = slab::Pool::new();
    unsafe {
        pool.heap.init(arena.as_mut_ptr(), arena.len());
        let mut live = Vec::new();
        for i in 0..1800 {
            let layout = Layout::from_size_align(1 + i % 263, 1 << (i % 10)).unwrap();
            let p = pool.alloc(layout);
            assert!(!p.is_null() && (p as usize).is_multiple_of(layout.align()));
            p.write_bytes(i as u8, layout.size());
            live.push((p, layout, i as u8));
        }
        for (p, layout, byte) in live.into_iter().rev() {
            assert!(std::slice::from_raw_parts(p, layout.size()).iter().all(|&b| b == byte));
            pool.free(p, layout);
        }
        assert_eq!(pool.heap.used(), 0);
    }
}

#[test]
fn disjoint_dma_zones_split_exhaust_and_coalesce() {
    let mut zones = [const { buddy::Zone::EMPTY }; 4];
    let mut b = buddy::Buddy::new(&mut zones);
    b.add(12, 17);
    b.add(24, 27);
    b.add(25, 30); // invalid overlap
    b.add(1 << 20, (1 << 20) + 1024);
    assert_eq!(b.available(), 1032);
    let low = (0..8).map(|_| b.take(0, 1 << 20).unwrap()).collect::<Vec<_>>();
    assert_eq!(low.iter().map(|p| p.1).collect::<Vec<_>>(), [12,13,14,15,16,24,25,26]);
    assert!(b.take(0, 1 << 20).is_none());
    let high = b.take(9, usize::MAX).unwrap();
    assert!(b.take(10, usize::MAX).is_none());
    let other = b.take(9, usize::MAX).unwrap();
    assert!(b.take(0, usize::MAX).is_none());
    b.release(high, 9);
    b.release(other, 9);
    for p in low.into_iter().rev() { b.release(p, 0); }
    assert_eq!(b.take(10, usize::MAX).unwrap().1, 1 << 20);
    assert_eq!(b.take(2, usize::MAX).unwrap().1, 12);
    assert_eq!(b.available(), 4);
}

#[test]
fn bank_fallback_preserves_dma_ceiling_references_and_coalescence() {
    let mut zones = [const { buddy::Zone::EMPTY }; 5];
    let pool = pool::Pool::<3>::new();
    let high = 1 << 20;
    pool.populate(&mut zones, |add| {
        add(12, 14);
        add(16, 17);
        add(high, high + 3072);
        add(high + 17, high + 30); // invalid overlap
    });
    assert_eq!(pool.capacity(), 5);
    assert_eq!(pool.available(), 3075);
    let mut low = pool.take(2, 0, 13, 0).unwrap();
    assert_eq!(low.page, 12);
    assert!(pool.take(1, 0, 13, 0).is_none());
    let shared: Vec<_> = (1..255).map(|_| pool.share(&low).unwrap()).collect();
    assert!(pool.share(&low).is_none() && !pool.exclusive(&mut low));
    std::thread::scope(|s| {
        let pool = &pool;
        for batch in shared.chunks(64) {
            s.spawn(move || for t in batch { pool.release(t); });
        }
    });
    assert!(pool.exclusive(&mut low));
    pool.release(&low);
    assert!(pool.take(0, 10, high, 0).is_none());
    let a = pool.take(2, 10, usize::MAX, 0).unwrap();
    assert_eq!(a.page, high + 2048);
    let b = pool.take(2, 10, usize::MAX, 0).unwrap();
    let c = pool.take(2, 10, usize::MAX, 0).unwrap();
    assert!(pool.take(2, 10, usize::MAX, 0).is_none());
    assert_eq!(pool.available(), 3);
    for token in [a, b, c] { pool.release(&token); }
    let split = pool.take(2, 0, usize::MAX, 0).unwrap();
    assert_eq!(split.page, high + 2048);
    pool.release(&split);
    let whole = pool.take(2, 10, usize::MAX, 0).unwrap();
    assert_eq!(whole.page, high + 2048);
    pool.release(&whole);
    assert_eq!(pool.available(), 3075);
}

#[test]
fn simultaneous_extent_claims_keep_one_global_reserve() {
    let mut zones = [const { buddy::Zone::EMPTY }; 8];
    let pool = pool::Pool::<8>::new();
    pool.populate(&mut zones, |add| add(1024, 9216));
    let barrier = std::sync::Barrier::new(8);
    let mut runs = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..8).map(|i| {
            let (pool, barrier) = (&pool, &barrier);
            s.spawn(move || {
                barrier.wait();
                std::iter::from_fn(|| pool.take(i, 4, usize::MAX, 1024)).collect::<Vec<_>>()
            })
        }).collect();
        jobs.into_iter().flat_map(|job| job.join().unwrap()).collect::<Vec<_>>()
    });
    runs.sort_unstable_by_key(|r| r.page);
    assert_eq!(runs.len(), 448);
    assert!(runs.iter().all(|r| r.page % 16 == 0 && (1024..9216).contains(&r.page)));
    assert!(runs.windows(2).all(|pair| pair[0].page + 16 <= pair[1].page));
    assert_eq!(pool.available(), 1024);
    let other = pool.take(3, 0, usize::MAX, 0).unwrap();
    assert!(runs.iter().all(|r| !(r.page..r.page + 16).contains(&other.page)));
    pool.release(&other);
    for t in runs { pool.release(&t); }
    assert_eq!(pool.available(), 8192);
}

#[test]
fn metadata_is_excluded_across_sparse_high_memory() {
    let high = 1usize << 23;
    let mut layout = memory::Layout::default();
    layout.include(1023, 1026, buddy::WIDTH);
    layout.include(high, high + (2 << 20), buddy::WIDTH);
    let (meta, n) = layout.reserve(size_of::<buddy::Zone>(), 16384).unwrap();
    assert_eq!((meta.start, n), (high, 2050));
    let mut zones = Vec::new();
    zones.resize_with(n, || buddy::Zone::EMPTY);
    let mut b = buddy::Buddy::new(&mut zones);
    b.add(1023, 1026);
    b.add(meta.end, high + (2 << 20));
    assert_eq!(b.available() + meta.len(), layout.pages);
    assert_eq!(b.capacity(), n);
    let low = b.take(0, 1024).unwrap();
    *b.refs(low.0, low.1) = 1;
    assert!(b.take(0, 1024).is_none());
    let first = b.take(4, usize::MAX).unwrap();
    assert!(first.1 >= meta.end);
    let mut runs = Vec::new();
    while let Some(p) = b.take(10, usize::MAX) { runs.push(p); }
    assert!(runs.len() > 2000);
    for p in runs { b.release(p, 10); }
    b.release(first, 4);
    assert_eq!(*b.refs(low.0, low.1), 1);
    b.release(low, 0);
    assert_eq!(b.available() + meta.len(), layout.pages);
    assert_eq!(b.take(0, 1024), Some(low));
}

mod cpu {
    pub struct Pin;
    impl Pin { pub fn new() -> Self { Self } }
}

mod interrupt {
    pub fn without_interrupts<R>(op: impl FnOnce() -> R) -> R {
        op()
    }
}

#[test]
fn contended_ticket_lock_preserves_updates_and_nonblocking_semantics() {
    let lock = sync::SpinLock::new(0);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..2048 {
                    let mut n = lock.lock();
                    assert!(lock.try_lock().is_none());
                    *n += 1;
                }
            });
        }
    });
    assert_eq!(*lock.try_lock().unwrap(), 16384);
    lock.with_irqs_masked(|n| assert_eq!(*n, 16384));
}

#[test]
fn variable_runtime_shares_exclude_broker_pauses() {
    let mut q = scheduler::Queue::<2>::new();
    let mut now = 0;
    let mut charged = [0u64; 2];
    let mut current = 0;
    q.resume(now);
    q.weight(1, 2048).unwrap();
    for _ in 0..30000 {
        let duration = if current == 0 { 1 << 18 } else { 1 << 22 };
        charged[current] += duration;
        now += duration;
        if current == 0 {
            q.pause(now);
            now += 1 << 31;
            q.resume(now);
        }
        current = q.pick_at(current, 3, now).unwrap();
    }
    assert!(charged[1].abs_diff(2 * charged[0]) <= 1 << 23, "{charged:?}");
    assert!(q.slices(0) > q.slices(1) * 7);
}

#[test]
fn idle_rechecks_do_not_penalize_the_last_sleeper() {
    let mut q = scheduler::Queue::<32>::new();
    for _ in 0..500 { assert_eq!(q.pick(31, 0), None); }
    assert_eq!(q.slices(31), 1);
    let mut current = 31;
    for _ in 0..100 { current = q.pick(current, 0x80000001).unwrap(); }
    assert!(q.slices(0).abs_diff(q.slices(31)) <= 1);
}

#[test]
fn weighted_service_and_sleeper_lag_are_bounded() {
    let mut q = scheduler::Queue::<3>::new();
    assert_eq!(q.weight(1, 2048), Some(1024));
    assert_eq!(q.weight(2, 0), None);
    let mut current = 0;
    for _ in 0..30000 { current = q.pick(current, 3).unwrap(); }
    assert!(q.slices(0).abs_diff(10000) < 3);
    assert!(q.slices(1).abs_diff(20000) < 3);
    for _ in 0..400 { current = q.pick(current, 7).unwrap(); }
    assert!(q.slices(2).abs_diff(100) < 4);
    q.reset(2);
    assert_eq!(q.slices(2), 0);
    assert_eq!(q.pick(current, 0), None);
    assert_eq!(q.pick(current, 4), Some(2));
}
