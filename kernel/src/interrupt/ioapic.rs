//! Migrate PIT and PS/2 together. Leave firmware routes outside this set
//! alone. The boot CPU is the only writer of IOREGSEL/IOWIN.
use crate::{acpi::madt::Topology, diagnostics, io::outb, pci::device, smp, timer};
use core::sync::atomic::{AtomicBool, Ordering::*};

static ACTIVE: AtomicBool = AtomicBool::new(false);
const MASK: u32 = 1 << 16;

pub(super) fn active() -> bool { ACTIVE.load(Acquire) }

pub(crate) fn init(topology: &Topology) {
    let (Some(phys), Some(dest)) = (topology.io, smp::message_destination()) else { return };
    if dest == 255 || phys < 0xf000_0000 || phys & 4095 != 0
        || crate::limine::cmdline().split_ascii_whitespace().any(|a| a == "noioapic") {
        return;
    }
    // SAFETY: checksum-checked MADT, dedicated aligned register aperture.
    let Ok(regs) = (unsafe { device::map(crate::pci::aperture::Owner::IoApic, phys.into(), 4096) })
        else { return };
    let read = |r| { regs.put(0, r); regs.get(16) };
    let write = |r, v| { regs.put(0, r); regs.put(16, v); };
    let last = (read(1) >> 16) & 255;
    if !(12..=119).contains(&last) { return; }
    let mut routes = [(0, 0, 0, 0); 3];
    for (i, irq) in [0, 1, 12].into_iter().enumerate() {
        let (gsi, flags) = topology.isa[irq];
        if gsi > last { return; }
        let reg = 16 + 2 * gsi;
        if routes[..i].iter().any(|r| r.0 == reg) { return; }
        let old = read(reg);
        if old & MASK == 0 { return; }
        let polarity = u32::from(flags & 3 == 3) << 13;
        let trigger = u32::from(flags & 12 == 12) << 15;
        routes[i] = (reg, old, read(reg + 1), polarity | trigger | (32 + irq as u32));
    }
    super::without_interrupts(|| unsafe {
        outb(0x21, 255);
        outb(0xa1, 255);
        ACTIVE.store(true, Release);
        for (reg, _, _, low) in routes {
            write(reg + 1, u32::from(dest) << 24);
            write(reg, low);
        }
    });
    // A bad firmware override must not leave the kernel without deadlines.
    // Require two edges to exclude an already pending interrupt from the PIC.
    let start = timer::ticks();
    for _ in 0..10_000_000 {
        if timer::ticks().wrapping_sub(start) >= 2 {
            diagnostics::serial_puts("[irq] IOAPIC PIT + PS/2\n");
            return;
        }
        core::hint::spin_loop();
    }
    super::without_interrupts(|| unsafe {
        for (reg, low, high, _) in routes {
            write(reg, low);
            write(reg + 1, high);
        }
        ACTIVE.store(false, Release);
        outb(0x21, 0xf8);
        outb(0xa1, 0xef);
    });
    diagnostics::serial_puts("[irq] restored PIC after IOAPIC timeout\n");
}
