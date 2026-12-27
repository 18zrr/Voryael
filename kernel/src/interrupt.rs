//! Interrupt descriptor table, PIC routing, and exception handling.

use crate::diagnostics;
use crate::io::{inb, outb};
use crate::{keyboard, timer};
pub(crate) mod ioapic;

/// Register state pushed by the assembly stubs before calling the Rust handler.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct InterruptFrame {
    pub rax: u64,
    pub rbx: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rsi: u64,
    pub rdi: u64,
    pub rbp: u64,
    pub r8: u64,
    pub r9: u64,
    pub r10: u64,
    pub r11: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    pub vector: u64,
    pub error_code: u64,
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
}

/// A 64-bit IDT gate (16 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct IdtEntry {
    offset_low: u16,
    selector: u16,
    ist_flags: u16,
    offset_mid: u16,
    offset_high: u32,
    reserved: u32,
}

impl IdtEntry {
    /// Build an interrupt gate. Flags are the high byte of `ist_flags`.
    const fn new(offset: u64, selector: u16, flags: u8) -> Self {
        IdtEntry {
            offset_low: offset as u16,
            selector,
            // Low byte is the IST index (0 = none); flags belong in the high byte.
            ist_flags: (flags as u16) << 8,
            offset_mid: (offset >> 16) as u16,
            offset_high: (offset >> 32) as u32,
            reserved: 0,
        }
    }
}

#[repr(C, packed)]
struct Idtr {
    limit: u16,
    base: u64,
}

/// Boot IDT, immutable after publication. APs load private copies.
pub static mut IDT: [IdtEntry; 256] = [IdtEntry::new(0, 0, 0); 256];
type PrivateIdt = crate::sync::SpinLock<Option<crate::paging::PageRun>>;
static AP_IDTS: [PrivateIdt; crate::cpu::LIMIT - 1] =
    [const { PrivateIdt::new(None) }; crate::cpu::LIMIT - 1];
const _: () = assert!(size_of::<[IdtEntry; 256]>() == crate::paging::PAGE_SIZE);

extern "C" {
    fn isr0();
    fn isr1();
    fn isr2();
    fn isr3();
    fn isr4();
    fn isr5();
    fn isr6();
    fn isr7();
    fn isr8();
    fn isr9();
    fn isr10();
    fn isr11();
    fn isr12();
    fn isr13();
    fn isr14();
    fn isr15();
    fn isr16();
    fn isr17();
    fn isr18();
    fn isr19();
    fn isr20();
    fn isr21();
    fn isr22();
    fn isr23();
    fn isr24();
    fn isr25();
    fn isr26();
    fn isr27();
    fn isr28();
    fn isr29();
    fn isr30();
    fn isr31();
    fn isr32();
    fn isr33();
    fn isr34();
    fn isr35();
    fn isr36();
    fn isr37();
    fn isr38();
    fn isr39();
    fn isr40();
    fn isr41();
    fn isr42();
    fn isr43();
    fn isr44();
    fn isr45();
    fn isr46();
    fn isr47();
    fn isr240();
    fn isr80();
    fn isr81();
    fn isr82();
    fn isr83();
    fn isr241();
    fn isr242();
    fn isr243();
    fn isr244();
    fn isr255();
}

const ISRS: [unsafe extern "C" fn(); 48] = [
    isr0, isr1, isr2, isr3, isr4, isr5, isr6, isr7, isr8, isr9, isr10, isr11, isr12, isr13,
    isr14, isr15, isr16, isr17, isr18, isr19, isr20, isr21, isr22, isr23, isr24, isr25, isr26,
    isr27, isr28, isr29, isr30, isr31, isr32, isr33, isr34, isr35, isr36, isr37, isr38, isr39,
    isr40, isr41, isr42, isr43, isr44, isr45, isr46, isr47,
];

// 0x8E = present, interrupt gate, ring 0.
const GATE_FLAGS: u8 = 0x8E;
// Kernel code selector installed by the boot assembly (PVH/Multiboot2).
const LEGACY_CODE_SELECTOR: u16 = 0x18;

/// Initialise the IDT, remap the PIC, and load the table.
#[allow(static_mut_refs)]
pub fn init() {
    unsafe {
        for entry in IDT.iter_mut() {
            *entry = IdtEntry::new(0, 0, 0);
        }

        let selector = if crate::limine::is_active() {
            8 // CPU-local GDT kernel code selector
        } else {
            LEGACY_CODE_SELECTOR
        };
        for (vector, handler) in ISRS.iter().enumerate() {
            IDT[vector] = IdtEntry::new(*handler as usize as u64, selector, GATE_FLAGS);
        }
        if crate::limine::is_active() {
            IDT[8].ist_flags |= 1; // private emergency stack in this CPU's TSS
        }
        for (vector, handler) in [(240, isr240 as unsafe extern "C" fn()), (241, isr241),
                                   (242, isr242), (243, isr243), (244, isr244), (255, isr255),
                                   (80,isr80), (81,isr81), (82,isr82), (83,isr83)] {
            IDT[vector] = IdtEntry::new(handler as usize as u64, selector, GATE_FLAGS);
        }
        load_idt(0);

        init_pic();
    }

    diagnostics::debug("IDT and PIC initialized");
}

/// BSP only, after boot IDT initialization and before releasing this AP.
/// The supervisor direct map is present in every root. Retain ownership
/// for the lifetime of the CPU, including while it runs userspace.
pub(crate) fn prepare_idt(index: usize) -> bool {
    let Some(page) = crate::paging::PageRun::take(
        crate::paging::PAGE_SIZE, usize::MAX, crate::allocator::RESERVE,
    ) else { return false };
    let mut slot = AP_IDTS[index - 1].lock();
    assert!(slot.is_none());
    // SAFETY: the boot table is immutable by this stage. The freshly
    // allocated, page-aligned run is exclusive and holds exactly one IDT.
    unsafe {
        let dst = page.pointer().cast::<[IdtEntry; 256]>();
        dst.copy_from_nonoverlapping(core::ptr::addr_of!(IDT), 1);
    }
    *slot = Some(page);
    true
}

/// Load after installing this core's GDT, before enabling interrupts.
pub(crate) unsafe fn load_idt(index: usize) {
    let base = if index == 0 {
        core::ptr::addr_of!(IDT) as u64
    } else {
        AP_IDTS[index - 1].lock().as_ref().expect("unprepared AP IDT").pointer() as u64
    };
    let idtr = Idtr { limit: (core::mem::size_of::<[IdtEntry; 256]>() - 1) as u16,
                      base };
    core::arch::asm!("lidt [{}]", in(reg) &idtr, options(nostack));
}

/// Remap the 8259A PIC so IRQs 0-15 map to vectors 32-47.
unsafe fn init_pic() {
    outb(0x20, 0x11); // master: ICW1
    outb(0xA0, 0x11); // slave: ICW1
    outb(0x21, 0x20); // master ICW2: vectors 0x20-0x2F
    outb(0xA1, 0x28); // slave ICW2: vectors 0x28-0x2F
    outb(0x21, 0x04); // ICW3: slave on IRQ2
    outb(0xA1, 0x02);
    outb(0x21, 0x01); // ICW4: 8086 mode
    outb(0xA1, 0x01);
    // Unmask timer (IRQ0), keyboard (IRQ1), the slave cascade (IRQ2) and the
    // PS/2 mouse (IRQ12). Everything else stays masked.
    outb(0x21, 0xF8);
    outb(0xA1, 0xEF);
}

/// Enable maskable interrupts with `sti`.
pub fn enable_interrupts() {
    unsafe { core::arch::asm!("sti", options(nostack)); }
}

/// Disable maskable interrupts with `cli`.
pub fn disable_interrupts() {
    unsafe { core::arch::asm!("cli", options(nostack)); }
}

/// Run `f` with interrupts masked when they were enabled. This makes shared
/// buffers safe to touch from task context: an IRQ cannot preempt the task
/// while it holds a spinlock that the IRQ handler also needs.
pub fn without_interrupts<F, R>(f: F) -> R
where
    F: FnOnce() -> R,
{
    let enabled = interrupts_enabled();
    if enabled {
        disable_interrupts();
    }
    let result = f();
    if enabled {
        enable_interrupts();
    }
    result
}

/// Common Rust interrupt entry point.
#[no_mangle]
pub extern "C" fn rust_interrupt_handler(frame: &mut InterruptFrame) {
    crate::crash::stop_if_fatal();
    if frame.vector >= 32 {
        crate::smp::idle::wake(frame.vector);
        diagnostics::trace::count(diagnostics::trace::Counter::Irq);
    }
    match frame.vector {
        13 => {
            if !crate::smp::frequency::recover(frame) { crate::crash::exception(frame); }
        }
        14 => page_fault(frame),
        0..=31 => crate::crash::exception(frame),
        32 => timer::tick(),
        33 => keyboard::irq(),
        44 => crate::mouse::irq(),
        240..=244 => crate::smp::irq(frame.vector),
        80..=83 => {
            let index = (frame.vector - 80) as usize;
            DEVICE_IRQS[index].fetch_add(1, core::sync::atomic::Ordering::Release);
            if frame.vector == 83 { crate::net::notify(); }
            crate::smp::device_eoi();
            crate::pci::device::notify(index);
        }
        255 => {} // APIC spurious interrupts have no EOI.
        _ => {}
    }

    if (32..48).contains(&frame.vector) {
        eoi(frame.vector);
        if frame.vector == 32 && frame.cs & 3 == 0 {
            crate::task::preempt();
        }
    }
}

/// Acknowledge the active legacy interrupt route, including PIT user traps.
pub(crate) fn eoi(vector: u64) {
    if ioapic::active() {
        crate::smp::device_eoi();
    } else {
        unsafe {
            // Acknowledge the slave first when the IRQ came through it.
            if vector >= 40 {
                outb(0xA0, 0x20);
            }
            outb(0x20, 0x20);
        }
    }
}

pub(crate) static DEVICE_IRQS:[core::sync::atomic::AtomicUsize;4]=
    [const {core::sync::atomic::AtomicUsize::new(0)};4];

/// Hardware pushes the user stack and SS after RFLAGS on a privilege change.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct UserFrame {
    pub regs: InterruptFrame,
    pub sp: u64,
    pub ss: u64,
}

#[no_mangle]
pub extern "C" fn rust_user_interrupt_handler(frame: &mut UserFrame, _fx: &mut crate::cpu::State) {
    crate::crash::stop_if_fatal();
    use diagnostics::trace::{count, record, Counter, Event};
    match frame.regs.vector {
        32 | 242 => count(Counter::Irq),
        v @ 0..=31 => {
            count(Counter::Fault);
            if v != 14 || frame.regs.error_code & !7 != 0 { record(Event::Fault, v as u16); }
        }
        _ => {}
    }
    if crate::native::trap(frame, _fx) {
        return;
    }
    rust_interrupt_handler(&mut frame.regs);
}

/// Page fault: attempt recovery, otherwise report and halt.
fn page_fault(frame: &InterruptFrame) {
    let cr2 = crate::page_table::fault_address();

    if crate::page_table::handle_fault(cr2, frame.error_code) {
        return;
    }
    crate::crash::exception(frame)
}

/// Read the current interrupt flag state (true when interrupts are enabled).
pub fn interrupts_enabled() -> bool {
    let flags: u64;
    unsafe {
        core::arch::asm!("pushfq; pop {}", out(reg) flags);
    }
    flags & (1 << 9) != 0
}

/// Keep the `inb` import used even if future handlers do not need it directly.
#[allow(dead_code)]
fn _read_port(port: u16) -> u8 {
    unsafe { inb(port) }
}
