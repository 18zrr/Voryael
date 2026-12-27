//! BSP task-context sampler. Constants describe firmware declarations;
//! only successful EC samples can be reported as live telemetry.
use super::{aml::{sensors::{Probe, Reading}, Namespace}, ec};
use crate::{diagnostics, io, limine, sync::SpinLock, timer};
use alloc::vec::Vec;
use core::{fmt, sync::atomic::{AtomicU64, Ordering::Relaxed}};

static PROBES: SpinLock<Vec<Probe>> = SpinLock::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(u64::MAX);

struct Controller(u64);

// SAFETY: constructed only after validating both the ECDT and the matching
// namespace. The dedicated 0x62/0x66 protocol has a single owner on CPU 0.
impl ec::Port for Controller {
    fn status(&mut self) -> u8 { unsafe { io::inb(0x66) } }
    fn command_read(&mut self) { unsafe { io::outb(0x66, 0x80) } }
    fn index(&mut self, offset: u8) { unsafe { io::outb(0x62, offset) } }
    fn data(&mut self) -> u8 { unsafe { io::inb(0x62) } }
    fn expired(&mut self) -> bool { timer::ticks().wrapping_sub(self.0) >= 5 }
}

pub(super) fn discover(ns: &Namespace<'_>, ecdt: Option<&[u8]>) {
    let Some(probes) = ns.probes(ecdt) else {
        diagnostics::serial_puts("[power] sensor inventory unavailable\n");
        return;
    };
    if probes.is_empty() { return; }
    let dynamic = probes.iter().filter(|p| p.dynamic).count();
    // EC hardware access remains opt-in pending physical qualification.
    let enabled = dynamic != 0 && limine::is_active()
        && limine::cmdline().split_ascii_whitespace().any(|a| a == "ec-read");
    diagnostics::record(format_args!(
        "[power] AML probes={} EC-backed={dynamic} sampling={enabled}\n", probes.len()), false);
    *PROBES.lock() = probes;
    if enabled { NEXT.store(0, Relaxed); }
}

/// Poll at most once per two seconds. No task owns EC I/O across a yield.
pub(crate) fn poll() {
    let now = timer::ticks();
    if now < NEXT.load(Relaxed) { return; }
    debug_assert_eq!(crate::cpu::slot(), 0);
    let mut list = PROBES.lock();
    let mut reader = ec::Reader::new(Controller(now));
    for probe in list.iter_mut().filter(|p| p.dynamic) {
        probe.refresh(&mut |offset| reader.read(offset));
    }
    if reader.uncertain() {
        NEXT.store(u64::MAX, Relaxed);
        for probe in list.iter_mut().filter(|p| p.dynamic) {
            probe.reading = Reading::Unavailable;
        }
        drop(list);
        diagnostics::serial_puts("[power] EC transaction incomplete; further commands disabled\n");
    } else {
        NEXT.store(now.saturating_add(200), Relaxed);
    }
}

struct Metric(Option<u32>);
impl fmt::Display for Metric {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 { Some(n) => write!(out, "{n}"), None => out.write_str("?") }
    }
}

struct Temperature(Option<i32>);
impl fmt::Display for Temperature {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(n) = self.0 else { return out.write_str("?") };
        let sign = if n < 0 { "-" } else { "" };
        write!(out, "{sign}{}.{:01}C", n.abs() / 10, n.abs() % 10)
    }
}

pub(super) fn report() {
    poll();
    let count = PROBES.lock().len();
    if count == 0 { diagnostics::println("[power] no supported AML sensors"); }
    for i in 0..count {
        let list = PROBES.lock();
        let p = &list[i];
        let source = if p.dynamic { "EC" } else { "firmware" };
        diagnostics::record(format_args!("[power] {} {} ({source}) ", p.label(), p.name()), true);
        match p.reading {
            Reading::Unavailable => diagnostics::println("unavailable"),
            Reading::Absent => diagnostics::println("absent"),
            Reading::Supply(online) => diagnostics::println(if online { "online" } else { "offline" }),
            Reading::Thermal { deci_c, critical } => {
                let warning = if critical.is_some_and(|c| deci_c >= c) { " at critical trip" } else { "" };
                diagnostics::record(format_args!("temperature={} critical={}{warning}\n",
                    Temperature(Some(deci_c)), Temperature(critical)), true);
            }
            Reading::Battery { state, mah, design, full, remaining, percent, rate, millivolts } => {
                let (capacity, power) = match mah {
                    Some(true) => ("mAh", "mA"),
                    Some(false) => ("mWh", "mW"),
                    None => (" units", " units"),
                };
                let activity = match state & 3 { 1 => "discharging", 2 => "charging", _ => "idle" };
                let warning = if state & 4 != 0 { " critical" } else { "" };
                let limit = if state & 8 != 0 { " charge-limited" } else { "" };
                diagnostics::record(format_args!(
                    "{activity}{warning}{limit} {}% remaining={}{capacity} full={}{capacity} design={}{capacity} rate={}{power} voltage={}mV\n",
                    Metric(percent), Metric(remaining), Metric(full), Metric(design), Metric(rate), Metric(millivolts)), true);
            }
        }
    }
}
