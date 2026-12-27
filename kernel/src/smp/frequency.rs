//! Frequency information and optional Intel hardware-managed performance
//! preferences. Sample on each owning CPU, only at explicit BSP boundaries.
//! Never enable HWP, set a clock multiplier, or change firmware limits.
use super::topology::INTEL;

const PM_ENABLE: u32 = 0x770;
const HWP_CAPABILITIES: u32 = 0x771;
const HWP_REQUEST: u32 = 0x774;
const EPP: u64 = 255 << 24;
const HWP: u32 = (1 << 7) | (1 << 10);

#[derive(Clone, Copy, Default)]
struct Capabilities {
    base: Option<u16>,
    peak: Option<u16>,
    counters: bool,
    hwp: bool,
    thermal: bool,
}

fn capabilities(mut leaf: impl FnMut(u32) -> [u32; 4]) -> Capabilities {
    let [max, b, c, d] = leaf(0);
    let mut caps = Capabilities::default();
    if (b, d, c) != INTEL || !(6..0x40000000).contains(&max) { return caps; }
    if max >= 0x16 {
        let [base, peak, _, _] = leaf(0x16);
        let mhz = |v: u32| (1..=20_000).contains(&v).then_some(v as u16);
        caps.base = mhz(base);
        caps.peak = mhz(peak).filter(|&p| caps.base.is_none_or(|b| b <= p));
    }
    let [_, _, cpu, flags] = leaf(1);
    // Virtual machines can advertise frequencies for display. Do not
    // infer host power-management privileges or counters from those fields.
    if cpu & (1 << 31) != 0 || flags & (1 << 5) == 0 { return caps; }
    let [power, _, counters, _] = leaf(6);
    caps.counters = counters & 1 != 0;
    caps.hwp = power & HWP == HWP;
    caps.thermal = power & 1 != 0;
    caps
}

fn request(caps: Capabilities, mut read: impl FnMut(u32) -> Option<u64>) -> Option<u64> {
    if !caps.hwp || read(PM_ENABLE)? != 1 { return None; }
    let limits = read(HWP_CAPABILITIES)?;
    let [high, guaranteed, efficient, low, ..] = limits.to_le_bytes();
    let value = read(HWP_REQUEST)?;
    let [min, max, desired, ..] = value.to_le_bytes();
    // Only the autonomous per-logical-processor form. In particular do
    // not override a package request, validity mask or an explicit target.
    if limits >> 32 != 0 || low == 0 || !(low <= efficient && efficient <= guaranteed && guaranteed <= high)
        || min > max || desired != 0 || value >> 42 != 0
    {
        return None;
    }
    Some(value)
}

#[derive(Clone, Copy, Default)]
struct Stamp {
    tsc: u64,
    ticks: u64,
    active: Option<(u64, u64)>,
}

impl Stamp {
    /// Compare the *local* TSC with the PIT over at least one second.
    /// This estimates the counter rate even without CPUID.15H. It is not
    /// the current core frequency, especially in a virtual machine.
    fn tsc_khz(self, previous: Self) -> Option<u64> {
        let elapsed = self.ticks.checked_sub(previous.ticks)?;
        if previous.tsc == 0 || elapsed < 100 { return None; }
        let delta = self.tsc.checked_sub(previous.tsc)?;
        let rate = delta / elapsed / 10;
        (1_000..=20_000_000).contains(&rate).then_some(rate)
    }

    /// APERF/MPERF while running. Ignore tiny samples, counter resets,
    /// implausible ratios and unsupported cores. Never mix processors.
    fn per_mille(self, previous: Self) -> Option<u32> {
        let (a, m) = self.active?;
        let (old_a, old_m) = previous.active?;
        let reference = m.checked_sub(old_m)?;
        if reference < 1_000_000 { return None; }
        let scaled = u128::from(a.checked_sub(old_a)?) * 1000;
        let ratio = (scaled + u128::from(reference / 2)) / u128::from(reference);
        (1..=16_000).contains(&ratio).then_some(ratio as u32)
    }
}

#[derive(Clone, Copy, Default)]
struct Observation {
    caps: Capabilities,
    stamp: Stamp,
    request: Option<u64>,
}

#[derive(Clone, Copy, Default)]
struct Change {
    before: u64,
    after: u64,
    written: bool,
    verified: bool,
}

impl Change {
    fn apply(&mut self, mut read: impl FnMut() -> Option<u64>, write: impl FnOnce(u64) -> bool) {
        // The BSP preflights every CPU first. Recheck ownership locally
        // immediately before writing, then verify the entire register.
        if read() != Some(self.before) { return; }
        if self.before != self.after {
            if !write(self.after) { return; }
            self.written = true;
            if read() != Some(self.after) { return; }
        }
        self.verified = true;
    }

    fn rollback(&mut self, mut read: impl FnMut() -> Option<u64>, write: impl FnOnce(u64) -> bool) {
        if !self.written { return; }
        let now = read();
        if now == Some(self.before) || (now == Some(self.after) && write(self.before)
            && read() == Some(self.before)) {
            self.written = false;
        }
    }
}

/// Keep the initial firmware requests across successive policy changes.
/// A failed rollback blocks additional changes until a reboot.
struct Control<const N: usize> {
    original: [u64; N],
    current: Option<u8>,
    uncertain: bool,
}

impl<const N: usize> Control<N> {
    const NEW: Self = Self { original: [0; N], current: None, uncertain: false };

    fn change(&mut self, samples: &[Observation], target: Option<u8>,
              mut dispatch: impl FnMut(&mut [Change], bool)) -> Result<(), &'static str> {
        if self.uncertain { return Err("unconfirmed rollback; further changes disabled"); }
        if target.is_none() && self.current.is_none() { return Ok(()); }
        if samples.is_empty() || samples.len() > N { return Err("invalid CPU set"); }
        let mut changes = [Change::default(); N];
        let changes = &mut changes[..samples.len()];
        let preference = |r: u64, p: u8| (r & !EPP) | u64::from(p) << 24;
        for (i, sample) in samples.iter().enumerate() {
            let before = sample.request.ok_or("autonomous HWP EPP unavailable")?;
            if self.current.is_some_and(|p| preference(self.original[i], p) != before) {
                return Err("firmware request changed");
            }
            let after = target.map_or(self.original[i], |p| preference(before, p));
            changes[i] = Change { before, after, ..Change::default() };
        }
        dispatch(changes, false);
        if changes.iter().any(|c| !c.verified) {
            dispatch(changes, true);
            if changes.iter().any(|c| c.written) {
                self.uncertain = true;
                return Err("unconfirmed rollback; further changes disabled");
            }
            return Err("request failed; writes rolled back");
        }
        if self.current.is_none() {
            for (dst, change) in self.original.iter_mut().zip(changes) { *dst = change.before; }
        }
        self.current = target;
        Ok(())
    }
}

local_hardware! {
    use super::*;
    use crate::{cpu, diagnostics as log, interrupt, smp, sync::SpinLock, task, timer};
    use core::arch::x86_64::__cpuid_count;

    extern "C" {
        fn power_read_msr(index: u32, result: *mut u64) -> u32;
        fn power_write_request(value: u64) -> u32;
        fn power_read_instruction();
        fn power_write_instruction();
        fn power_msr_failed();
    }

    /// Recover only a #GP(0) on one of the two CPL0 instructions. The
    /// ordinary kernel and user exception paths remain fatal otherwise.
    pub(crate) fn recover(f: &mut interrupt::InterruptFrame) -> bool {
        if f.cs & 3 != 0 || f.error_code != 0 || f.vector != 13 { return false; }
        if f.rip != power_read_instruction as *const () as u64
            && f.rip != power_write_instruction as *const () as u64 { return false; }
        f.rip = power_msr_failed as *const () as u64;
        true
    }

    fn read(index: u32) -> Option<u64> {
        let mut value = 0;
        // SAFETY: private MSR indices only, live IDT, writable stack slot.
        (unsafe { power_read_msr(index, &mut value) } == 1).then_some(value)
    }

    fn local() -> Capabilities {
        capabilities(|leaf| {
            let v = __cpuid_count(leaf, 0);
            [v.eax, v.ebx, v.ecx, v.edx]
        })
    }

    /// Intel digital thermal sensor distance from the thermal target.
    pub(crate) fn margin() -> Option<u64> {
        if !local().thermal { return None; }
        let value = read(0x19c)?;
        (value & (1 << 31) != 0).then_some((value >> 16) & 127)
    }

    fn observe(out: &mut Observation) {
        let caps = local();
        let active = caps.counters.then(|| read(0xe8).zip(read(0xe7))).flatten();
        let stamp = Stamp { tsc: task::timestamp(), ticks: timer::ticks(), active };
        *out = Observation { caps, stamp, request: request(caps, read) };
    }

    fn dispatch(changes: &mut [Change], rollback: bool) {
        smp::on_cpus(changes, smp::online_mask(), |change| {
            let get = || request(local(), read);
            // SAFETY: transaction preflight and the immediate local check
            // qualify this CPU. Assembly can only write IA32_HWP_REQUEST.
            let put = |value| unsafe { power_write_request(value) == 1 };
            interrupt::without_interrupts(|| {
                if rollback { change.rollback(get, put); }
                else { change.apply(get, put); }
            });
        });
    }

    static CONTROL: SpinLock<Control<{cpu::LIMIT}>> = SpinLock::new(Control::NEW);
    static PREVIOUS: SpinLock<[Stamp; cpu::LIMIT]> = SpinLock::new([Stamp {
        tsc: 0, ticks: 0, active: None,
    }; cpu::LIMIT]);

    fn sample(out: &mut [Observation; cpu::LIMIT]) -> &mut [Observation] {
        #[cfg(feature = "native-run")]
        smp::drain();
        let mask = smp::online_mask();
        let cpus = &mut out[..mask.count_ones() as usize];
        smp::on_cpus(cpus, mask, observe);
        cpus
    }

    fn change(target: Option<u8>) -> Result<(), &'static str> {
        if !smp::READY.load(core::sync::atomic::Ordering::Acquire)
            || !crate::acpi::madt::TOPOLOGY.lock().is_some_and(|m| m.count() == smp::online_mask().count_ones() as usize)
        {
            return Err("incomplete CPU set");
        }
        let mut out = [Observation::default(); cpu::LIMIT];
        let cpus = sample(&mut out);
        // The desktop is the sole publisher. No control lock is ever
        // acquired by an AP, or by a power button interrupt.
        CONTROL.lock().change(cpus, target, dispatch)
    }

    /// Restore the exact initial requests before reboot or firmware handoff.
    pub(crate) fn restore() {
        let managed = { let c = CONTROL.lock(); c.current.is_some() || c.uncertain };
        if managed {
            if let Err(e) = change(None) {
                log::record(format_args!("[frequency] restore failed: {e}\n"), true);
            }
        }
    }

    struct Value(Option<u64>);
    impl core::fmt::Display for Value {
        fn fmt(&self, out: &mut core::fmt::Formatter) -> core::fmt::Result {
            if let Some(v) = self.0 { write!(out, "{v}") } else { out.write_str("-") }
        }
    }

    /// The shell owns the only policy entry point. Querying samples the
    /// CPUs but cannot write a power register. No background sampling.
    pub(crate) fn command(args: Option<&str>) {
        if let Some(mode) = args {
            let target = match mode {
                "performance" => Some(64),
                "balanced" => Some(128),
                "efficiency" => Some(192),
                "restore" => None,
                _ => return log::println("usage: cpufreq [performance|balanced|efficiency|restore]"),
            };
            #[cfg(feature = "accounts")]
            if !crate::setup::session_owner() {
                return log::println("cpufreq: only the owner can change CPU preferences");
            }
            #[cfg(not(feature = "accounts"))]
            if !crate::limine::cmdline().split_ascii_whitespace().any(|a| a == "cpu-epp") {
                return log::println("cpufreq: changes require cpu-epp at boot");
            }
            return match change(target) {
                Ok(()) => log::record(format_args!("[frequency] preference={mode}\n"), true),
                Err(e) => log::record(format_args!("cpufreq: {e}\n"), true),
            };
        }
        let mut out = [Observation::default(); cpu::LIMIT];
        let cpus = sample(&mut out);
        let state = {
            let c = CONTROL.lock();
            if c.uncertain { "uncertain" } else if c.current.is_some() { "managed" } else { "firmware" }
        };
        log::record(format_args!("[frequency] online={} policy={state} (- unavailable)\n", cpus.len()), true);
        for (i, obs) in cpus.iter().enumerate() {
            let prev = core::mem::replace(&mut PREVIOUS.lock()[i], obs.stamp);
            log::record(format_args!(
                "[freq] cpu={i} base_MHz={} max_MHz={} TSC_kHz={} APERF_per_mille={} EPP={}\n",
                Value(obs.caps.base.map(u64::from)), Value(obs.caps.peak.map(u64::from)),
                Value(obs.stamp.tsc_khz(prev)), Value(obs.stamp.per_mille(prev).map(u64::from)),
                Value(obs.request.map(|v| (v & EPP) >> 24))), true);
        }
    }

    /// Exercise the guarded read on a diagnostic hypervisor boot. No
    /// caller-supplied MSR number, no write, no bare-metal probe.
    #[cfg(all(feature = "native-run", not(feature = "accounts")))]
    pub(crate) fn exercise() {
        if __cpuid_count(1, 0).ecx & (1 << 31) == 0 { return; }
        let mut results = [false; cpu::LIMIT];
        let mask = smp::online_mask();
        smp::on_cpus(&mut results, mask, |fault| {
            assert_ne!(read(0x1b).unwrap() & (1 << 11), 0);
            *fault = read(u32::MAX).is_none();
            assert_ne!(read(0x1b).unwrap() & (1 << 11), 0);
        });
        let faults = results.iter().filter(|v| **v).count();
        log::record(format_args!("[frequency] guarded MSR reads CPUs={} GP={faults}\n", mask.count_ones()), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn display_values_never_imply_register_access() {
        let query = |virtualized, power, peak| capabilities(|leaf| match leaf {
            0 => [0x16, INTEL.0, INTEL.2, INTEL.1],
            1 => [0, 0, virtualized, 32],
            6 => [power, 0, 1, 0],
            0x16 => [2700, peak, 100, 0],
            _ => panic!("read past leaf"),
        });
        let vm = query(1 << 31, HWP | 1, 4500);
        assert_eq!((vm.base, vm.peak), (Some(2700), Some(4500)));
        assert!(!vm.counters && !vm.hwp && !vm.thermal);
        assert!(request(vm, |_| unreachable!()).is_none());
        assert!(!query(0, 1 << 7, 4500).hwp);
        assert_eq!(query(0, HWP, 2200).peak, None);
        let native = query(0, HWP | 1, 4500);
        assert!(native.counters && native.hwp && native.thermal);
        for (enable, limits, req, valid) in [
            (1, 0x10306080, 0x5500ff10, true), (0, 0x10306080, 0x5500ff10, false),
            (1, 0x10a06080, 0x5500ff10, false), (1, 0, 0, false),
            (1, 0x10306080, 0x5501ff10, false), (1, 0x10306080, 0x55000010, false),
            (1, 0x10306080, 0x5500ff10 | 1 << 42, false),
            (1, 0x10306080, 0x5500ff10 | 1 << 59, false),
        ] {
            let result = request(native, |index| Some(match index {
                PM_ENABLE => enable, HWP_CAPABILITIES => limits, HWP_REQUEST => req, _ => unreachable!(),
            }));
            assert_eq!(result, valid.then_some(req));
        }
    }

    #[test]
    fn local_rates_exclude_idle_reset_and_invalid_samples() {
        let old = Stamp { tsc: 100, ticks: 35, active: Some((100, 100)) };
        let now = Stamp { tsc: 2_500_000_100, ticks: 135, active: Some((1_500_100, 1_000_100)) };
        assert_eq!(now.tsc_khz(old), Some(2_500_000));
        assert_eq!(now.per_mille(old), Some(1500));
        for bad in [old, Stamp::default(), Stamp { tsc: 1, ticks: 200, active: None }] {
            assert_eq!(bad.tsc_khz(old), None);
            assert_eq!(bad.per_mille(old), None);
        }
        assert_eq!(Stamp { active: Some((0, 2_000_100)), ..now }.per_mille(old), None);
    }

    #[test]
    fn all_cpu_preflight_rollback_readback_and_firmware_restoration() {
        let original = [0x015500ff10, 0x029000a020, 0x0320007030];
        let hw = original.map(Cell::new);
        let sample = || hw.each_ref().map(|r| Observation { request: Some(r.get()), ..Observation::default() });
        let mut control = Control::<3>::NEW;
        let mut unavailable = sample();
        unavailable[2].request = None;
        assert!(control.change(&unavailable, Some(64), |_, _| unreachable!()).is_err());
        let registers = &hw;
        let run = |fail, foreign| move |changes: &mut [Change], rollback: bool| {
            for (i, (c, register)) in changes.iter_mut().zip(registers).enumerate() {
                let get = || Some(register.get());
                if rollback {
                    if foreign && i == 2 { register.set(123); }
                    c.rollback(get, |v| { register.set(v); true });
                } else {
                    c.apply(get, |v| {
                        if fail && i == 1 { return false; }
                        register.set(v);
                        true
                    });
                }
            }
        };
        control.change(&sample(), Some(64), run(false, false)).unwrap();
        let changed = hw.each_ref().map(Cell::get);
        assert_eq!(changed, [0x014000ff10, 0x024000a020, 0x0340007030]);
        assert!(control.change(&sample(), Some(128), run(true, false)).is_err());
        assert_eq!(hw.each_ref().map(Cell::get), changed);
        assert_eq!(control.current, Some(64));
        control.change(&sample(), Some(192), run(false, false)).unwrap();
        let mut stale = sample();
        stale[2].request = Some(original[2]);
        assert!(control.change(&stale, None, |_, _| unreachable!()).is_err());
        control.change(&sample(), None, run(false, false)).unwrap();
        assert_eq!(hw.each_ref().map(Cell::get), original);
        assert!(control.change(&sample(), Some(64), run(true, true)).is_err());
        assert!(control.uncertain);
        assert_eq!(hw[0].get(), original[0]);
        assert_eq!(hw[2].get(), 123);
        assert!(control.change(&sample(), None, |_, _| unreachable!()).is_err());
        let mut change = Change { before: 12, after: 13, ..Change::default() };
        change.apply(|| Some(12), |_| true);
        assert!(change.written && !change.verified);
        change.rollback(|| Some(12), |_| unreachable!());
        assert!(!change.written);
    }
}
