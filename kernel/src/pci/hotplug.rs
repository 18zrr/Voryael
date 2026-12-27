//! QEMU PIIX4, segment zero, root-bus single-function Ethernet. The BSP
//! handles a latched GPE in task context. No probing or teardown in an ISR.
use super::{aperture::Owner, device::{Function, Result}, mmio, read, read16, registry, slot::{Bars, Model, STRIDE},
            write, write16};
use crate::{acpi, cpu, diagnostics, io, limine, net::ethernet, sync::SpinLock};
use alloc::vec::Vec;

const GPE: u16 = 0xafe0;
const UP: u16 = 0xae00;
const DOWN: u16 = 0xae04;
const EJECT: u16 = 0xae08;
const REMOVABLE: u16 = 0xae0c;
const SELECT: u16 = 0xae10;

struct Bus {
    slots: u32,
    occupied: u32,
    first: u32,
    pending: u32,
    refused: u32,
    firmware: Vec<Layout>,
    assigned: u32,
}

static BUS: SpinLock<Option<Bus>> = SpinLock::new(None);

#[derive(PartialEq, Eq)]
struct Layout {
    dev: Function,
    ids: u32,
    class: u32,
    subsystem: u32,
    bars: Bars,
    rom: u32,
}

impl Layout {
    fn read(slot: u8, function: u8) -> Self {
        let config = |off| read(0, slot, function, off);
        Self {
            dev: Function(0, slot, function),
            ids: config(0), class: config(8), subsystem: config(0x2c),
            bars: core::array::from_fn(|i| config(16 + 4 * i as u8)),
            rom: config(0x30) & !0x7ff,
        }
    }
}

impl Bus {
    /// The root window is reserved at boot. Revalidate *other* functions
    /// before every assignment, including unclaimed BARs that never needed
    /// a CPU mapping. Never probe a peer's size or change its command bits.
    fn unchanged(&self, slot: u8) -> bool {
        for s in 0..32 {
            if s == slot || read(0, s, 0, 0) as u16 == 0xffff { continue; }
            let multi = read(0, s, 0, 12) & (1 << 23) != 0;
            for f in 0..if multi { 8 } else { 1 } {
                if read(0, s, f, 0) as u16 == 0xffff { continue; }
                if read(0, s, f, 12) >> 16 & 127 != 0 { return false; }
                let current = Layout::read(s, f);
                if self.firmware.binary_search_by_key(&current.dev, |l| l.dev)
                    .is_ok_and(|i| self.firmware[i] == current) { continue; }
                // A vacant slot can receive another unconfigured card in the
                // same GPE. It must not be decoding or capable of DMA.
                if read16(0, s, f, 4) & 7 == 0 && read(0, s, f, 0x30) & 1 == 0 { continue; }
                if multi || self.assigned & (1 << s) == 0 || current.rom != 0 { return false; }
                let Some(model) = Model::identify(current.ids, current.class, current.subsystem)
                    else { return false };
                if current.bars != model.at(self.first + u32::from(s) * STRIDE) { return false; }
            }
        }
        true
    }
}

/// Carve one immutable low window from the root bridge's DWordMemory
/// resource, below every firmware decoder. Never size-probe a live BAR or
/// steal any type of bootloader memory, including reserved descriptors.
fn aperture(hp: acpi::Hotplug) -> Option<Bus> {
    let first = hp.first.checked_next_multiple_of(STRIDE)?;
    let end = first.checked_add(32 * STRIDE)?;
    if end > hp.end { return None; }
    for entry in limine::map_entries()? {
        let e = entry?;
        if e.base < end as u64 && e.base.checked_add(e.length)? > first as u64 { return None; }
    }
    let mut occupied = 0;
    let mut slots = hp.slots;
    let mut firmware = Vec::new();
    for s in 0..32 {
        if read(0, s, 0, 0) as u16 == 0xffff { continue; }
        occupied |= 1 << s;
        let multi = read(0, s, 0, 12) & (1 << 23) != 0;
        if multi { slots &= !(1 << s); }
        for f in 0..if multi { 8 } else { 1 } {
            if read(0, s, f, 0) as u16 == 0xffff { continue; }
            if read(0, s, f, 12) >> 16 & 127 != 0 || read(0, s, f, 8) >> 16 == 0x0604 {
                return None;
            }
            let mut off = 0x10;
            while off < 0x28 {
                let low = read(0, s, f, off);
                off += 4;
                if low & 1 != 0 { continue; }
                let high = match low & 6 {
                    0 => 0,
                    4 if off < 0x28 => { off += 4; read(0, s, f, off - 4) }
                    _ => return None,
                };
                let base = ((high as u64) << 32) | (low & !15) as u64;
                if base != 0 && base < end as u64 { return None; }
            }
            let rom = read(0, s, f, 0x30) & !0x7ff;
            if rom != 0 && rom < end { return None; }
            firmware.try_reserve(1).ok()?;
            firmware.push(Layout::read(s, f));
        }
    }
    Some(Bus { first, slots, occupied, pending: 0, refused: 0, firmware, assigned: 0 })
}

pub(crate) fn init() {
    let Some(hp) = acpi::pci_hotplug() else { return };
    if !limine::is_active() || core::arch::x86_64::__cpuid(1).ecx & (1 << 31) == 0
        || read(0, 0, 0, 0) != 0x1237_8086 || read(0, 1, 0, 0) != 0x7000_8086
        || read(0, 1, 3, 0) != 0x7113_8086 || super::iommu::active() { return; }
    let Some(mut bus) = aperture(hp) else {
        diagnostics::serial_puts("[pcihp] root resources unavailable\n");
        return;
    };
    // SAFETY: chipset, protocol, ports and bus selector were independently
    // checked. Never enable the SCI or change any other GPE's enable bit.
    unsafe {
        io::outl(SELECT, 0);
        if io::inl(SELECT) != 0 { return; }
        bus.slots &= io::inl(REMOVABLE);
    }
    if bus.slots == 0 { return; }
    diagnostics::record(format_args!("[pcihp] PIIX4 slots={:#010x} base={:#x}\n",
                        bus.slots, bus.first), false);
    *BUS.lock() = Some(bus);
}

fn bars(slot: u8) -> Bars { core::array::from_fn(|i| read(0, slot, 0, 16 + 4 * i as u8)) }
fn program(slot: u8, values: Bars) {
    for (i, v) in values.into_iter().enumerate() { write(0, slot, 0, 16 + 4 * i as u8, v); }
}

fn endpoint(s: u8) -> Result<(u32, u32, u32, Model)> {
    let ids = read(0, s, 0, 0);
    let class = read(0, s, 0, 8);
    let sub = read(0, s, 0, 0x2c);
    if read(0, s, 0, 12) >> 16 & 255 != 0
        || (1..8).any(|f| read(0, s, f, 0) as u16 != 0xffff) {
        return Err("unavailable or multifunction slot");
    }
    let model = Model::identify(ids, class, sub).ok_or("unsupported Ethernet identity")?;
    Ok((ids, class, sub, model))
}

fn insert(bus: &mut Bus, slot: u8) -> Result<()> {
    let dev = Function(0, slot, 0);
    let identity @ (ids, class, sub, model) = endpoint(slot)?;
    let previous = ethernet::returning(dev, ids, class, sub)?;
    if previous.is_none() && bus.occupied & (1 << slot) != 0 {
        return Err("slot reserved at boot");
    }
    let expected = previous.unwrap_or_else(|| model.at(bus.first + slot as u32 * STRIDE));
    if read(0, slot, 0, 0x30) & 1 != 0 || !model.permits(expected, |i, base, size| {
        mmio::available(Owner::Bar(u16::from(slot) << 3, i), base, size)
    }) {
        return Err("invalid assigned resource");
    }
    if !bus.unchanged(slot) { return Err("peer resources changed"); }
    let original = bars(slot);
    let cmd = read16(0, slot, 0, 4);
    if cmd & 7 != 0 || original != model.blank() { return Err("device is not unassigned"); }
    // Memory, port and bus-master decode stay off during the entire probe.
    // The device is newly inserted and has never been lent to a driver.
    program(slot, [!0; 6]);
    let masks = bars(slot);
    program(slot, original);
    if masks != model.masks() || bars(slot) != original || endpoint(slot)? != identity
        || read16(0, slot, 0, 4) != cmd { return Err("BAR sizing failed"); }
    program(slot, expected);
    if bars(slot) != expected || endpoint(slot)? != identity || read16(0, slot, 0, 4) != cmd {
        if endpoint(slot) == Ok(identity) && read16(0, slot, 0, 4) == cmd { program(slot, original); }
        return Err("BAR assignment failed");
    }
    if !registry::admit(dev, ids, class) {
        program(slot, original);
        return Err("driver registration refused");
    }
    if bus.occupied & (1 << slot) == 0 { bus.assigned |= 1 << slot; }
    ethernet::insert(dev, ids, class, sub, expected)
}

fn remove(slot: u8) -> Result<()> {
    let dev = Function(0, slot, 0);
    // The software owner detaches from the stack and confirms DMA retirement
    // first. An identity change on a live controller quarantines its storage.
    let owned = ethernet::remove(dev)?;
    let identity @ (_, _, _, model) = endpoint(slot)?;
    let command = read16(0, slot, 0, 4);
    if command & 4 != 0 || (!owned && (command & 7 != 0 || bars(slot) != model.blank())) {
        return Err("unconfirmed device ownership");
    }
    if owned {
        write16(0, slot, 0, 4, command & !7);
        if read16(0, slot, 0, 4) & 7 != 0 || endpoint(slot)? != identity {
            return Err("decoder disable failed");
        }
    }
    let bit = 1u32 << slot;
    // SAFETY: only the task that owns this transaction selects the bus.
    // Recheck the outstanding device_del request immediately before eject.
    unsafe {
        if io::inl(SELECT) != 0 || io::inl(REMOVABLE) & io::inl(DOWN) & bit == 0 {
            return Err("withdrawn eject request");
        }
        io::outl(EJECT, bit);
    }
    if read(0, slot, 0, 0) as u16 != 0xffff { return Err("eject not confirmed"); }
    registry::removed(dev);
    Ok(())
}

/// The desktop owner polls latched GPE.1 at most every ten PIT ticks.
/// A manual rescan can retry admission after an administrator enables
/// Ethernet. Installed systems require owner approval for new interfaces.
pub(crate) fn service(rescan: bool) {
    let pin = cpu::Pin::new();
    let Some(mut bus) = BUS.lock().take() else { return };
    let mut changed = false;
    // SAFETY: access is gated by init(); acknowledge only the PCI bit,
    // before consuming the read-to-clear insertion mask. A simultaneous
    // later edge stays pending. Removal remains latched until EJ0.
    if rescan || unsafe { io::inb(GPE) } & 2 != 0 {
        let (up, down) = unsafe {
            io::outb(GPE, 2);
            io::outl(SELECT, 0);
            let eligible = bus.slots & io::inl(REMOVABLE);
            (io::inl(UP) & eligible, io::inl(DOWN) & eligible)
        };
        bus.pending = (bus.pending | up) & !down;
        bus.refused &= down;
        let mut ejects = if rescan { down } else { down & !bus.refused };
        while ejects != 0 {
            let s = ejects.trailing_zeros() as u8;
            ejects &= ejects - 1;
            match remove(s) {
                Ok(()) => {
                    bus.assigned &= !(1 << s);
                    bus.refused &= !(1 << s);
                    diagnostics::record(format_args!("[pcihp] 00:{s:02x}.0 ejected\n"), false);
                }
                Err(e) => {
                    bus.refused |= 1 << s;
                    diagnostics::record(format_args!("[pcihp] 00:{s:02x}.0 eject refused: {e}\n"), false);
                }
            }
            changed = true;
        }
    }
    if bus.pending != 0 && (rescan || !cfg!(feature = "accounts")) && ethernet::automatic() {
        while bus.pending != 0 {
            let s = bus.pending.trailing_zeros() as u8;
            bus.pending &= bus.pending - 1;
            match insert(&mut bus, s) {
                Ok(()) => diagnostics::record(format_args!("[pcihp] 00:{s:02x}.0 assigned\n"), false),
                Err(e) => diagnostics::record(format_args!("[pcihp] 00:{s:02x}.0 insert refused: {e}\n"), false),
            }
            changed = true;
        }
    }
    *BUS.lock() = Some(bus);
    drop(pin);
    if changed { crate::allocator::reclaim(); }
}
