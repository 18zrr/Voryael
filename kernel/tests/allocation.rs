//! Fail one real allocation at a time, only in the invoking host test.
//! No allocator hooks in the target kernel or its other test binaries.
extern crate alloc;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use wlan::{
    chan::Band,
    frame, ie,
    sta::{Output, State, Station},
};

#[path = "../src/native/inherit/backing.rs"]
mod backing;
#[path = "../src/native/browser_io.rs"]
mod browser_io;
#[path = "../src/clipboard.rs"]
mod clipboard;
#[allow(dead_code)]
#[path = "../../userland/browser/port/window_abi.rs"]
mod event;
#[path = "../src/native/foreground_io.rs"]
mod foreground_io;
#[path = "../src/fs/lease.rs"]
mod lease;
#[path = "../src/sync.rs"]
mod sync;
#[path = "../src/native/completion/tickets.rs"]
mod tickets;
#[path = "../src/native/swap/index.rs"]
mod paging_index;
#[allow(dead_code)]
#[path = "../src/wait.rs"]
mod wait;
#[path = "../src/native/signal_queue.rs"]
mod signal_queue;
mod cpu {
    pub struct Pin;
    impl Pin {
        pub fn new() -> Self {
            Self
        }
    }
}
mod interrupt {
    pub fn without_interrupts<R>(op: impl FnOnce() -> R) -> R {
        op()
    }
}

thread_local! {
    static REMAINING: Cell<usize> = const { Cell::new(0) };
}
struct Inject;
#[global_allocator]
static ALLOC: Inject = Inject;

// SAFETY: this wrapper either refuses the allocation with null or uses
// System for both allocation and release, always with the original layout.
unsafe impl GlobalAlloc for Inject {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if REMAINING
            .try_with(|count| {
                let n = count.get();
                if n > 0 {
                    count.set(n - 1);
                }
                n == 1
            })
            .unwrap_or(false)
        {
            return std::ptr::null_mut();
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe {
            System.dealloc(p, layout);
        }
    }
}

fn fail_at<T>(nth: usize, f: impl FnOnce() -> T) -> (bool, T) {
    REMAINING.set(nth);
    let value = f();
    (REMAINING.replace(0) == 0, value)
}

#[test]
fn failed_signal_queue_growth_or_copy_preserves_pending_order_and_quota() {
    let mut q = signal_queue::Queue::new(4);
    let (mut process, mut local) = (0, 0);
    assert_eq!(fail_at(1, || q.send(0, &mut process, 64, Some(99))), (true, Err(-11)));
    assert_eq!(process, 0);
    q.send(0, &mut process, 64, Some(1)).unwrap();
    q.send(2, &mut local, 64, Some(2)).unwrap();
    q.send(0, &mut process, 64, Some(3)).unwrap();
    q.send(2, &mut local, 10, Some(4)).unwrap();
    q.send(2, &mut local, 10, Some(5)).unwrap();
    assert_eq!(q.send(2, &mut local, 32, None), Err(-11));
    assert_eq!(local, 1 << 63 | 1 << 9);
    q.send(0, &mut process, 9, Some(1)).unwrap();
    assert_eq!(q.take(0, &mut process, 64, |_, _| Err(-14)), Err(-14));
    assert_eq!(q.send(2, &mut local, 32, None), Err(-11));
    for expected in [1, 3] {
        assert_eq!(process, 1 << 63 | 1 << 8);
        assert_eq!(fail_at(1, || q.take(0, &mut process, 64, |code, value| {
            assert_eq!((code, value), (-1, expected));
            Ok(())
        })), (false, Ok(())));
    }
    assert_eq!(process, 1 << 8);
    q.take(2, &mut local, 10, |c, v| { assert_eq!((c, v), (-1, 4)); Ok(()) }).unwrap();
    assert_eq!(local, 1 << 63);
    q.exit(2);
    for _ in 0..4 { q.send(0, &mut process, 32, None).unwrap(); }
    q.ignore(32);
    for _ in 0..4 { q.send(0, &mut process, 64, Some(0)).unwrap(); }
}

#[test]
fn vector_reservations_and_requeue_preserve_the_existing_fifo_on_failure() {
    for allocation in 1..=2 {
        let mut q = wait::Queue::default();
        q.park(3, 4).unwrap();
        let denied = fail_at(allocation, || q.park_vector(7, 128, |_| unreachable!()));
        assert_eq!(denied, (true, Err(-12)));
        q.park_vector(7, 128, |i| Ok(if i == 127 { 8.into() } else { 4.into() })).unwrap();
        q.park(9, 8).unwrap();
        // Scratch refusal must happen before the first wake. Neither a
        // single move nor cancellation of an entire vector needs scratch.
        let denied = fail_at(1, || q.requeue(4, 8, 1, 4, |_, _| unreachable!()));
        assert_eq!(denied, (true, Err(-12)));
        let mut taken = None;
        assert_eq!(fail_at(1, || q.requeue(4, 8, 1, 1, |s, i| taken = Some((s, i)))),
                   (false, Ok(2)));
        assert_eq!(taken, Some((3, 0)));
        assert_eq!(fail_at(1, || q.wake_matching(8, 1, |s, i| {
            taken = Some((s, i));
            true
        })), (false, 1));
        assert_eq!(taken, Some((7, 127)));
        assert_eq!(q.wake(8, 2, |s| assert_eq!(s, 9)), 1);
        assert_eq!(q.wake(4, 1, |_| unreachable!()), 0);
    }
}

#[test]
fn sparse_paging_indexes_release_empty_leaves_and_preserve_live_slots_on_oom() {
    use paging_index::Index;
    assert!(fail_at(1, || Index::<[u64; 4]>::new(32768)).1.is_err());
    let mut tags = Index::<[u64; 4]>::new(32768).unwrap();
    let mut slots = Index::<u16>::new(32768).unwrap();
    assert_eq!(tags.bytes() + slots.bytes(), 0);
    assert_eq!(slots.len(), 32768);
    tags.reserve(127).unwrap();
    slots.reserve(2047).unwrap();
    tags.publish(127, [11; 4]);
    slots.publish(2047, 128);
    for nth in 1..=4 {
        let (failed, result) = fail_at(nth, || {
            for (slot, page) in [(125, 2045), (128, 2048), (32767, 32767)] {
                tags.reserve(slot)?;
                slots.reserve(page)?;
            }
            Ok::<_, i64>(())
        });
        assert!(failed && result == Err(-12));
        for (slot, page) in [(125, 2045), (128, 2048), (32767, 32767)] {
            tags.release_empty(slot);
            slots.release_empty(page);
            assert_eq!(tags.get(slot), [0; 4]);
            assert_eq!(slots.get(page), 0);
        }
        assert_eq!(tags.get(127), [11; 4]);
        assert_eq!(slots.get(2047), 128);
        assert_eq!(tags.bytes() + slots.bytes(), 8192);
    }
    tags.remove(127);
    slots.remove(2047);
    assert_eq!(tags.bytes() + slots.bytes(), 0);
}

#[test]
fn profile_grant_refusal_precedes_file_and_directory_creation() {
    use voryael_storage::{live, vfs::AccountVolume, FsError};
    for directory in [false, true] {
        for nth in 1..=2 {
            let mut profile = live::temporary(|| 0).unwrap();
            let free = profile.space().unwrap().free_blocks;
            let (refused, result) = fail_at(nth, || profile.create_path("/draft", directory));
            assert!(refused && matches!(result, Err(FsError::IoError)));
            assert_eq!(profile.space().unwrap().free_blocks, free);
            assert_eq!(profile.resolve("/draft"), Err(FsError::FileNotFound));
            let id = profile.create_path("/draft", directory).unwrap();
            assert_eq!(profile.resolve("draft").unwrap(), id);
            assert_eq!(profile.stat(id).unwrap().1, directory);
            profile.finish().unwrap();
        }
    }
}

#[test]
fn clipboard_operations_are_bounded_and_do_not_allocate() {
    let full = "a".repeat(clipboard::LIMIT);
    let excess = "b".repeat(clipboard::LIMIT + 1);
    let (allocated, ()) = fail_at(1, || {
        clipboard::set(&full);
        for invalid in [excess.as_str(), "α", "control\x1b"] {
            clipboard::set(invalid);
            clipboard::read(|text| assert_eq!(text, full));
        }
        clipboard::set("one\ntwo");
        clipboard::read(|text| assert_eq!(text, "one\ntwo"));
        clipboard::set("");
        assert!(clipboard::read(str::is_empty));
    });
    assert!(!allocated);
}

#[test]
fn browser_document_and_navigation_are_published_together() {
    for nth in 1..=3 {
        let mut inbox = browser_io::Inbox::default();
        let (failed, result) = fail_at(nth, || inbox.open(|| unreachable!()));
        assert!(failed && result.is_err());
        assert_eq!(inbox.document(b"/opened/1.html"), None);
        assert_eq!(inbox.deliver(100, |_| unreachable!()), Ok(None));
        assert!(inbox.open(|| Err("read failed")).is_err());
        inbox.open(|| Ok(vec![42])).unwrap();
        assert_eq!(inbox.document(b"/opened/1.html"), Some(&[42][..]));
        for path in [
            "/opened/0.html",
            "/opened/2.html",
            "/opened/01.html",
            "/opened/1.html/..",
        ] {
            assert!(inbox.document(path.as_bytes()).is_none());
        }
        assert_eq!(inbox.deliver(16, |_| unreachable!()), Err(-28));
        assert_eq!(inbox.deliver(100, |_| Err(-12)), Err(-12));
        let mut bytes = [0; 64];
        let (kind, n) = inbox
            .deliver(64, |len| Ok(&mut bytes[..len]))
            .unwrap()
            .unwrap();
        assert_eq!(kind, event::NAVIGATE);
        assert_eq!(&bytes[16..n], b"file:///opened/1.html");
        assert_eq!(inbox.deliver(100, |_| unreachable!()), Ok(None));
    }
}

#[test]
fn browser_event_retry_preserves_order_and_last_complete_text() {
    let mut previous = String::from("old");
    assert_eq!(
        fail_at(1, || browser_io::replace(&mut previous, "a longer string")),
        (true, Err(-12))
    );
    assert_eq!(previous, "old");
    let mut inbox = browser_io::Inbox::default();
    let motion = [event::POINTER_MOVE, 1, 2, 0];
    let save = [event::DOWNLOAD, 0, 0, 0];
    assert!(fail_at(1, || inbox.input(save, "")).1.is_err());
    inbox.input(motion, "").unwrap();
    inbox.input([event::POINTER_MOVE, 3, 4, 0], "").unwrap();
    assert!(fail_at(1, || inbox.input(motion, "longer")).1.is_err());
    inbox.input(save, "").unwrap();
    let mut output = [0; 16];
    assert_eq!(
        inbox.deliver(16, |_| Ok(&mut output)),
        Ok(Some((event::POINTER_MOVE, 16)))
    );
    assert_eq!(output[4..8], 3u32.to_le_bytes());
    assert_eq!(inbox.deliver(16, |_| Err(-14)), Err(-14));
    assert_eq!(
        inbox.deliver(16, |_| Ok(&mut output)),
        Ok(Some((event::DOWNLOAD, 16)))
    );
    assert_eq!(inbox.deliver(16, |_| unreachable!()), Ok(None));
    for _ in 0..128 {
        inbox.input(save, "").unwrap();
    }
    assert!(inbox.open(|| unreachable!()).is_err());
    assert!(inbox.input(save, "").is_err());
}

struct Counted<'a>(&'a Cell<usize>);

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

#[test]
fn rejected_lease_finishes_once_outside_the_registry_lock() {
    use voryael_storage::{vfs::MountTable, FsError};
    for nth in 1..=2 {
        let releases = Cell::new(0);
        let finishes = Cell::new(0);
        let registry = sync::SpinLock::new(MountTable::new());
        let publish = |mount| registry.lock().mount("/", true, mount);
        let finish = |backend: Counted<'_>| {
            assert!(registry.try_lock().is_some());
            finishes.set(finishes.get() + 1);
            drop(backend);
            Ok(())
        };
        let (failed, result) =
            fail_at(nth, || lease::register(Counted(&releases), publish, finish));
        assert!(failed && matches!(result, Err(FsError::IoError)));
        assert_eq!((finishes.get(), releases.get()), (1, 1));
        assert_eq!(registry.lock().entries().count(), 0);
        lease::register(Counted(&releases), publish, finish).unwrap();
        let old = registry.lock().resolve("/", true).unwrap().0.clone();
        let duplicate = lease::register(Counted(&releases), publish, finish);
        assert!(matches!(duplicate, Err(FsError::InvalidPath)));
        assert_eq!((finishes.get(), releases.get()), (2, 2));
        let detached = registry.lock().detach("/").unwrap();
        let backend = detached.lock().take().unwrap();
        finish(backend).unwrap();
        assert!(old.lock().is_none());
        assert_eq!((finishes.get(), releases.get()), (3, 3));
    }
    let (_, result) = fail_at(1, || {
        lease::register(1, |_| unreachable!(), |_| Err(FsError::PermissionDenied))
    });
    assert!(matches!(result, Err(FsError::PermissionDenied)));
}

#[test]
fn ticket_failure_drops_the_request_without_advancing_the_id() {
    use tickets::{Source, Tickets};
    for nth in 1..=2 {
        let drops = Cell::new(0);
        let mut queue = Tickets::new(2);
        let submit = |q: &mut Tickets<_>| q.push(Source::File(3), Counted(&drops));
        assert_eq!(fail_at(nth, || submit(&mut queue)), (true, Err(-12)));
        assert!(queue.entries.is_empty());
        assert_eq!(drops.get(), 1);
        assert_eq!(submit(&mut queue), Ok(1));
        let worker = queue.entries[0].state.clone();
        assert_eq!(
            fail_at(1, || queue.push(Source::Socket(0), Counted(&drops))),
            (true, Err(-12))
        );
        assert_eq!(queue.entries.len(), 1);
        assert_eq!(queue.entries[0].id, 1);
        assert!(queue.entries[0].source == Source::File(3));
        assert_eq!(queue.push(Source::Socket(0), Counted(&drops)), Ok(2));
        assert_eq!(fail_at(1, || submit(&mut queue)), (false, Err(-11)));
        drop(queue);
        assert_eq!(drops.get(), 4);
        drop(worker);
        assert_eq!(drops.get(), 5);
    }
}

#[test]
fn shared_pages_reserve_metadata_first_and_rollback_partial_frames() {
    let drops = Cell::new(0);
    for nth in 1..=2 {
        let (failed, pages) = fail_at(nth, || backing::pages(8, || Some(Counted(&drops))));
        assert!(failed && pages.is_none());
        assert_eq!(drops.get(), 0);
    }
    for available in 0..8 {
        let mut supply = (0..available).map(|_| Counted(&drops));
        assert!(backing::pages(8, || supply.next()).is_none());
        assert_eq!(drops.replace(0), available);
    }
    let owner = backing::pages(8, || Some(Counted(&drops))).unwrap();
    let (allocated, child) = fail_at(1, || owner.clone());
    assert!(!allocated);
    drop(owner);
    assert_eq!(drops.get(), 0);
    drop(child);
    assert_eq!(drops.get(), 8);
}

#[test]
fn queue_and_shared_owner_are_admitted_together() {
    use foreground_io::{Pipe, CHUNK};
    for i in 1..=2 {
        let (failed, pair) = fail_at(i, Pipe::pair);
        assert!(failed && matches!(pair, Err("no pipe memory")));
    }
    let (writer, reader) = Pipe::pair().unwrap();
    let (attempted, ()) = fail_at(1, || writer.lock().queue.extend([42; CHUNK]));
    assert!(!attempted);
    writer.lock().writer_closed = true;
    drop(writer);
    let mut end = reader.lock();
    assert!(end.writer_closed && !end.reader_closed && end.offset == 0);
    assert_eq!(end.queue.len(), CHUNK);
    assert_eq!(end.queue.pop_front(), Some(42));
}

#[test]
fn error_copyout_retries_the_same_bytes_without_allocating() {
    let mut error = foreground_io::Failure::new("fail");
    let (attempted, ()) = fail_at(1, || {
        assert_eq!(error.read(4, |_| Err(-14)), -14);
        assert_eq!(
            error.read(4, |buf| {
                assert_eq!(buf, b"fail");
                Ok(())
            }),
            4
        );
        assert_eq!(error.read(1, |_| Err(-14)), -14);
        assert_eq!(
            error.read(1, |buf| {
                assert_eq!(buf, b"\n");
                Ok(())
            }),
            1
        );
        assert_eq!(error.read(1, |_| panic!()), 0);
    });
    assert!(!attempted);
}

const ME: wlan::Mac = [2, 0, 0, 0, 0, 1];
const AP: wlan::Mac = [2, 0, 0, 0, 0, 2];

fn network() -> frame::BssInfo {
    let ies = ie::Rsn {
        group: ie::Cipher::Ccmp128,
        pairwise: vec![ie::Cipher::Ccmp128],
        akms: vec![ie::Akm::Psk],
        caps: 0,
        pmkids: vec![],
        group_mgmt: None,
    }
    .element()
    .unwrap();
    frame::BssInfo {
        bssid: AP,
        ssid: b"test".to_vec(),
        capability: 1,
        beacon_interval: 100,
        channel: Some(6),
        band: Band::B2G,
        ies,
    }
}

#[test]
fn station_never_falls_back_to_open_on_allocation_failure() {
    let mut failures = 0;
    for nth in 1..=32 {
        let ap = network();
        let (failed, result) = fail_at(nth, || {
            Station::connect(ME, ap, &[b'1'; 64], 0, &mut |_| {})
        });
        if !failed {
            let (sta, _) = result.unwrap();
            assert_eq!(sta.security, ie::Security::Wpa2Psk);
            assert!(failures >= 6);
            return;
        }
        assert!(result.is_err(), "allocation {nth}");
        failures += 1;
    }
    panic!("station never admitted")
}

#[test]
fn failed_retries_and_association_copies_leave_no_active_station() {
    let mut reply = frame::auth(AP, AP, frame::AUTH_OPEN, 2, 0, &[]).unwrap();
    reply[4..10].copy_from_slice(&ME);
    let mut association = reply.clone();
    association[..2]
        .copy_from_slice(&frame::fc(frame::TYPE_MGMT, frame::ST_ASSOC_RESP).to_le_bytes());
    association[24..].copy_from_slice(&[0x11, 4, 0, 0, 1, 0xc0]);
    association.extend_from_slice(&[1, 1, 2]);
    for (phase, nth) in [(0, 1), (1, 1), (1, 2), (2, 1)] {
        let (mut s, _) = Station::connect(ME, network(), &[b'1'; 64], 0, &mut |_| {}).unwrap();
        if phase == 2 {
            s.rx_mgmt(&reply, 1, &mut |_| {});
            assert_eq!(s.state, State::Associating);
        }
        let (failed, out) = fail_at(nth, || match phase {
            0 => s.tick(1000),
            1 => s.rx_mgmt(&reply, 1, &mut |_| {}),
            _ => s.rx_mgmt(&association, 2, &mut |_| {}),
        });
        assert!(failed && matches!(out.as_slice(), [Output::Disconnected(_)]));
        assert_eq!(s.state, State::Failed);
        assert_eq!(s.aid, 0);
        assert!(s.tick(10000).is_empty());
    }
}
