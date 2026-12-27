//! Firmware discovery from validated boot memory, before driver startup.
use crate::{diagnostics, legacy, limine, sync::SpinLock};
use core::sync::atomic::{AtomicBool, Ordering};

mod power;
mod fixed;
mod inventory;
mod tables;
mod aml;
mod ec;
mod monitor;
pub(crate) use monitor::poll as poll_sensors;
pub(crate) use aml::Hotplug;
static HOTPLUG: SpinLock<Option<Hotplug>> = SpinLock::new(None);

pub(crate) fn pci_hotplug() -> Option<Hotplug> { *HOTPLUG.lock() }
pub(crate) use power::{permits_io, power_button};
pub(crate) mod madt;
static SYSTEM: SpinLock<Option<inventory::Inventory>> = SpinLock::new(None);
static REGIONS: SpinLock<Option<tables::Regions>> = SpinLock::new(None);
static HAS_ROOT: AtomicBool = AtomicBool::new(false);

pub(crate) fn has_root() -> bool { HAS_ROOT.load(Ordering::Acquire) }

pub(crate) fn permits_mmio(claim: crate::pci::aperture::Claim) -> bool {
    REGIONS.lock().as_ref().is_some_and(|m| m.spans().all(|r| {
        claim.permits(r.start, r.end - r.start, 2)
    }))
}

pub(crate) fn sensors() {
    monitor::report();
    let data = *SYSTEM.lock();
    match data {
        None => diagnostics::println("[power] no SMBIOS inventory"),
        Some(i) => {
            diagnostics::record(format_args!(
                "[power] batteries={} first known design mWh={:?} thermal probes={} nominal 0.1C={:?}\n",
                i.batteries, i.design_mwh, i.probes, i.nominal_deci_c), true);
        }
    }
    if let Some(margin) = crate::smp::frequency::margin() {
        diagnostics::record(format_args!("[power] BSP thermal margin {margin} C\n"), true);
    }
}

/// Software suspend-to-idle (S0), entered only at a desktop command
/// boundary. No firmware sleep control, loss of RAM or device power state
/// is assumed. The desktop stops publishing work until the wake completes.
pub(crate) fn suspend(touch: &mut Option<crate::touch::Touch>, before_lock: impl FnOnce())
    -> Result<(), &'static str>
{
    use crate::{display::gpu, framebuffer, keyboard, mouse, net, smp, task, touch::Touch, usb, wm};
    #[cfg(feature = "accounts")]
    if !crate::setup::session_owner() { return Err("only the owner can suspend"); }
    if !wm::initialized() { return Err("requires the graphical desktop"); }
    crate::wifi::check_suspend()?;
    usb::check_suspend()?;
    crate::xhci::check_suspend()?;
    crate::nvme::check_suspend()?;
    crate::ahci::check_suspend()?;
    // A prior unconfirmed reset is sticky. Do not disconnect unrelated
    // peers on each subsequent attempt to suspend.
    Touch::check_suspend()?;
    gpu::check_suspend()?;
    #[cfg(feature = "native-run")]
    smp::drain();
    if !wm::flush_preferences() { return Err("preferences save failed"); }
    let synced = crate::fs::sync_writable().map_err(|_| "filesystem sync failed")?;
    let network = net::ethernet::suspend()?;
    let contacts = match Touch::suspend(touch) {
        Ok(previous) => previous,
        Err(e) => {
            network.resume();
            return Err(e);
        }
    };
    let mut resume_contacts = || {
        if let Err(e) = Touch::resume(touch, contacts) {
            diagnostics::record(format_args!("[power] touch unavailable: {e}\n"), false);
        }
    };
    let display = match gpu::suspend() {
        Ok(d) => d,
        Err(e) => {
            resume_contacts();
            network.resume();
            return Err(e);
        }
    };
    // Admission has succeeded. Rejected requests preserve the caller's
    // running applications; no result may be published after account lock.
    before_lock();
    let sleep = || {
        usb::poll();
        keyboard::isolate(true);
        mouse::isolate();
        framebuffer::clear(0);
        let mut next_check = 0;
        let mut polls = 0u64;
        let ((source, wakes), ticks) = task::standby(|| {
            let button = if power::button_enabled() { ",power" } else { "" };
            diagnostics::record(format_args!(
                "[power] suspend-to-idle S0 synced={synced} PIT=20Hz wake=Esc{button}\n"), false);
            let mut wakes = 0u64;
            loop {
                diagnostics::trace::progress();
                if power_button() { break ("power", wakes); }
                if usb::poll_standby(&mut next_check) {
                    polls = polls.saturating_add(1);
                }
                while let Some(e) = keyboard::take_event() {
                    if e.key == keyboard::Key::Escape && e.pressed && !e.repeat {
                        return ("keyboard", wakes);
                    }
                }
                task::park(smp::idle::Reason::Input, keyboard::pending);
                wakes = wakes.saturating_add(1);
            }
        });
        usb::poll();
        keyboard::flush();
        mouse::isolate();
        diagnostics::record(format_args!("[power] S0 USB polls={polls}\n"), false);
        diagnostics::record(format_args!(
            "[power] wake={source} ticks={ticks} waits={wakes} PIT=100Hz\n"), false);
    };
    #[cfg(feature = "installed-system")]
    crate::setup::lock_during(sleep);
    #[cfg(not(feature = "installed-system"))]
    sleep();
    let failed = network.resume();
    resume_contacts();
    if let Err(e) = display.resume() {
        diagnostics::record(format_args!("[power] firmware display: {e}\n"), true);
    }
    wm::invalidate();
    wm::render_now();
    diagnostics::record(format_args!("[power] resumed S0; Ethernet failures={failed}\n"), true);
    Ok(())
}

/// Finish admitted disk transactions before retiring mounts and hardware.
/// The desktop on CPU 0 is the only publisher of new deferred work here.
fn quiesce(touch: Option<crate::touch::Touch>) {
    #[cfg(feature = "installed-system")]
    crate::wm::stop_layout();
    #[cfg(feature = "native-run")]
    crate::smp::drain();
    crate::smp::frequency::restore();
    crate::wm::flush_preferences();
    // Both setup and the desktop transfer their single input owner here.
    // Terminal power paths do not unwind local destructors.
    drop(touch);
    crate::display::gpu::firmware_console();
    crate::net::shutdown();
    crate::fs::shutdown();
    crate::nvme::shutdown();
    crate::ahci::shutdown();
    crate::usb::shutdown();
    crate::xhci::shutdown();
}

/// Power down only through a validated PM register bank.
pub(crate) fn shutdown(touch: Option<crate::touch::Touch>) -> ! {
    quiesce(touch);
    diagnostics::println("Shutting down Voryael. You may turn off the computer.");
    crate::wm::render_now();
    unsafe {
        core::arch::asm!("cli");
        power::off();
        loop { core::arch::asm!("hlt"); }
    }
}

/// Apply the same controller fences before requesting a firmware reset.
pub(crate) fn restart(touch: Option<crate::touch::Touch>) -> ! {
    quiesce(touch);
    diagnostics::println("Restarting Voryael.");
    unsafe {
        core::arch::asm!("cli");
        power::reset();
        loop { core::arch::asm!("hlt"); }
    }
}

fn read(base: u64, len: usize) -> Option<&'static [u8]> {
    if !REGIONS.lock().as_ref()?.allows(base, len) { return None; }
    let address = limine::hhdm_offset().checked_add(base)?;
    address.checked_add(len as u64)?;
    // SAFETY: the reserved bytes are fully within the identity map or
    // revision-zero direct map. They stay excluded from the allocator
    // and device windows. Only immutable firmware tables are read here.
    Some(unsafe { core::slice::from_raw_parts(address as *const u8, len) })
}

fn root_at(base: u64) -> Option<tables::Root> {
    let first = read(base, 20)?;
    if !first.starts_with(b"RSD PTR ") { return None; }
    tables::Root::parse(if first[15] >= 2 { read(base, 36)? } else { first })
}

fn root() -> Option<tables::Root> {
    if limine::is_active() {
        return root_at(limine::rsdp_address().checked_sub(limine::hhdm_offset())?);
    }
    // Multiboot2 ACPI tags contain an inline copy, never an address.
    for kind in [15, 14] {
        if let Some(tag) = legacy::tag(kind) {
            return tables::Root::parse(tag.get(8..)?);
        }
    }
    if let Some(base) = legacy::rsdp() { return root_at(base); }
    // PVH may leave the RSDP field zero. Only scan E820-authorized bytes
    // in the BIOS and extended data regions, excluding the VGA aperture.
    (0xe0000..0x100000).chain(0x80000..0xa0000).step_by(16).find_map(root_at)
}

pub fn init() {
    *REGIONS.lock() = if limine::is_active() {
        limine::map_entries().and_then(|entries| tables::Regions::parse(entries.map(|item| {
            item.map(|e| (e.base, e.length, e.entry_type))
        })))
    } else {
        legacy::memory_map().and_then(|(data, stride)| tables::Regions::e820(data, stride))
    };
    if limine::is_active() {
        *SYSTEM.lock() = limine::smbios(read).and_then(inventory::parse);
    }
    let Some(root) = root() else {
        diagnostics::debug("ACPI: no valid RSDP in firmware memory");
        return;
    };
    let Some(directory) = root.directory(read) else {
        diagnostics::debug("ACPI: invalid firmware directory");
        return;
    };
    HAS_ROOT.store(true, Ordering::Release);
    // A Limine firmware pointer also reveals the randomized direct map.
    diagnostics::puts("[acpi] RSDP validated rev=");
    diagnostics::put_hex(root.revision as u64);
    diagnostics::puts("\n");
    let find = |name| directory.find(name, read);
    if let Some(topology) = find(b"APIC").and_then(madt::parse) {
        madt::install(topology);
    }
    if limine::is_active() {
        crate::timer::discover(find(b"HPET"));
        crate::pci::iommu::discover(find(b"DMAR"), find(b"IVRS"));
    }
    if let Some(fadt) = find(b"FACP") {
        let namespace = definitions(fadt, &directory);
        if let Some(ns) = &namespace {
            let (blocks, objects) = ns.counts();
            diagnostics::record(format_args!(
                "[acpi] AML blocks={blocks} objects={objects} S3={} S4={} S5={}\n",
                ns.sleep(b"_S3_").is_some(), ns.sleep(b"_S4_").is_some(),
                ns.sleep(b"_S5_").is_some()), false);
            if let Some(hp) = ns.pci_hotplug(fadt) {
                diagnostics::record(format_args!(
                    "[acpi] PCIHP root slots={:#010x} window={:#x}..{:#x}\n",
                    hp.slots, hp.first, hp.end), false);
                *HOTPLUG.lock() = Some(hp);
            }
            monitor::discover(ns, find(b"ECDT"));
        } else {
            diagnostics::serial_puts("[acpi] unsupported or invalid AML; power objects unavailable\n");
        }
        power::discover(fadt, namespace.as_ref().and_then(|ns| ns.sleep(b"_S5_")));
    }
}

fn definitions(fadt: &[u8], directory: &tables::Directory<'static>) -> Option<aml::Namespace<'static>> {
    let base = tables::quad(fadt, 140).filter(|&p| p != 0)
        .or_else(|| tables::word(fadt, 40).map(u64::from))?;
    let dsdt = tables::table(base, b"DSDT", read)?;
    let mut ns = aml::Namespace::new(dsdt[8], &dsdt[36..])?;
    directory.extensions(read, |data| ns.load(data))?;
    Some(ns)
}
