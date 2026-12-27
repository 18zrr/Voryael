//! BSP-owned administrative Ethernet transitions. The logical interface,
//! socket handles and routing policy survive a stopped controller. Only
//! the hardware owner can release its DMA queues.
use super::{diagnostics, e1000, pci, virtio, Box, NetDevice, NETWORK};
use crate::{allocator::try_box_with, cpu, sync::SpinLock};
use alloc::vec::Vec;
use pci::device::{Function, Identity, Result};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Binding(Identity);

impl Binding {
    pub(super) fn identify(function: Function, ids: u32, class: u32) -> Option<Self> {
        // Modern VirtIO-Net, 82540EM, 82545EM, 82544GC, 82543GC and 82574L.
        if class >> 16 != 0x0200 || !matches!(ids, 0x1000_1af4 | 0x1041_1af4 |
            0x100e_8086 | 0x100f_8086 | 0x100c_8086 | 0x1004_8086 | 0x10d3_8086)
        {
            return None;
        }
        let device = Identity::read(function)?;
        (device.ids == ids && device.class == class).then_some(Self(device))
    }

    pub(super) fn present(self) -> bool {
        self.0.present()
    }

    pub(super) fn probe(self, mac: Option<[u8; 6]>) -> Result<Box<dyn NetDevice>> {
        if !self.present() { return Err("Ethernet function changed"); }
        const OOM: &str = "network allocation failed";
        let f = self.0.function;
        if self.0.ids as u16 == 0x1af4 {
            Ok(try_box_with(OOM, || virtio::Virtio::probe(f, mac))?)
        } else {
            Ok(try_box_with(OOM, || e1000::Controller::probe(f, self.0.ids == 0x10d3_8086, mac))?)
        }
    }

    /// Do not clear the master bit of a different device at the same BDF.
    fn offline(self) -> bool {
        self.0.drain()
    }
}

// Only failed, quiescent boot candidates go on this list. A live or
// administratively disabled interface keeps its single logical owner.
static RETRY: SpinLock<Vec<Binding>> = SpinLock::new(Vec::new());

pub(crate) fn automatic() -> bool { NETWORK.lock().automatic }

fn owner(dev: Function) -> Option<(usize, Binding, bool, bool)> {
    NETWORK.lock().interfaces.iter().find_map(|n| {
        let binding = n.nic.wired?;
        (binding.0.function == dev).then_some((n.id, binding, n.nic.removed, n.enabled))
    })
}

/// Reuse exactly the original layout on a previously owned slot. Never
/// redirect an existing logical NIC or process handle to a different model.
pub(crate) fn returning(dev: Function, ids: u32, class: u32, subsystem: u32) -> Result<Option<[u32; 6]>> {
    let saved = match owner(dev) {
        Some((_, _, false, _)) => return Err("slot is still owned"),
        Some((_, binding, true, _)) => Some(binding),
        None => RETRY.lock().iter().find(|b| b.0.function == dev).copied(),
    };
    let Some(Binding(b)) = saved else { return Ok(None) };
    if (b.ids, b.class, b.subsystem) != (ids, class, subsystem) {
        return Err("Ethernet identity changed");
    }
    Ok(Some(b.bars))
}

pub(crate) fn insert(function: Function, ids: u32, class: u32, subsystem: u32, bars: [u32; 6]) -> Result<()> {
    let binding = Binding(Identity { function, ids, class, subsystem, bars });
    if !binding.present() { return Err("Ethernet identity changed after assignment"); }
    if let Some((id, old, removed, enabled)) = owner(function) {
        if !removed || old != binding { return Err("Ethernet owner changed"); }
        NETWORK.lock().interfaces[id].nic.removed = false;
        if enabled {
            if let Err(e) = set(id, true) {
                NETWORK.lock().interfaces[id].enabled = false;
                return Err(e);
            }
        }
        diagnostics::record(format_args!("[net] {id} controller returned, enabled={enabled}\n"), false);
        return Ok(());
    }
    RETRY.lock().retain(|old| *old != binding);
    attach(binding)
}

/// Stop the hardware before the platform acknowledges physical removal.
/// Preserve administrative policy independently of the temporary link loss.
pub(crate) fn remove(dev: Function) -> Result<bool> {
    if let Some((id, binding, removed, enabled)) = owner(dev) {
        if removed && !binding.present() { return Ok(false); }
        set(id, false)?;
        if !binding.offline() { return Err("cannot confirm retired Ethernet controller"); }
        let mut m = NETWORK.lock();
        let n = &mut m.interfaces[id];
        n.nic.removed = true;
        n.enabled = enabled;
        m.select();
        return Ok(true);
    }
    let pending = RETRY.lock().iter().find(|b| b.0.function == dev).copied();
    if let Some(binding) = pending {
        if !binding.present() { return Ok(false); }
        if !binding.offline() { return Err("pending Ethernet controller not quiescent"); }
        return Ok(true);
    }
    Ok(false)
}

pub(super) fn attach(binding: Binding) -> Result<()> {
    let result = super::register(Some(binding), || binding.probe(None));
    if let Err(reason) = result {
        let Function(b, s, f) = binding.0.function;
        diagnostics::record(format_args!("[net] {b:02x}:{s:02x}.{f} {reason}\n"), false);
        crate::allocator::reclaim();
        if !binding.offline() { return Err("Cannot confirm offline Ethernet device"); }
        let mut retry = RETRY.lock();
        retry.try_reserve(1).map_err(|_| "No Ethernet retry storage")?;
        retry.push(binding);
    }
    Ok(())
}

/// Retry an owner-requested admission once per failed candidate. Process
/// any new ACPI events separately, after returning the retry list.
pub(super) fn rescan() -> Result<()> {
    if !NETWORK.lock().automatic { return Err("Ethernet disabled"); }
    let mut pending = core::mem::take(&mut *RETRY.lock());
    pending.retain(|binding| {
        if !binding.present() { return true; }
        match super::register(Some(*binding), || binding.probe(None)) {
            Ok(()) => false,
            Err(reason) => {
                let Function(b,s,f) = binding.0.function;
                diagnostics::record(format_args!("[net] {b:02x}:{s:02x}.{f} retry: {reason}\n"), false);
                crate::allocator::reclaim();
                if binding.offline() { return true; }
                diagnostics::serial_puts("[net] Ethernet admission suspended: state uncertain\n");
                false
            }
        }
    });
    *RETRY.lock() = pending;
    pci::hotplug::service(true);
    let count = RETRY.lock().len();
    diagnostics::record(format_args!("[net] pending admissions={count}\n"), false);
    Ok(())
}

pub(super) fn set_all(enabled: bool) -> Result<()> {
    let count = {
        let mut m = NETWORK.lock();
        m.automatic = enabled;
        m.interfaces.len()
    };
    let mut result = Ok(());
    for id in 0..count {
        let wired = {
            let mut m = NETWORK.lock();
            if m.interfaces[id].nic.removed {
                m.interfaces[id].enabled = enabled;
                continue;
            }
            m.interfaces[id].nic.wired.is_some()
        };
        if wired {
            // A fault on one controller must not prevent stopping the rest.
            if let Err(e) = set(id, enabled) { result = Err(e); }
        }
    }
    result
}

/// Only controllers that were both active and administratively enabled
/// may be restarted. Keep the logical NIC, priority and addressing policy.
pub(crate) struct Suspended(Vec<usize>);

impl Suspended {
    /// Resume independently: a changed or failed controller stays down.
    pub(crate) fn resume(self) -> usize {
        let mut failed = 0;
        for id in self.0 {
            if let Err(e) = set(id, true) {
                diagnostics::record(format_args!("[net] {id} resume: {e}\n"), false);
                failed += 1;
            }
        }
        failed
    }
}

/// Retire Ethernet DMA using the same controller fences as `net down`.
/// The desktop is the sole publisher and hotplug is deferred until resume.
pub(crate) fn suspend() -> Result<Suspended> {
    let mut stopped = Suspended(Vec::new());
    let n = {
        let m = NETWORK.lock();
        if m.interfaces.iter().any(|n| n.nic.quarantine.is_some()) {
            return Err("unconfirmed Ethernet DMA ownership");
        }
        let n = m.interfaces.len();
        stopped.0.try_reserve_exact(n).map_err(|_| "no Ethernet resume storage")?;
        n
    };
    for id in 0..n {
        let enabled = {
            let m = NETWORK.lock();
            let n = &m.interfaces[id];
            if n.nic.wired.is_none() || n.nic.removed || n.nic.device.is_none() { continue; }
            n.enabled
        };
        if let Err(e) = set(id, false) {
            stopped.resume();
            return Err(e);
        }
        if enabled { stopped.0.push(id); }
    }
    Ok(stopped)
}

pub(super) fn set(id: usize, enabled: bool) -> Result<()> {
    // Keep the sole BSP publisher pinned across the transition, but release
    // NETWORK before polling registers, allocating or invalidating mappings.
    let _pin = cpu::Pin::new();
    assert_eq!(cpu::slot(), 0);
    let mut m = NETWORK.lock();
    let n = m.interfaces.get_mut(id).ok_or("Interface not found")?;
    let Some(binding) = n.nic.wired else {
        // The wireless station has a separate firmware and radio owner.
        n.enabled = enabled;
        return Ok(());
    };
    if n.nic.quarantine.is_some() { return Err("Ethernet DMA ownership uncertain; restart required"); }
    if n.nic.removed && enabled { return Err("Ethernet controller removed"); }
    if enabled {
        if n.nic.device.is_some() {
            n.enabled = true;
            return Ok(());
        }
        let mac = n.nic.mac;
        drop(m);
        let device = match binding.probe(Some(mac)) {
            Ok(d) => d,
            Err(e) => {
                // No driver queue has been enabled on an allocation failure.
                // Recheck identity before attempting any configuration write.
                binding.offline();
                return Err(e);
            }
        };
        let mut m = NETWORK.lock();
        let n = &mut m.interfaces[id];
        n.nic.device = Some(device);
        n.enabled = true;
        drop(m);
        diagnostics::record(format_args!("[net] {id} controller restarted\n"), false);
        return Ok(());
    }

    n.enabled = false;
    let Some(mut device) = n.nic.device.take() else { return Ok(()) };
    let was_up = core::mem::take(&mut n.carrier);
    n.reset();
    n.connecting = false;
    if m.legacy == Some(id) { m.legacy = None; }
    m.select();
    drop(m);
    if was_up { diagnostics::record(format_args!("[net] {id} link down\n"), false); }
    let stopped = if binding.0.memory_enabled() {
        device.shutdown().and_then(|_| {
            if binding.present() { Ok(()) } else { Err("Ethernet function changed during reset") }
        })
    } else {
        // A disabled decoder prevents a reset acknowledgement, but the
        // original function can still fence its PCI transactions. Retain
        // the queues in either case. A different function is left alone.
        binding.offline();
        Err("Ethernet function changed before reset")
    };
    if let Err(e) = stopped {
        NETWORK.lock().interfaces[id].nic.quarantine = Some(device);
        diagnostics::record(format_args!("[net] {id} DMA retained: {e}\n"), false);
        return Err(e);
    }
    drop(device);
    diagnostics::record(format_args!("[net] {id} controller stopped, DMA retired\n"), false);
    Ok(())
}
