//! PIT wall clock plus TSC bound for short delays and masked interrupts.
use core::arch::x86_64::{__cpuid, _rdtsc};
use core::sync::atomic::{AtomicU64, Ordering};

fn cycles_us() -> u64 {
    static RATE: AtomicU64 = AtomicU64::new(0);
    let cached = RATE.load(Ordering::Relaxed);
    if cached != 0 {
        return cached;
    }
    let mut mhz = 0;
    if __cpuid(0).eax >= 0x15 {
        let t = __cpuid(0x15);
        if t.eax != 0 {
            mhz = t.ecx as u64 * t.ebx as u64 / t.eax as u64 / 1_000_000
        }
    }
    if !(100..=10000).contains(&mhz) {
        let tick = crate::timer::ticks();
        let mut start = unsafe { _rdtsc() };
        mhz = 4000;
        for _ in 0..5_000_000 {
            match crate::timer::ticks().wrapping_sub(tick) {
                0 => start = unsafe { _rdtsc() },
                1 => {}
                _ => {
                    mhz = (unsafe { _rdtsc() }.wrapping_sub(start) / 10000).clamp(100, 10000);
                    break;
                }
            }
            core::hint::spin_loop();
        }
    }
    RATE.store(mhz, Ordering::Relaxed);
    mhz
}

pub struct Deadline(u64, u64);
impl Deadline {
    pub fn after_ms(ms: u64) -> Self {
        let span = cycles_us() * ms * 1000;
        Self(unsafe { _rdtsc() }, span)
    }
    pub fn expired(&self) -> bool {
        unsafe { _rdtsc() }.wrapping_sub(self.0) >= self.1
    }
}
pub fn wait_until(ms: u64, mut check: impl FnMut() -> bool) -> bool {
    let end = Deadline::after_ms(ms);
    while !check() {
        if end.expired() {
            return false;
        }
        core::hint::spin_loop()
    }
    true
}
pub fn delay_us(us: u64) {
    let span = cycles_us() * us;
    let end = Deadline(unsafe { _rdtsc() }, span);
    while !end.expired() {
        core::hint::spin_loop()
    }
}
pub fn sleep_ms(ms: u64) {
    delay_us(ms * 1000)
}
