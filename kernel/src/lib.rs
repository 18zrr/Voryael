//! Voryael kernel.
//!
//! The Rust side is a static library. The assembly entry point in
//! `src/arch/x86_64/startup.s` sets up long mode and calls `kernel_main`.

#![no_std]
#![no_main]

extern crate alloc;

pub mod acpi;
pub mod allocator;
pub mod ata;
mod block;
mod nvme;
mod xhci;
mod touch;
mod clipboard;
mod notifications;
pub mod diagnostics;
mod crash;
mod cpu;
mod wait;
pub mod display;
pub mod e1000;
mod wifi;
pub mod font;
pub mod framebuffer;
pub mod fs;
mod ahci;
#[cfg(feature = "accounts")]
mod setup;
#[cfg(feature = "installed-system")]
mod updater;
pub mod interrupt;
pub mod io;
pub mod keyboard;
pub mod limine;
pub mod logo;
pub mod memory;
mod native;
pub mod net;
pub mod nvidia;
pub mod page_table;
pub mod paging;
pub mod pci;
pub mod process;
pub mod rtc;
pub mod start_menu;
pub mod sync;
mod smp;
mod scheduler;
pub mod syscalls;
pub mod task;
pub mod timer;
mod ui_art;
pub mod usb;
pub mod vga;
pub mod wm;
pub mod mouse;

use core::panic::PanicInfo;

// Image builders can use the host static library on systems without the
// bare-metal target. Its precompiled liballoc includes cleanup landing pads
// even under panic=abort. There is no unwinder in this kernel: if one of
// those paths is ever entered, fail immediately rather than resume execution.
#[cfg(target_os = "linux")]
#[export_name = "_Unwind_Resume"]
extern "C" fn abort_unwind(_: *mut core::ffi::c_void) -> ! {
    unsafe { core::arch::asm!("ud2", options(noreturn, nostack)) }
}

#[cfg(target_os = "linux")]
#[export_name = "rust_eh_personality"]
extern "C" fn abort_personality() -> ! {
    unsafe { core::arch::asm!("ud2", options(noreturn, nostack)) }
}

/// Exercise demand paging after the IDT is live. Kept out-of-line so the
/// compiler cannot hoist the faulting access before interrupt setup.
#[inline(never)]
fn test_demand_page() {
    if limine::is_active() {
        return;
    }
    let page = page_table::DEMAND_VIRT as *mut u32;
    unsafe {
        // First write faults; the handler maps the page and the instruction
        // is retried, so the read below must return the value we wrote.
        core::ptr::write_volatile(page, 0xDEAD_BEEF);
        let value = core::ptr::read_volatile(page);
        diagnostics::puts("[pt] demand page value=");
        diagnostics::put_hex(value as u64);
        diagnostics::puts("\n");
    }
}

/// Rust-side kernel entry point, called from the assembly `_start`.
#[no_mangle]
pub extern "C" fn kernel_main() -> ! {
    diagnostics::init();
    diagnostics::trace::record(diagnostics::trace::Event::Boot, 0);
    // Both entry stubs already map their boot information. Select the
    // visible console before any clear or scroll of the legacy VGA aperture.
    framebuffer::init();
    diagnostics::init_console();
    #[cfg(feature = "installer-media")]
    if !matches!(limine::cmdline(), "installer" | "installer ax211-fw" | "installer safe ax211-fw" | "installer diagnostics") {
        diagnostics::println("Installer boot configuration refused");
        loop { unsafe { core::arch::asm!("cli; hlt"); } }
    }
    #[cfg(feature = "installed-system")]
    if !matches!(limine::cmdline().trim_end().split_once(" disk=").map_or(limine::cmdline(), |(args, target)| {
        if target == "ata" || nvme::valid_target(target) || ahci::valid_target(target) {args} else {""}
    }), "installed browser-app zenapp-document" |
        "installed browser-app zenapp-document ax211-fw" |
        "installed safe browser-app zenapp-document ax211-fw") {
        diagnostics::println("Installed boot configuration refused");
        loop { unsafe { core::arch::asm!("cli; hlt"); } }
    }
    diagnostics::println("Voryael Kernel initialized successfully!");

    let mode = limine::boot_mode();
    diagnostics::puts("[boot] limine active=");
    diagnostics::put_hex(limine::is_active() as u64);
    diagnostics::puts(" mode=");
    diagnostics::println(limine::mode_name(mode));
    diagnostics::puts("[boot] cmdline: ");
    diagnostics::println(limine::cmdline());
    diagnostics::puts(" hhdm=");
    diagnostics::put_hex(limine::hhdm_offset());
    diagnostics::puts("\n");

    page_table::init();
    page_table::init_demand_page();

    if mode == limine::BootMode::Recovery {
        framebuffer::recovery_start();
        diagnostics::println("Voryael recovery console");
        diagnostics::println("Graphical desktop disabled by the boot entry.");
    } else {
        framebuffer::splash_init();
        framebuffer::splash_step("Preparing memory...", 12);
    }

    limine::report_memory_map();
    memory::init_memory_management();
    process::init_process_manager();
    if limine::cmdline().split_ascii_whitespace().any(|arg| arg == "elfcheck") {
        process::check_boot_images();
    }

    if mode != limine::BootMode::Recovery {
        framebuffer::splash_step("Setting up interrupts...", 32);
    }
    #[cfg(feature = "native-run")]
    let app_mode = limine::cmdline().split_ascii_whitespace()
        .any(|s| matches!(s, "voryael-app" | "zenapp"));
    #[cfg(feature = "native-run")]
    let native_run = limine::is_active() && (app_mode || limine::cmdline()
        .split_ascii_whitespace().any(|s| s == "runelf"));
    if limine::is_active() {
        unsafe {
            cpu::install(0);
            page_table::protect::install();
        }
    }
    interrupt::init();
    // The mouse is programmed with interrupts still masked, then IRQ12 is
    // unmasked along with the timer and keyboard.
    mouse::init();
    timer::init();
    // Driver delays rely on the PIT tick counter.
    interrupt::enable_interrupts();

    test_demand_page();

    if mode != limine::BootMode::Recovery {
        framebuffer::splash_step("Detecting hardware...", 58);
    }
    init_platform(mode);
    #[cfg(feature = "installer-media")]
    setup::installer();
    display::init();
    #[cfg(not(feature="installed-system"))]
    net::init();
    nvidia::detect();
    if mode != limine::BootMode::Recovery {
        framebuffer::splash_step("Mounting filesystems...", 84);
    }
    block::init();
    #[cfg(not(any(feature = "installed-system",feature="installer-media")))]
    fs::init();
    #[cfg(feature="installer-media")]
    fs::live().expect("Live RAM volume");
    #[cfg(feature = "installed-system")]
    setup::login();
    if limine::cmdline().split_ascii_whitespace().any(|arg| arg == "panic-test") {
        panic!("redaction-canary");
    }
    if limine::cmdline().split_ascii_whitespace().any(|arg| arg == "exception-test") {
        unsafe { core::arch::asm!("ud2", options(noreturn)); }
    }
    #[cfg(all(feature = "native-run", not(feature = "installed-system")))]
    if limine::is_active() {
        for arg in limine::cmdline().split_ascii_whitespace() {
            match arg {
                "double-fault-test" => {
                    // The private root has no low mappings. Exception delivery
                    // cannot push onto this stack and has to switch to IST1.
                    unsafe { core::arch::asm!("cli", "mov rsp, 4096", "ud2", options(noreturn)); }
                }
                "watchdog-test" => {
                    diagnostics::trace::progress();
                    let start = timer::ticks();
                    while timer::ticks().wrapping_sub(start) < 510 {
                        unsafe { core::arch::asm!("hlt", options(nostack)) }
                    }
                    diagnostics::trace::report();
                }
                _ => {}
            }
        }
    }
    if limine::cmdline().split_ascii_whitespace().any(|arg| arg == "coretest") {
        smp::exercise();
    }
    ata::probe();
    #[cfg(feature = "native-run")]
    if limine::is_active() && limine::cmdline().split_ascii_whitespace().any(|a| a == "ipc-pair") {
        native::ipc::boot();
    } else if native_run {
        native::boot(app_mode);
    }

    if mode == limine::BootMode::Recovery {
        // Keep COM1 as the complete boot log; the on-screen recovery console
        // starts clean so the prompt is not buried under driver messages.
        framebuffer::recovery_clear();
        diagnostics::println("");
        diagnostics::println("Recovery console ready. Type 'help' for commands.");
        diagnostics::puts("recovery> ");
        task::init();
        task::start()
    }

    wm::set_safe_mode(mode == limine::BootMode::Safe);
    #[cfg(feature = "native-run")]
    native::desktop::init();
    wm::init();
    framebuffer::splash_step("Starting desktop...", 100);
    // Hold the finished splash briefly so the boot screen is actually seen.
    let splash_end = timer::ticks() + 80;
    while timer::ticks() < splash_end {
        // The PIT is live. Wait for interrupts instead of burning a CPU for
        // the entire splash, including on single-core machines.
        unsafe { core::arch::asm!("hlt", options(nostack)) }
    }
    diagnostics::println("Voryael: starting scheduler...");

    // Full boot logs stay on COM1 serial; only now is the desktop painted and
    // on-screen console output enabled.
    framebuffer::boot_complete();

    task::init();
    task::start()
}

/// Establish firmware topology and interrupt destinations before any driver
/// asks for MSI, including the installer which can stay in setup indefinitely.
/// Missing/disabled APIC service is a supported polling configuration.
fn init_platform(mode: limine::BootMode) {
    acpi::init();
    smp::init(mode);
    pci::init();
    pci::iommu::init();
    wifi::init();
    usb::detect();
    xhci::init();
    net::discover();
}

/// Minimal compiler-rt shim (no_std bare-metal builds have no libc).
#[no_mangle]
pub unsafe extern "C" fn memcpy(
    destination: *mut core::ffi::c_void,
    source: *const core::ffi::c_void,
    count: usize,
) -> *mut core::ffi::c_void {
    let destination = destination as *mut u8;
    let source = source as *const u8;
    // Word-sized copies keep full-screen compositor blits fast.
    let mut index = 0;
    while index + 8 <= count {
        let word = core::ptr::read_unaligned(source.add(index) as *const u64);
        core::ptr::write_unaligned(destination.add(index) as *mut u64, word);
        index += 8;
    }
    while index < count {
        *destination.add(index) = *source.add(index);
        index += 1;
    }
    destination as *mut core::ffi::c_void
}

/// Overlap-safe copy shim (the compiler emits `memmove` for slice shifts).
#[no_mangle]
pub unsafe extern "C" fn memmove(
    destination: *mut core::ffi::c_void,
    source: *const core::ffi::c_void,
    count: usize,
) -> *mut core::ffi::c_void {
    let destination = destination as *mut u8;
    let source = source as *const u8;
    if (destination as usize) <= (source as usize) {
        let mut index = 0;
        while index + 8 <= count {
            let word = core::ptr::read_unaligned(source.add(index) as *const u64);
            core::ptr::write_unaligned(destination.add(index) as *mut u64, word);
            index += 8;
        }
        while index < count {
            *destination.add(index) = *source.add(index);
            index += 1;
        }
    } else {
        // Copy backwards so an overlapping source is not clobbered.
        let mut index = count;
        while index >= 8 {
            index -= 8;
            let word = core::ptr::read_unaligned(source.add(index) as *const u64);
            core::ptr::write_unaligned(destination.add(index) as *mut u64, word);
        }
        while index > 0 {
            index -= 1;
            *destination.add(index) = *source.add(index);
        }
    }
    destination as *mut core::ffi::c_void
}

/// Byte-compare shim used by core/alloc slice comparisons.
#[no_mangle]
pub unsafe extern "C" fn bcmp(
    left: *const core::ffi::c_void,
    right: *const core::ffi::c_void,
    count: usize,
) -> i32 { memcmp(left,right,count) }

#[no_mangle]
pub unsafe extern "C" fn memcmp(
    left: *const core::ffi::c_void,
    right: *const core::ffi::c_void,
    count: usize,
) -> i32 {
    let left = left as *const u8;
    let right = right as *const u8;
    for index in 0..count {
        if *left.add(index) != *right.add(index) {
            return *left.add(index) as i32 - *right.add(index) as i32;
        }
    }
    0
}

/// Minimal memory-set shim.
#[no_mangle]
pub unsafe extern "C" fn memset(
    destination: *mut core::ffi::c_void,
    value: i32,
    count: usize,
) -> *mut core::ffi::c_void {
    let destination = destination as *mut u8;
    let byte = value as u8;
    let word = u64::from_ne_bytes([byte; 8]);
    let mut index = 0;
    while index + 8 <= count {
        core::ptr::write_unaligned(destination.add(index) as *mut u64, word);
        index += 8;
    }
    while index < count {
        *destination.add(index) = byte;
        index += 1;
    }
    destination as *mut core::ffi::c_void
}

/// Panic handler for the kernel.
#[panic_handler]
fn panic(info: &PanicInfo) -> ! { crash::panic(info) }
