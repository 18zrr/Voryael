//! Linux/x86-64 CPU mask and topology calls. The executor uses the same
//! hard masks and migration rules as the native ABI.
use super::*;

/// PRIO_PROCESS names a TID. A group or UID can only name this isolated
/// launch. Validate the entire selection before changing any queue weight.
pub(super) fn priority(threads: &mut [Thread], cur: usize, f: &InterruptFrame) -> i64 {
    let who = f.rsi as u32;
    let target = match f.rdi as i32 {
        0 => Some(if who == 0 { threads[cur].id } else { u64::from(who) }),
        1 if who <= 1 => None,
        2 if who == 0 || i64::from(who) == crate::native::identity() => None,
        1 | 2 => return -3,
        _ => return -22,
    };
    let selected = |t: &Thread| t.run.is_some() && target.is_none_or(|id| id == t.id);
    let mut best = None;
    let requested = (f.rdx as i32).clamp(-20, 19);
    for t in threads.iter().filter(|t| selected(t)) {
        let nice = t.compat.as_ref().unwrap().nice;
        if f.rax == 141 && requested < i32::from(nice) { return -13; }
        best = Some(nice.min(best.unwrap_or(19)));
    }
    let Some(best) = best else { return -3 };
    // The raw x86-64 ABI encodes the most favourable result as 20 - nice.
    if f.rax == 140 { return 20 - i64::from(best); }
    for t in threads.iter_mut().filter(|t| selected(t)) {
        t.compat.as_mut().unwrap().nice = requested as u8;
        t.run().entity.nice(requested as u8);
    }
    0
}

pub(super) fn affinity(s: &mut Space, threads: &mut [Thread], cur: usize, f: &InterruptFrame) -> i64 {
    let target = if f.rdi == 0 { cur } else {
        let Some(i) = threads.iter().position(|t| t.run.is_some() && t.id == f.rdi)
            else { return -3 };
        i
    };
    let run = threads[target].run();
    if f.rax == 204 {
        if f.rsi < 8 || f.rsi % 8 != 0 { return -22; }
        return if s.write(f.rdx, &(run.affinity as u64).to_ne_bytes()).is_ok() { 8 } else { -14 };
    }
    let len = f.rsi.min(4) as usize;
    let Some(bytes) = s.data(f.rdx, len) else { return -14 };
    let mut mask = [0; 4];
    mask[..len].copy_from_slice(bytes);
    match smp::affinity(u32::from_ne_bytes(mask).into()) {
        Ok(mask) => { run.affinity = mask; 0 }
        Err(e) => e,
    }
}

pub(super) fn getcpu(s: &mut Space, cpu: u64, node: u64, origin: u32) -> i64 {
    if [cpu, node].iter().any(|&p| p != 0 && !s.valid(p, 4, true)) { return -14; }
    for p in [cpu, node] {
        if p != 0 && s.prime_output(p, 4).is_err() { return -12; }
    }
    if cpu != 0 && s.write(cpu, &origin.to_ne_bytes()).is_err() { return -14; }
    if node != 0 && s.write(node, &0u32.to_ne_bytes()).is_err() { return -14; }
    0
}
