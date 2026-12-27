//! Keep the hardware-only API for keys, salts, nonces and user random bytes
//! separate from best-effort address placement and protocol diversification.
use crate::{diagnostics, limine, sync::SpinLock};
use chacha20::{cipher::{KeyIvInit, StreamCipher}, ChaCha20};
use core::arch::x86_64::{__cpuid, __cpuid_count, _rdrand64_step, _rdseed64_step};
use zeroize::{Zeroize, Zeroizing};

static LAYOUT: SpinLock<Option<ChaCha20>> = SpinLock::new(None);

/// Retry transient exhaustion and reject stuck all-zero/all-one outputs.
/// A failed request never leaves a partial salt or nonce with its caller.
pub(crate) fn fill(out: &mut [u8]) -> Result<(), &'static str> {
    let seed = __cpuid(0).eax >= 7 && __cpuid_count(7, 0).ebx & (1 << 18) != 0;
    let rand = __cpuid(1).ecx & (1 << 30) != 0;
    for chunk in out.chunks_mut(8) {
        let mut word = 0;
        // SAFETY: each instruction is gated by this CPU's CPUID. A clear
        // carry flag indicates that no new word was available.
        let ok = (seed && (0..32).any(|_| {
            if unsafe { _rdseed64_step(&mut word) } == 1 && !matches!(word, 0 | u64::MAX) {
                return true;
            }
            core::hint::spin_loop();
            false
        })) || (rand && (0..10).any(|_| {
            (unsafe { _rdrand64_step(&mut word) == 1 }) && !matches!(word, 0 | u64::MAX)
        }));
        if !ok {
            out.zeroize();
            return Err("hardware entropy unavailable (RDSEED or RDRAND required)");
        }
        chunk.copy_from_slice(&word.to_ne_bytes()[..chunk.len()]);
        word.zeroize();
    }
    Ok(())
}

/// Once before registering devices or launching applications. No heap, TSC
/// or wall clock is used to manufacture a successful hardware request.
pub(crate) fn init() {
    let mut key = Zeroizing::new([0; 32]);
    let hardware = fill(&mut *key).is_ok();
    // SAFETY: single-threaded boot; the loader's response is still reserved.
    let loader = unsafe { limine::take_entropy() }.map(Zeroizing::new);
    if let Some(ref values) = loader {
        for (byte, extra) in key.iter_mut().zip(values.iter()) { *byte ^= extra; }
    }
    if hardware || loader.is_some() {
        *LAYOUT.lock() = Some(ChaCha20::new((&*key).into(), &Default::default()));
    }
    diagnostics::serial_puts(match (hardware, loader.is_some()) {
        (true, true) => "[random] CPU and loader layout seed\n",
        (true, false) => "[random] CPU layout seed\n",
        (false, true) => "[random] loader-only layout seed; hardware entropy unavailable\n",
        _ => "[random] layout seed and hardware entropy unavailable\n",
    });
}

pub(crate) fn layout() -> Option<u64> {
    let mut bytes = [0; 8];
    LAYOUT.lock().as_mut()?.try_apply_keystream(&mut bytes).ok()?;
    Some(u64::from_ne_bytes(bytes))
}

/// Uniformly choose an aligned displacement in a bounded gap. A legacy
/// handoff without any entropy keeps the deterministic minimum layout.
pub(crate) fn gap(max: u64, align: u64) -> u64 {
    if max < align { return 0; }
    let slots = max / align + 1;
    ((u128::from(layout().unwrap_or(0)) * u128::from(slots)) >> 64) as u64 * align
}
