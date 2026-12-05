//! Platform services used by the private Zenith build of the Rust library.
use crate::time::Duration;

pub(crate) fn call(n: usize, a: usize, b: usize, c: usize) -> isize {
    let result: isize;
    unsafe {
        core::arch::asm!("syscall", inlateout("rax") n => result, in("rdi") a,
            in("rsi") b, in("rdx") c, lateout("rcx") _, lateout("r11") _, options(nostack));
    }
    result
}

pub(crate) fn uptime() -> Duration {
    Duration::from_millis((call(4, 0, 0, 0) as u64).saturating_mul(10))
}

pub(crate) fn realtime() -> Duration {
    let secs = call(15, 0, 0, 0);
    assert!(secs >= 0, "wall clock unavailable");
    Duration::from_secs(secs as u64)
}

pub(crate) mod futex {
    use super::*;
    use crate::sync::atomic::Atomic;

    pub type Primitive = u32;
    pub type SmallPrimitive = u32;
    pub type Futex = Atomic<Primitive>;
    pub type SmallFutex = Atomic<SmallPrimitive>;

    pub fn futex_wait(word: &Futex, expected: u32, timeout: Option<Duration>) -> bool {
        let deadline = timeout.map_or(usize::MAX, |dur| {
            let now = call(4, 0, 0, 0) as usize;
            if dur.is_zero() { return now; }
            // Samples are truncated to PIT ticks. Round up and allow for
            // the unknown fraction of the current tick to avoid early wake.
            let ticks = usize::try_from(dur.as_nanos().div_ceil(10_000_000)).unwrap_or(usize::MAX);
            now.saturating_add(ticks).saturating_add(1)
        });
        call(26, word.as_ptr().addr(), expected as usize, deadline) != -110
    }

    pub fn futex_wake(word: &Futex) -> bool { call(27, word.as_ptr().addr(), 1, 0) > 0 }

    pub fn futex_wake_all(word: &Futex) { call(27, word.as_ptr().addr(), usize::MAX, 0); }
}

pub(crate) mod thread {
    use super::*;
    use crate::{ffi::CStr, io, num::NonZero, thread::ThreadInit};

    pub struct Thread(usize);
    pub const DEFAULT_MIN_STACK_SIZE: usize = 1024 * 1024;

    extern "C" fn start(p: *mut ThreadInit) -> ! {
        // The spawn syscall transfers this Box to exactly one child.
        let init = unsafe { Box::from_raw(p) };
        (init.init())();
        zen_rust_thread_cleanup();
        #[cfg(zenith_picolibc)]
        unsafe {
            unsafe extern "C" { fn zen_pthread_cleanup(); }
            zen_pthread_cleanup();
        }
        call(21, 0, 0, 0);
        crate::process::abort()
    }

    // Pthreads can also enter Rust and initialize its thread-local storage.
    #[unsafe(no_mangle)]
    extern "C" fn zen_rust_thread_cleanup() {
        unsafe { crate::sys::thread_local::destructors::run() };
        crate::rt::thread_cleanup();
    }

    impl Thread {
        pub unsafe fn new(stack: usize, init: Box<ThreadInit>) -> io::Result<Self> {
            let p = Box::into_raw(init);
            let tid = call(20, start as *const () as usize, p.expose_provenance(), stack.max(4096));
            if tid < 0 {
                unsafe { drop(Box::from_raw(p)) };
                return Err(io::Error::other("cannot create native thread"));
            }
            Ok(Self(tid as usize))
        }

        pub fn join(self) {
            assert_eq!(call(22, self.0, 0, 0), 0, "native thread join failed");
            crate::mem::forget(self); // Join also reaps the handle.
        }
    }

    impl Drop for Thread {
        fn drop(&mut self) { call(23, self.0, 0, 0); }
    }

    pub fn available_parallelism() -> io::Result<NonZero<usize>> { Ok(NonZero::<usize>::MIN) }
    pub fn current_os_id() -> Option<u64> { u64::try_from(call(24, 0, 0, 0)).ok() }
    pub fn set_name(_: &CStr) {} // Rust retains the name on its Thread handle.
    pub fn yield_now() { call(25, 0, 0, 0); }
    pub fn sleep(duration: Duration) {
        if duration.is_zero() { return; }
        let word = futex::Futex::new(0);
        futex::futex_wait(&word, 0, Some(duration));
    }
}
