//! Fixed ACPI hardware. No AML methods can choose an I/O target or issue
//! commands. The desktop handles fixed button presses outside IRQ context.
use super::fixed::{Decoder, Fixed, Reset};
use crate::{diagnostics, io, pci, sync::SpinLock};

const PRESS: u16 = 1 << 8;

#[derive(Clone, Copy)]
struct Power {
    bank: Option<Fixed>,
    sleep: Option<[u16; 2]>,
    reset: Reset,
}

static POWER: SpinLock<Option<Power>> = SpinLock::new(None);

fn decoder() -> Decoder {
    match pci::read(0, 0, 0, 0) {
        0x1237_8086 if pci::read(0, 1, 3, 0) == 0x7113_8086 =>
            Decoder::Piix4(pci::read(0, 1, 3, 0x40), pci::read(0, 1, 3, 0x80) & 1),
        0x29c0_8086 if pci::read(0, 31, 0, 0) == 0x2918_8086 =>
            Decoder::Ich9(pci::read(0, 31, 0, 0x40), pci::read(0, 31, 0, 0x44) & 128),
        _ => Decoder::Other,
    }
}

pub(super) fn discover(fadt: &[u8], sleep: Option<[u16; 2]>) {
    let reset = Reset::parse(fadt);
    let mut bank = Fixed::parse(fadt, decoder());
    if let Some(p) = bank.as_mut() {
        // SAFETY: Fixed checks lengths, register widths, alignment,
        // addressing and chipset decode. Only PM1_STS and PM1_EN are
        // accessed here. Never clear another owner's W1C status bits.
        unsafe {
            if !enable(*p) {
                bank = None;
            } else if p.button {
                for port in p.events.into_iter().filter(|&x| x != 0) {
                    let mask = io::inw(port + 2);
                    if mask == u16::MAX { p.button = false; break; }
                    io::outw(port, PRESS);
                    io::outw(port + 2, mask | PRESS);
                    if io::inw(port + 2) & PRESS == 0 { p.button = false; break; }
                }
            }
        }
    }
    if let Some(p) = bank {
        diagnostics::record(format_args!(
            "[acpi] PM1 control={:#x} button={} reset={}\n",
            p.controls[0], p.button, if reset.cf9.is_some() { "CF9" }
            else if reset.keyboard { "i8042" } else { "unavailable" }), false);
        if sleep.is_some() { diagnostics::serial_puts("[acpi] firmware S5 power control ready\n"); }
    } else {
        diagnostics::serial_puts("[acpi] fixed power registers unavailable\n");
    }
    *POWER.lock() = Some(Power { bank, sleep, reset });
}

pub(super) fn button_enabled() -> bool {
    POWER.lock().and_then(|p| p.bank).is_some_and(|p| p.button)
}

/// PCI drivers must not claim any part of a live power decoder. Include
/// the chipset-specific registers beyond the fixed ACPI register bank.
pub(crate) fn permits_io(start: u16, length: u16) -> bool {
    let Some(end) = start.checked_add(length.saturating_sub(1)) else { return false };
    let Some(p) = POWER.lock().and_then(|p| p.bank) else { return true };
    let size = match p.decoder { Decoder::Piix4(..) => 64, Decoder::Ich9(..) => 128, _ => 16 };
    p.events.into_iter().filter(|&b| b != 0).all(|b| end < b || start > b.saturating_add(size - 1))
}

pub(crate) fn power_button() -> bool {
    let Some(p) = POWER.lock().and_then(|p| p.bank) else { return false };
    if !p.button { return false; }
    let mut pressed = false;
    for port in p.events.into_iter().filter(|&x| x != 0) {
        let flags = unsafe { io::inw(port) };
        if flags == u16::MAX || flags & PRESS == 0 { continue; }
        if decoder() != p.decoder { return false; }
        unsafe { io::outw(port, PRESS); }
        pressed = true;
    }
    if pressed { diagnostics::serial_puts("[power] fixed power button\n"); }
    pressed
}

unsafe fn enable(p: Fixed) -> bool {
    let current = io::inw(p.controls[0]);
    if current == u16::MAX { return false; }
    if current & 1 != 0 { return true; }
    let Some(command) = p.enable else { return false };
    io::outb(0xb2, command);
    for _ in 0..100_000 {
        let control = io::inw(p.controls[0]);
        if control == u16::MAX { break; }
        if control & 1 != 0 { return true; }
        core::hint::spin_loop();
    }
    false
}

/// Qualified virtual PM blocks use well-known S5 types even when the
/// machine's AML cannot be evaluated. Never probe a list of output ports.
fn virtual_sleep(p: Fixed) -> Option<[u16; 2]> {
    if core::arch::x86_64::__cpuid(1).ecx & (1 << 31) == 0 { return None; }
    match (p.decoder, p.controls) {
        (Decoder::Piix4(..) | Decoder::Ich9(..), [0x604 | 0xb004, 0]) => Some([0, 0]),
        (_, [0x4004, 0]) if pci::read(0, 2, 0, 0) == 0xbeef_80ee => Some([5 << 10, 0]),
        _ => None,
    }
}

pub(super) unsafe fn off() {
    let Some(Power { bank: Some(p), sleep, .. }) = *POWER.lock() else { return };
    if decoder() != p.decoder || !enable(p) { return; }
    let Some(kinds) = sleep.or_else(|| virtual_sleep(p)) else { return };
    let mut values = [0; 2];
    for (i, port) in p.controls.into_iter().enumerate() {
        if port == 0 { continue; }
        let Some(value) = Fixed::sleep_word(io::inw(port), kinds[i]) else { return };
        values[i] = value;
    }
    // Both banks must receive SLP_TYP before either sees SLP_EN.
    for enable in [0, 1 << 13] {
        for (port, value) in p.controls.into_iter().zip(values) {
            if port != 0 { io::outw(port, value | enable); }
        }
    }
}

pub(super) unsafe fn reset() {
    let policy = POWER.lock().map_or(Reset { cf9: None, keyboard: true }, |p| p.reset);
    if let Some(value) = policy.cf9 {
        io::outb(0xcf9, value);
        for _ in 0..100_000 { core::hint::spin_loop(); }
    }
    if policy.keyboard {
        for _ in 0..100_000 {
            let status = io::inb(0x64);
            if status == u8::MAX { break; }
            if status & 2 == 0 {
                io::outb(0x64, 0xfe);
                break;
            }
            core::hint::spin_loop();
        }
    }
    if policy.cf9.is_some() || !matches!(decoder(), Decoder::Other) {
        io::outb(0xcf9, 0x06);
    }
}
