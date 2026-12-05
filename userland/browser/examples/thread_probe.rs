//! Exercise std's thread API at CPL3 before attempting Servo's worker pools.
#![cfg_attr(target_os = "zenith", no_main)]

#[cfg(target_os = "zenith")]
#[path = "../port/runtime.rs"]
mod runtime;

use std::cell::Cell;
use std::sync::{Arc, Barrier, Condvar, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use std::thread;

static DESTROYED: AtomicUsize = AtomicUsize::new(0);
struct OnExit;
impl Drop for OnExit {
    fn drop(&mut self) { DESTROYED.fetch_add(1, Ordering::SeqCst); }
}
thread_local! {
    static INITIALIZED: Cell<u64> = const { Cell::new(0x1234) };
    static ON_EXIT: OnExit = const { OnExit };
}

fn exercise() {
    INITIALIZED.set(19);
    let barrier = Arc::new(Barrier::new(3));
    let total = Arc::new(Mutex::new(Vec::new()));
    thread::scope(|scope| {
        let mut workers = Vec::new();
        for id in [42, 84] {
            let (barrier, total) = (barrier.clone(), total.clone());
            workers.push(scope.spawn(move || {
                assert_eq!(INITIALIZED.replace(id), 0x1234);
                ON_EXIT.with(|_| {});
                barrier.wait();
                for _ in 0..64 {
                    total.lock().unwrap().push(id);
                    thread::yield_now();
                    assert_eq!(INITIALIZED.get(), id);
                }
            }));
        }
        barrier.wait();
        for worker in workers { worker.join().unwrap(); }
    });
    assert_eq!(INITIALIZED.get(), 19);
    assert_eq!(total.lock().unwrap().len(), 128);
    assert_eq!(DESTROYED.load(Ordering::SeqCst), 2);

    // Exceed the slot count by reusing joined stacks. A failed oversized
    // spawn must not consume a slot or the following thread's TLS.
    #[cfg(target_os = "zenith")]
    assert!(thread::Builder::new().stack_size(usize::MAX / 2).spawn(|| {}).is_err());
    for i in 0..40 {
        assert_eq!(thread::spawn(move || i + INITIALIZED.get()).join().unwrap(), i + 0x1234);
    }
    let before = Instant::now();
    let cv = Condvar::new();
    let guard = total.lock().unwrap();
    let (_guard, timeout) = cv.wait_timeout_while(guard, Duration::from_millis(25), |_| true).unwrap();
    assert!(timeout.timed_out() && before.elapsed() >= Duration::from_millis(25));
}

#[cfg(not(target_os = "zenith"))]
fn main() { exercise(); }

#[cfg(target_os = "zenith")]
#[no_mangle]
extern "C" fn _start() -> ! {
    exercise();
    let report = b"native std threads: TLS, destructors, wait/wake, join, stack reuse and timeout passed\n";
    unsafe { runtime::call(2, report.as_ptr() as usize, report.len(), 0); }
    runtime::exit(0)
}
