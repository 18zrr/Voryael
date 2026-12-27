//! Host tests exercise the production algorithms, not the privileged entries.
extern crate alloc;
#[path = "../src/bytes.rs"]
mod bytes;

#[test]
fn wake_op_signed_fields_shift_bounds_and_wrapping_arithmetic() {
    for (kind, expected) in [(0, 3), (1, 1), (2, u32::MAX), (3, !3), (4, !2)] {
        for (cmp, yes) in [true, false, false, true, false, true].into_iter().enumerate() {
            let op = (kind << 28) | ((cmp as u32) << 24) | (3 << 12) | 0xffe;
            assert_eq!(wait::wake_op(!1, op), Ok((expected, yes)));
        }
    }
    assert_eq!(wait::wake_op(0, 0x12ff_ffff), Ok((u32::MAX, false)));
    assert_eq!(wait::wake_op(1, 0xa401_f800), Ok((0x8000_0001, true)));
    assert_eq!(wait::wake_op(0, 0x8002_0000), Err(-22));
    assert_eq!(wait::wake_op(0, 0x80ff_f000), Err(-22));
    assert_eq!(wait::wake_op(0, 0x0600_0000), Err(-38));
    assert_eq!(wait::wake_op(0, 0x5000_0000), Err(-38));
}
#[path = "../src/wm/wallpaper.rs"]
mod wallpaper;
#[path = "../src/wm/surface.rs"]
mod surface;
#[path = "../src/wm/caret.rs"]
mod caret;
#[path = "../src/sync.rs"]
mod sync;
#[path = "../src/scheduler.rs"]
mod scheduler;
#[path = "../src/native/peers.rs"]
mod peers;
#[path = "../src/native/signal_frame.rs"]
mod signal_frame;

#[test]
fn handler_frames_preserve_red_zone_and_alternate_stack_bounds() {
    use signal_frame::Layout;
    for features in [0, 3, 7] {
        for info in [false, true] {
            for skew in 0..64 {
                let sp = 0x30000 + skew;
                let alt = 0x10000..0x14000 + skew;
                let outside = Layout::new(sp, Some(&alt), false, info, features).unwrap();
                let first = Layout::new(sp, Some(&alt), true, info, features).unwrap();
                let nested = Layout::new(first.sp, Some(&alt), true, info, features).unwrap();
                for (frame, top) in [(&outside, sp-128), (&first, alt.end), (&nested, first.sp-128)] {
                    assert_eq!(frame.sp % 16, 8);
                    assert!(frame.sp + frame.len as u64 <= top);
                    assert!(frame.len < 2048);
                }
                assert!(alt.contains(&nested.sp));
                assert!(Layout::new(alt.start + 129, Some(&alt), true, info, features).is_none());
                assert!(Layout::new(0, None, false, info, features).is_none());
            }
        }
    }
}

#[test]
fn signal_snapshot_never_exports_padding_or_inactive_components() {
    use signal_frame::{CONTEXT, INFO, Layout};
    for features in [0, 3, 7] {
        for present in 0..=7 {
            let layout = Layout::new(0x20000, None, false, true, features).unwrap();
            let mut out = vec![0x99; layout.len];
            let mut fx = [0xa5; 832];
            fx[3] = 7 << 3; // physical ST7 is the logical top
            fx[4] = 0x80;
            fx[512] = present;
            layout.context(&mut out, [0, 2, 0], [1; 23], 42, &fx);
            assert_eq!(out[..8], [0x99; 8]);
            assert_eq!(out[CONTEXT+296], 42);
            assert!(out[CONTEXT+304..INFO+128].iter().all(|&b| b == 0));
            let ptr = u64::from_le_bytes(out[CONTEXT+224..CONTEXT+232].try_into().unwrap());
            assert_eq!(ptr % 64, 0);
            let fp = &out[(ptr - layout.sp) as usize..];
            assert!(fp[5..24].iter().chain(&fp[42..160]).chain(&fp[416..464]).all(|&b| b == 0));
            assert_eq!(fp[32], if features == 0 || present & 1 != 0 { 0xa5 } else { 0 });
            assert_eq!(fp[160], if features == 0 || present & 2 != 0 { 0xa5 } else { 0 });
            if features == 7 {
                assert_eq!(fp[512], present);
                assert!(fp[513..576].iter().all(|&b| b == 0));
                assert_eq!(fp[576], if present & 4 != 0 { 0xa5 } else { 0 });
                assert_eq!(fp[832..], 0x4650_5845u32.to_le_bytes());
            } else {
                assert_eq!(fp.len(), 512);
                assert!(fp[464..].iter().all(|&b| b == 0));
            }
        }
    }
}

#[test]
fn expired_or_stopped_loans_retry_without_deferring_short_service() {
    for cpu in 0..32 {
        let sole = peers::Peers::new(1 << cpu, 41);
        assert!(sole.enter(cpu, 40));
        sole.leave(cpu);
        assert!(sole.joined());
        for late in [41, 42, u64::MAX] {
            let expired = peers::Peers::new(1 << cpu, 41);
            assert!(!expired.enter(cpu, late));
            assert!(!expired.joined());
        }
    }
    for until in [0, 5] {
        let loan = peers::Peers::new(u32::MAX, until);
        for cpu in 0..32 { assert!(loan.enter(cpu, 4)); }
        assert_eq!(loan.stop(), u32::MAX);
        assert_eq!(loan.stop(), 0);
        for cpu in 0..32 { loan.leave(cpu); }
        assert!(loan.joined());
        for cpu in 0..32 {
            assert_eq!(loan.enter(cpu, 4), until == 0);
            if until == 0 { loan.leave(cpu); }
        }
        assert_eq!(loan.joined(), until == 0);
    }
}

#[test]
fn every_racing_extended_admission_is_in_the_stop_mask() {
    use std::sync::{Barrier, atomic::{AtomicU32, Ordering::SeqCst}};
    let turns: Vec<_> = (0..4096).map(|_| peers::Peers::new(u32::MAX, 90)).collect();
    let barrier = Barrier::new(33);
    let admitted = AtomicU32::new(0);
    std::thread::scope(|scope| {
        for cpu in 0..32 {
            let (turns, barrier, admitted) = (&turns, &barrier, &admitted);
            scope.spawn(move || {
                for loan in turns {
                    barrier.wait();
                    let entered = loan.enter(cpu, 89);
                    if entered { admitted.fetch_or(1 << cpu, SeqCst); }
                    barrier.wait();
                    if entered { loan.leave(cpu); }
                }
            });
        }
        let mut mismatch = None;
        for loan in &turns {
            barrier.wait();
            let sent = loan.stop();
            barrier.wait();
            let mask = admitted.swap(0, SeqCst);
            if mask != sent { mismatch = Some((mask, sent)); }
        }
        // Never abandon a barrier with workers still blocked on it.
        assert_eq!(mismatch, None);
    });
    for loan in turns {
        assert!(loan.stopped());
        loan.joined();
    }
}
// The standalone harness imports the CPU algorithms without the IRQ,
// MSR and HLT bindings provided by the kernel's smp module.
macro_rules! local_hardware {
    ($($binding:item)*) => {};
}
#[path = "../src/smp/idle.rs"]
mod idle;
#[path = "../src/smp/topology.rs"]
mod topology;
#[path = "../src/smp/frequency.rs"]
mod frequency;
#[path = "../src/paging/buddy.rs"]
mod buddy;
#[path = "../src/paging/pool.rs"]
mod pool;
#[path = "../src/memory.rs"]
mod memory;
#[path = "../src/allocator/slab.rs"]
mod slab;
#[path = "../src/allocator/spans.rs"]
mod spans;
#[path = "../src/pci/dmar.rs"]
mod dmar;
#[path = "../src/pci/aperture.rs"]
mod aperture;
#[path = "../src/pci/slot.rs"]
mod slot;
#[path = "../src/pci/ivrs.rs"]
mod ivrs;
#[path = "../src/acpi/inventory.rs"]
mod inventory;
#[path = "../src/acpi/tables.rs"]
mod tables;
#[path = "../src/acpi/fixed.rs"]
mod fixed;
#[path = "../src/acpi/aml.rs"]
mod aml;
#[path = "../src/acpi/ec.rs"]
mod ec;
#[path = "../src/wait.rs"]
mod wait;
#[path = "../src/process_table.rs"]
mod process_table;
#[path = "../src/native/paging_key.rs"]
mod paging_key;
#[path = "../src/net/resolver.rs"]
mod resolver;
#[path = "../src/wifi/iwl/ownership.rs"]
mod ownership;
#[path = "../src/usb/schedule.rs"]
mod uhci_schedule;
#[path = "../src/usb/descriptors.rs"]
mod usb_descriptors;
#[path = "../src/block/route.rs"]
mod disk_route;
#[path = "../src/block/nvme_window.rs"]
mod nvme_window;
#[path = "../src/mouse/buttons.rs"]
mod buttons;

#[test]
fn nvme_refill_preserves_delayed_slot_and_deadline_across_cid_wrap() {
    use nvme_window::*;
    let mut serial = u16::MAX - 2;
    let mut q = Window::new(65540 * SECTORS + 11, 2);
    let slow = q.issue(&mut serial, u64::MAX - 3).unwrap();
    let mut next = SECTORS;
    while let Some(c) = q.issue(&mut serial, 1) {
        assert_eq!(c.first, next);
        assert_ne!(c.cid, slow.cid);
        assert_ne!(c.slot, slow.slot);
        assert!(q.issue(&mut serial, 1).is_none());
        assert_eq!(q.timeout(1, 200), Some(195));
        assert_eq!(q.retire(c.cid), Some(c));
        assert!(q.retire(c.cid).is_none());
        next = c.end;
    }
    assert_eq!(next, 65540 * SECTORS + 11);
    assert_eq!(q.timeout(196, 200), Some(0));
    assert_eq!(q.retire(slow.cid), Some(slow));
    assert_eq!(q.timeout(196, 200), None);
}

#[test]
fn nvme_indexed_reads_preflight_and_preserve_request_order() {
    use nvme_window::*;
    let lbas = [511, 1, 0, 511, 2, 1, 20, 77, 42, 4, 6];
    let n = lbas.len();
    assert!(Window::indexed(&lbas, n - 1, 2, 512).is_none());
    assert!(Window::indexed(&lbas, n + 1, 2, 512).is_none());
    assert!(Window::indexed(&[0, 1, 512], 3, 2, 512).is_none());
    assert!(Window::indexed(&[u32::MAX], 1, 2, 1 << 32).is_some());
    for width in [2, SLOTS] {
        let mut q = Window::indexed(&lbas, n, width, 512).unwrap();
        let mut cid = u16::MAX - 1;
        let mut out = [None; 11];
        let mut pending = Vec::new();
        while let Some(c) = q.issue(&mut cid, 100) {
            assert_eq!(c.end, c.first + 1);
            pending.push((c.cid, lbas[c.first]));
            if pending.len() == width || c.end == n {
                for (id, value) in pending.drain(..).rev() {
                    let done = q.retire(id).unwrap();
                    assert_eq!(out[done.first].replace(value), None);
                    assert!(q.retire(id).is_none());
                }
            }
        }
        assert_eq!(out, lbas.map(Some));
        assert_eq!(q.timeout(101, 200), None);
    }
}

#[test]
fn nvme_reverse_completions_cover_every_sector_once() {
    use nvme_window::*;
    let mut cid = 0;
    for len in 0..=523 {
        let mut q = Window::new(len, SLOTS);
        let mut covered = vec![false; len];
        let mut pending = Vec::new();
        loop {
            while let Some(c) = q.issue(&mut cid, 0) { pending.push(c); }
            let Some(c) = pending.pop() else { break };
            assert!(q.retire(cid.wrapping_add(1)).is_none());
            assert_eq!(q.retire(c.cid), Some(c));
            for sector in &mut covered[c.first..c.end] {
                assert!(!*sector);
                *sector = true;
            }
        }
        assert!(covered.iter().all(|&v| v));
    }
}

#[test]
fn guarded_heap_reservations_wait_for_every_translation() {
    let mut spans = spans::Spans::<12>::new();
    assert_eq!(spans.reserve(0, 1), None);
    assert_eq!(spans.reserve(513, 1), Some((1, false)));
    assert_eq!(spans.reserve(1024, 4), Some((4, false)));
    assert_eq!(spans.reserve(4 * 512, 1), Some((7, false)));
    assert_eq!(spans.retire(4), 1024);
    assert_eq!(spans.reserve(1023, 1), None);
    assert_eq!(spans.reserve(1024, 8), None);
    assert_eq!(spans.reserve(1024, 4), Some((4, true)));
    spans.retire(4);
    spans.retire(1);
    let mut batch = Vec::new();
    spans.collect(|i, n| batch.push((i, n)));
    assert_eq!(batch, [(1, 2), (4, 2)]);
    assert_eq!(spans.reserve(513, 1), None);
    spans.retire(7);
    for (i, _) in batch { spans.release(i); }
    assert_eq!(spans.reserve(5 * 512, 1), Some((1, false)));
    spans.collect(|i, n| assert_eq!((i, n), (7, 4)));
    spans.release(1);
    spans.release(7);
    assert_eq!(spans.reserve(10 * 512, 1), Some((1, false)));
    assert_eq!(spans.reserve(usize::MAX, 1), None);
}

#[test]
fn address_space_deadlines_preserve_weight_affinity_and_width() {
    use scheduler::{Demand, Entity, Fair};
    let mut tasks: Vec<_> = (0..5).map(|i| Demand {
        index: i, id: i as u64 + 1, entity: Entity::NEW,
    }).collect();
    tasks[0].entity.set_weight(2048).unwrap();
    let mut fair = Fair::default();
    let mut counts = [0usize; 5];
    for _ in 0..6000 {
        let i = fair.address_space(&mut tasks);
        let selected = &mut tasks[i];
        counts[selected.index] += 1;
        selected.entity.account(4096 * 4096);
    }
    assert!(counts[0].abs_diff(2000) <= 2, "{counts:?}");
    assert!(counts[1..].iter().all(|n| n.abs_diff(1000) <= 2), "{counts:?}");
    // Process 0 also owns a pinned thread on an uncontested CPU.
    // Charging it on that clock must not affect its share on the busy CPU.
    let mut other = [Demand { index: 0, id: 1, entity: Entity::NEW }];
    let mut local = Fair::default();
    for _ in 0..6000 {
        assert_eq!(local.address_space(&mut other), 0);
        other[0].entity.account(4096 * 4096);
        let i = fair.address_space(&mut tasks);
        tasks[i].entity.account(4096 * 4096);
        counts[i] += 1;
    }
    assert!(counts[0].abs_diff(4000) <= 2, "{counts:?}");
    assert!(counts[1..].iter().all(|n| n.abs_diff(2000) <= 2), "{counts:?}");
}

#[test]
fn new_services_balance_before_reusing_an_unrelated_actors_cpu() {
    let mut load = [0u64; 32];
    for _ in 0..31 {
        let i = scheduler::remote(!1, 0, |j| load[j]);
        load[i] += 1;
    }
    assert_eq!(load[0], 0);
    assert_eq!(&load[1..], &[1; 31]);
    // A resumed service retains locality only until the next boundary.
    for _ in 1..8 {
        assert_eq!(scheduler::remote(!1, 31, |j| load[j]), 31);
        load[31] += 1;
    }
    assert_eq!(scheduler::remote(!1, 31, |j| load[j]), 1);
    assert_eq!(scheduler::remote(1 << 31, 1, |j| load[j]), 31);
    assert_eq!(scheduler::remote(0b110, 31, |j| load[j]), 1);
}

#[test]
fn nice_shares_decrease_and_reweighting_preserves_service() {
    use scheduler::{Entity, Fair};
    let mut previous = u32::MAX;
    for n in 0..=19 {
        let mut entity = Entity::NEW;
        entity.nice(n);
        let weight = entity.set_weight(1024).unwrap();
        assert!(weight < previous && weight >= 64);
        previous = weight;
    }
    let mut queue = [(Entity::NEW, 1u64), (Entity::NEW, 2u64)];
    let mut fair = Fair::default();
    queue[0].0.account(4096 * 4096);
    queue[0].0.nice(5);
    assert_eq!(queue[0].0.slices(), 1);
    let mut counts = [0; 2];
    for n in 0..3000 {
        let i = fair.pick(&mut queue, |(e, id)| (e, *id));
        if n == 0 { assert_eq!(i, 1); }
        counts[i] += 1;
        queue[i].0.account(4096 * 4096);
    }
    assert_eq!(counts, [1000, 2000]);
}

#[test]
fn short_deadline_elections_match_weighted_service() {
    use scheduler::{Entity, Fair};
    let mut tasks = [(Entity::NEW, 5), (Entity::NEW, 9)];
    let mut fair = Fair::default();
    let choose = |list: &mut [(Entity, u64)], fair: &mut Fair| {
        fair.pick(list, |(t, id)| (t, *id))
    };
    assert_eq!(choose(&mut tasks[1..], &mut fair), 0);
    for _ in 0..8 {
        assert_eq!(choose(&mut tasks, &mut fair), 0);
        assert_eq!(choose(&mut tasks, &mut fair), 1);
    }
    // Equal service, different deadlines. The second entity wins the
    // first election even though it also won the last exact tie.
    tasks[1].0.set_weight(4096).unwrap();
    assert_eq!(choose(&mut tasks, &mut fair), 1);
    for _ in 0..10_000 {
        let next = choose(&mut tasks, &mut fair);
        tasks[next].0.account(4096 * 4096);
    }
    assert_eq!(tasks[0].0.slices(), 2000);
    assert_eq!(tasks[1].0.slices(), 8000);
}

#[test]
fn dynamic_scheduler_fairness_and_migration() {
    use scheduler::{Entity, Fair, Policy, Topology};
    let mut tasks: Vec<_> = (0..96u64).map(|id| (Entity::NEW, id + 1)).collect();
    let mut fair = Fair::default();
    tasks[0].0.set_weight(2048).unwrap();
    for _ in 0..97_000 {
        let i = fair.pick(&mut tasks, |(t, id)| (t, *id));
        tasks[i].0.account(4096 * 4096);
    }
    assert!(tasks[0].0.slices().abs_diff(2000) <= 2);
    assert!(tasks[1..].iter().all(|(t, _)| t.slices().abs_diff(1000) <= 2));
    let mut other = Fair::default();
    for (entity, _) in &mut tasks { entity.place(fair.floor, 0, true); }
    for _ in 0..970 {
        let i = other.pick(&mut tasks, |(t, id)| (t, *id));
        tasks[i].0.account(4096 * 4096);
    }
    assert!(tasks[0].0.slices().abs_diff(2020) <= 2);
    let cpus = [Topology { core: 0, package: 0, kind: 0x40 },
                Topology { core: 0, package: 0, kind: 0x40 },
                Topology { core: 1, package: 0, kind: 0x20 },
                Topology { core: 2, package: 1, kind: 0x40 }];
    let layout = scheduler::Layout::new();
    layout.init(&cpus);
    let placed = |pinned, allowed, prev, policy| {
        let mut load = scheduler::Load::default();
        if pinned { layout.place(&mut load, 1, 0, Policy::Balanced); }
        layout.place(&mut load, allowed, prev, policy)
    };
    assert_eq!(placed(true, 15, 1, Policy::Balanced), 2);
    assert_eq!(placed(false, 15, 0, Policy::Efficiency), 2);
    assert_eq!(placed(true, 15, 2, Policy::Performance), 3);
    assert_eq!(placed(true, 1, 2, Policy::Efficiency), 0);
    assert_eq!(placed(true, 11, 3, Policy::Efficiency), 1);
    assert_eq!(layout.masks(0), (3, 7));
    assert_eq!(layout.masks(3), (8, 8));
}

#[test]
fn service_waves_keep_every_feasible_winner_in_election_order() {
    // Enumerate all distinct assignments of the elected prefix. A new
    // candidate can only take a CPU left free by at least one assignment.
    fn possible(masks: &[u32], free: u32) -> u32 {
        let Some((&mask, rest)) = masks.split_first() else { return free };
        let mut choices = free & mask;
        let mut result = 0;
        while choices != 0 {
            let bit = choices & choices.wrapping_neg();
            result |= possible(rest, free ^ bit);
            choices ^= bit;
        }
        result
    }
    for mut pattern in 0..15u32.pow(4) {
        let mut wave = scheduler::Wave::new(15);
        let mut accepted = [0; 4];
        let mut count = 0;
        let mut slots = [0; 4];
        for i in 0..4 {
            let mask = pattern % 15 + 1;
            pattern /= 15;
            let eligible = possible(&accepted[..count], 15);
            assert_eq!(wave.eligible(), eligible);
            let before = slots.map(|slot| wave.cpu(slot));
            let free = wave.free();
            let direct = free & mask != 0;
            let slot = 31 - i * 7;
            let admitted = wave.admit(slot, mask | (1 << 31), |owner, idle| {
                assert!(idle != 0 && idle & !free == 0);
                assert_eq!(owner == slot, direct);
                idle.trailing_zeros() as usize
            });
            assert_eq!(admitted, mask & eligible != 0);
            if direct || !admitted { assert_eq!(slots.map(|slot| wave.cpu(slot)), before); }
            if !admitted { assert_eq!(wave.cpu(slot), None); continue; }
            accepted[count] = mask;
            slots[count] = slot;
            count += 1;
            let mut used = 0;
            for j in 0..count {
                let bit = 1 << wave.cpu(slots[j]).unwrap();
                assert_ne!(bit & accepted[j], 0);
                assert_eq!(bit & used, 0);
                used |= bit;
            }
            assert_eq!(wave.free(), 15 & !used);
            assert_eq!(wave.eligible(), possible(&accepted[..count], 15));
        }
    }
}

#[test]
fn service_wave_moves_a_chain_to_cpu_31_and_preserves_a_busy_cpu() {
    let mut wave = scheduler::Wave::new(!0);
    for i in 0..31 {
        assert!(wave.admit(i, 3 << i, |_, mask| mask.trailing_zeros() as usize));
        assert_eq!(wave.cpu(i), Some(i));
    }
    assert_eq!(wave.eligible(), u32::MAX);
    assert!(wave.admit(31, 1, |owner, mask| {
        assert_eq!((owner, mask), (30, 1 << 31));
        31
    }));
    assert_eq!(wave.cpu(31), Some(0));
    for i in 0..31 { assert_eq!(wave.cpu(i), Some(i + 1)); }
    assert_eq!((wave.free(), wave.eligible()), (0, 0));

    // A deferred request owns CPU 2. A flexible winner can still move
    // from CPU 1 to 3, but a second contender for CPU 1 must wait.
    let mut wave = scheduler::Wave::new(0b1011);
    assert!(wave.admit(0, 0b1110, |_, _| 1));
    assert!(wave.admit(1, 0b0110, |_, mask| { assert_eq!(mask, 8); 3 }));
    assert_eq!(wave.eligible(), 1);
    assert!(!wave.admit(2, 0b0110, |_, _| unreachable!()));
    assert_eq!((wave.cpu(0), wave.cpu(1), wave.cpu(2)), (Some(3), Some(1), None));
    assert!(wave.admit(2, 0b0101, |_, _| 0));
}

#[test]
fn overlapping_affinities_match_exhaustive_four_cpu_placement() {
    use scheduler::{Layout, Load, Policy};
    // Independent oracle: enumerate all legal assignments of four threads.
    fn coverage(masks: &[u32], used: u32) -> u32 {
        let Some((&first, rest)) = masks.split_first() else { return used.count_ones() };
        let mut choices = first;
        let mut best = 0;
        while choices != 0 {
            let bit = choices & choices.wrapping_neg();
            best = best.max(coverage(rest, used | bit));
            choices ^= bit;
        }
        best
    }
    let layout = Layout::new();
    for mut pattern in 0..15u32.pow(4) {
        let masks: [u32; 4] = core::array::from_fn(|_| {
            let mask = pattern % 15 + 1;
            pattern /= 15;
            mask
        });
        let mut targets = [0; 4];
        let mut load = Load::default();
        for pinned in [true, false] {
            for (i, &mask) in masks.iter().enumerate() {
                if mask.is_power_of_two() != pinned { continue; }
                targets[i] = 1u32 << layout.place(&mut load, mask, 0, Policy::Balanced);
            }
        }
        let before = targets;
        let best = coverage(&masks, 0);
        layout.balance(&mut load, |visit| {
            for (mask, target) in masks.into_iter().zip(&mut targets) {
                // CPU 31 belongs to another job and was unavailable at planning.
                visit(mask | (1 << 31), 0, Policy::Balanced, target);
            }
        });
        for (mask, target) in masks.into_iter().zip(targets) {
            assert!(target.is_power_of_two() && mask & target != 0);
        }
        let count = |t: [u32; 4]| t.into_iter().fold(0, |a, b| a | b).count_ones();
        assert_eq!(count(targets), best, "{masks:?}");
        if count(before) == best { assert_eq!(before, targets); }
    }
}

#[test]
fn overlapping_affinities_reach_cpu_31_without_recursion() {
    use scheduler::{Layout, Load, Policy};
    let layout = Layout::new();
    let mut load = Load::default();
    let mut masks = [3u32; 32];
    for i in 0..31 { masks[i] <<= i; }
    let mut targets = masks.map(|mask| 1u32 << layout.place(&mut load, mask, 0, Policy::Balanced));
    assert_eq!(targets[31], 1);
    layout.balance(&mut load, |visit| {
        for (mask, target) in masks.into_iter().zip(&mut targets) {
            visit(mask, 0, Policy::Balanced, target);
        }
    });
    assert_eq!(targets.into_iter().fold(0, |a, b| a | b), !0);
    for (mask, target) in masks.into_iter().zip(targets) {
        assert!(target.is_power_of_two() && mask & target != 0);
    }
    layout.balance(&mut load, |_| panic!("fully occupied"));
}

#[test]
fn overlapping_affinities_keep_hybrid_preference_and_repair_two_queues() {
    use scheduler::{Layout, Load, Policy, Topology};
    let layout = Layout::new();
    let cpus: [_; 6] = core::array::from_fn(|i| Topology {
        core: i as u32, package: 0, kind: if i == 2 || i == 4 { 0x20 } else { 0x40 },
    });
    layout.init(&cpus);
    let masks = [0b111111, 0b111111, 3, 3];
    let mut load = Load::default();
    let mut targets = masks.map(|mask| 1u32 << layout.place(&mut load, mask, 0, Policy::Performance));
    assert_eq!(targets, [1, 2, 1, 2]);
    layout.balance(&mut load, |visit| {
        for (mask, target) in masks.into_iter().zip(&mut targets) {
            visit(mask, 0, Policy::Performance, target);
        }
    });
    assert_eq!(targets, [8, 32, 1, 2]);
    layout.balance(&mut load, |_| panic!("no contention"));
}

#[test]
fn power_packing_still_fills_every_allowed_cpu_before_oversubscribing() {
    use scheduler::{Layout, Load, Policy, Topology};
    let cpus: [_; 32] = core::array::from_fn(|i| Topology {
        core: (i / 2) as u32, package: (i / 8) as u32, kind: 0,
    });
    let layout = Layout::new();
    layout.init(&cpus);
    assert_eq!(layout.masks(31), (0xc0000000, 0xff000000));
    for (policy, order) in [(Policy::Balanced, [0, 2, 4, 6]), (Policy::Efficiency, [0, 1, 2, 3]),
                            (Policy::Performance, [0, 2, 4, 6])] {
        let mut load = Load::default();
        for round in 0..16 {
            let mut used = 0;
            for i in 0..32 {
                let cpu = layout.place(&mut load, !0, 0, policy);
                if round == 0 && i < 4 { assert_eq!(cpu, order[i]); }
                assert_eq!(used & (1u32 << cpu), 0);
                used |= 1u32 << cpu;
            }
            assert_eq!(used, u32::MAX);
        }
    }
}

#[test]
fn dynamic_waiters_preserve_fifo_and_cancel_above_32() {
    let mut queue = wait::Queue::default();
    for i in 0..128 { queue.park(i, 1 + (i % 2) as u64).unwrap(); }
    queue.remove(66);
    let mut received = Vec::new();
    assert_eq!(queue.wake(1, 34, |i| received.push(i)), 34);
    assert_eq!(received[33], 68);
    assert_eq!(queue.wake(1, usize::MAX, |_| {}), 29);
    assert_eq!(queue.wake(2, 0, |_| unreachable!()), 0);
    assert_eq!(queue.wake(2, usize::MAX, |_| {}), 64);
    for i in 0..96 { queue.park(i, 0x1000 * (i % 3 + 1) as u64).unwrap(); }
    let mut cancelled = Vec::new();
    queue.revoke(0x2000, 0x3000, |i| cancelled.push(i));
    assert_eq!(cancelled, (1..96).step_by(3).collect::<Vec<_>>());
    assert_eq!(queue.wake(0x2000, usize::MAX, |_| unreachable!()), 0);
    assert_eq!(queue.wake(0x3000, usize::MAX, |_| {}), 32);
}

#[test]
fn single_wake_stops_at_first_eligible_waiter_and_keeps_wrapped_order() {
    let mut q = wait::Queue::default();
    for i in 0..128 { q.park(i, 4).unwrap(); }
    for i in 0..96 { assert_eq!(q.wake(4, 1, |s| assert_eq!(s, i)), 1); }
    for i in 128..224 { q.park(i, if i % 2 == 0 { 8 } else { 4 }).unwrap(); }
    let mut visited = Vec::new();
    assert_eq!(q.wake_matching(8, 1, |s, _| { visited.push(s); s == 132 }), 1);
    assert_eq!(visited, [128, 130, 132]);
    assert_eq!(q.wake(8, 1, |s| assert_eq!(s, 128)), 1);
    assert_eq!(q.wake(20, 1, |_| unreachable!()), 0);
    let mut remaining = Vec::new();
    q.revoke(0, 9, |s| remaining.push(s));
    assert_eq!(remaining, (96..224).filter(|i| !matches!(i, 128 | 132)).collect::<Vec<_>>());
    assert_eq!(q.wake(4, 1, |_| unreachable!()), 0);
}

#[test]
fn requeue_preserves_fifo_deadlines_and_revoke_identity() {
    let mut q = wait::Queue::default();
    for (i, key) in [4, 4, 8, 12, 4, 8, 4].into_iter().enumerate() {
        q.park(i, key).unwrap();
    }
    let mut seen = Vec::new();
    assert_eq!(q.requeue(4, 4, 1, 1, |_, _| unreachable!()), Err(-22));
    assert_eq!(q.requeue(4, 8, 1, 2, |s, _| seen.push(s)), Ok(3));
    assert_eq!(seen, [0]);
    assert_eq!(q.wake(8, 3, |s| seen.push(s)), 3);
    assert_eq!(seen, [0, 2, 5, 1]);
    q.revoke(8, 12, |s| seen.push(s));
    assert_eq!(seen.last(), Some(&4));
    assert_eq!(q.requeue(4, 12, 0, usize::MAX, |_, _| unreachable!()), Ok(1));
    q.remove(3);
    assert_eq!(q.wake(4, usize::MAX, |_| unreachable!()), 0);
    assert_eq!(q.wake(12, usize::MAX, |s| seen.push(s)), 1);
    assert_eq!(seen.last(), Some(&6));
}

#[test]
fn shared_wait_keeps_the_revocation_address_through_requeue() {
    let mut q = wait::Queue::default();
    let alias = |address| wait::Key { word: 1 << 63, address };
    q.park(1, alias(4096)).unwrap();
    q.park(2, alias(8192)).unwrap();
    q.park(3, 4096).unwrap();
    assert_eq!(q.requeue(1 << 63, alias(8192), 1, 1, |_, _| unreachable!()), Err(-22));
    let dest = wait::Key { word: (1 << 63) + 4, address: 12292 };
    assert_eq!(q.requeue(1 << 63, dest, 0, 1, |_, _| unreachable!()), Ok(1));
    let mut seen = Vec::new();
    q.revoke(4096, 8192, |slot| seen.push(slot));
    assert_eq!(seen, [3]);
    assert_eq!(q.wake(1 << 63, 1, |slot| seen.push(slot)), 1);
    q.revoke(12288, 16384, |slot| seen.push(slot));
    assert_eq!(seen, [3, 2, 1]);
    assert_eq!(q.wake(dest.word, 1, |_| unreachable!()), 0);
}

#[test]
fn vector_wait_rolls_back_every_prefix_and_reuses_the_slot() {
    let mut q = wait::Queue::default();
    for count in [0, 129, usize::MAX] {
        assert_eq!(q.park_vector(7, count, |_| unreachable!()), Err(-22));
    }
    for fail in 0..128 {
        assert_eq!(q.park_vector(7, 128, |i| {
            if i == fail { Err(-11) } else { Ok(4.into()) }
        }), Err(-11));
        assert_eq!(q.wake(4, usize::MAX, |_| unreachable!()), 0);
    }
    for slot in 0..128 {
        q.park_vector(slot, 128, |i| Ok(((i + 1) as u64 * 4).into())).unwrap();
    }
    for slot in (0..128).step_by(2) { q.remove(slot); }
    let mut seen = Vec::new();
    assert_eq!(q.wake_matching(512, 64, |s, i| { seen.push((s, i)); true }), 64);
    assert_eq!(seen, (1..128).step_by(2).map(|s| (s, 127)).collect::<Vec<_>>());
    q.revoke(0, u64::MAX, |_| unreachable!());
    q.park(7, 4).unwrap();
    assert_eq!(q.wake(4, 1, |s| assert_eq!(s, 7)), 1);
}

#[test]
fn batch_expiry_keeps_live_vector_indices_and_scalar_order() {
    let mut q = wait::Queue::default();
    for slot in 0..256 {
        if slot % 2 == 0 { q.park(slot, 16).unwrap(); }
        else { q.park_vector(slot, 128, |i| Ok((4 * (i as u64 + 1)).into())).unwrap(); }
    }
    let mut seen = [0; 256];
    q.retain(|slot| {
        seen[slot] += 1;
        slot % 3 == 0
    });
    for (slot, calls) in seen.into_iter().enumerate() {
        assert_eq!(calls, if slot % 3 == 0 && slot % 2 != 0 { 128 } else { 1 });
        if slot % 3 != 0 { q.park(slot, 12).unwrap(); }
    }
    for expected in (0..256).step_by(3) {
        assert_eq!(q.wake_matching(16, 1, |slot, index| {
            assert_eq!(slot, expected);
            assert_eq!(index, if slot % 2 == 0 { 0 } else { 3 });
            true
        }), 1);
    }
    assert_eq!(q.wake(12, usize::MAX, |slot| assert_ne!(slot % 3, 0)), 170);
    q.revoke(0, u64::MAX, |_| unreachable!());
}

#[test]
fn vector_wake_counts_threads_and_preserves_indices_after_requeue() {
    let mut q = wait::Queue::default();
    let words = [12, 4, 4, 16];
    q.park_vector(8, 4, |i| Ok(words[i].into())).unwrap();
    q.park(9, 20).unwrap();
    q.park_vector(10, 4, |i| Ok(words[i].into())).unwrap();
    q.park(11, 4).unwrap();
    let mut hit = Vec::new();
    assert_eq!(q.requeue(4, 20, 1, usize::MAX, |s, i| hit.push((s, i))), Ok(4));
    assert_eq!(hit, [(8, 1)]);
    assert_eq!(q.wake_matching(20, 3, |s, i| { hit.push((s, i)); true }), 3);
    assert_eq!(hit, [(8, 1), (9, 0), (10, 1), (11, 0)]);
    q.revoke(0, u64::MAX, |_| unreachable!());
}

#[test]
fn vector_revocation_uses_the_moved_address_and_cancels_all_aliases_once() {
    let mut q = wait::Queue::default();
    let alias = |address| wait::Key { word: 1 << 63, address };
    q.park_vector(0, 3, |i| Ok([4.into(), alias(4096), alias(8192)][i])).unwrap();
    q.park(1, alias(8192)).unwrap();
    assert_eq!(q.requeue(1 << 63, 16384, 0, 1, |_, _| unreachable!()), Ok(1));
    q.revoke(4096, 8192, |_| unreachable!());
    let mut hit = Vec::new();
    q.revoke(16384, 20480, |s| hit.push(s));
    assert_eq!(hit, [0]);
    assert_eq!(q.wake(4, 1, |_| unreachable!()), 0);
    assert_eq!(q.wake(1 << 63, 2, |s| hit.push(s)), 1);
    assert_eq!(hit, [0, 1]);
}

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
fn sparse_bank_rotation_spreads_all_cpu_slots() {
    let mut zones = [const { buddy::Zone::EMPTY }; 20];
    let pool = pool::Pool::<32>::new();
    assert!(pool.take(31, 0, usize::MAX, 0).is_none());
    // Only 17 zones actually supplied, despite room for 20 metadata records.
    pool.populate(&mut zones, |add| add(1024, 18 * 1024));
    let pages: Vec<_> = (0..32).map(|cpu| {
        let frame = pool.take(cpu, 0, usize::MAX, 0).unwrap();
        assert_eq!(frame.page / 1024, 1 + cpu % 17);
        frame
    }).collect();
    assert_eq!(pool.available(), 17 * 1024 - pages.len());
    for frame in pages { pool.release(&frame); }
    assert_eq!(pool.available(), 17 * 1024);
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
    let shared: Vec<_> = (1..u16::MAX).map(|_| pool.share(&low).unwrap()).collect();
    assert!(pool.share(&low).is_none() && !pool.exclusive(&mut low));
    std::thread::scope(|s| {
        let pool = &pool;
        for batch in shared.chunks(8192) {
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
fn split_extent_preserves_live_pages_across_release_reuse_and_coalescence() {
    let mut zones = [buddy::Zone::EMPTY];
    let pool = pool::Pool::<1>::new();
    pool.populate(&mut zones, |add| add(1024, 1040));
    let whole = pool.take(0, 4, usize::MAX, 0).unwrap();
    let pages = pool.split::<16>(whole);
    assert_eq!(pool.available(), 0);
    for (i, t) in pages.iter().enumerate() {
        assert_eq!(t.page, 1024 + i);
        if i % 2 == 0 { pool.release(t); }
    }
    assert_eq!(pool.available(), 8);
    assert!(pool.take(0, 1, usize::MAX, 0).is_none());
    let sparse: Vec<_> = (0..8).map(|i| {
        let p = pool.take(0, 0, usize::MAX, 0).unwrap();
        assert_eq!(p.page, 1024 + i * 2);
        p
    }).collect();
    assert!(pool.take(0, 0, usize::MAX, 0).is_none());
    let retained = pool.share(&pages[7]).unwrap();
    for t in pages.iter().skip(1).step_by(2).chain(&sparse) { pool.release(t); }
    assert_eq!(pool.available(), 15);
    assert!(pool.take(0, 4, usize::MAX, 0).is_none());
    pool.release(&retained);
    let restored = pool.take(0, 4, usize::MAX, 0).unwrap();
    assert_eq!(restored.page, 1024);
    pool.release(&restored);
    assert_eq!(pool.available(), 16);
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
