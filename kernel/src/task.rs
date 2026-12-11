//! Cooperative task scheduler with per-task kernel stacks.

use crate::diagnostics;
use crate::keyboard;
use crate::sync::SpinLock;
use crate::timer;

const MAX_TASKS: usize = 3;
pub(crate) const TASK_NAMES: [&str; MAX_TASKS] = ["Shell & desktop", "Network heartbeat", "Idle"];
pub(crate) const IDLE_TASK: usize = 2;
// Filesystem mount alone uses over 17 KiB in the release build, on top of
// the shell history, installer and interrupt frames. Keep room for that
// nested call chain; 16 KiB corrupted neighbouring scheduler state.
const STACK_SIZE: usize = 128 * 1024;

#[repr(align(16))]
struct AlignedStack([u8; STACK_SIZE]);

#[derive(Clone, Copy, PartialEq)]
enum TaskState {
    Ready,
    Terminated,
}

struct Task {
    func: fn(),
    state: TaskState,
    stack: AlignedStack,
}

struct TaskManager {
    tasks: [Task; MAX_TASKS],
    current: usize,
    started: bool,
    runtime: [u64; MAX_TASKS],
    switched_at: u64,
}

// All three tasks execute on the boot CPU. Compare deltas on that CPU;
// TSC units are not instruction counts, wall-clock seconds or CPU frequency.
fn timestamp() -> u64 {
    unsafe {
        core::arch::x86_64::_mm_lfence();
        core::arch::x86_64::_rdtsc()
    }
}

/// Cumulative scheduler residency and live slots, including the current slice.
pub(crate) fn accounting() -> ([u64; MAX_TASKS], [bool; MAX_TASKS]) {
    let manager = TASKS.lock();
    let mut runtime = manager.runtime;
    if manager.started {
        runtime[manager.current] += timestamp().saturating_sub(manager.switched_at);
    }
    (runtime, core::array::from_fn(|i| manager.tasks[i].state == TaskState::Ready))
}

extern "C" {
    pub(crate) fn switch_context(old_rsp: *mut u64, new_rsp: u64);
}

static mut RSPS: [u64; MAX_TASKS] = [0; MAX_TASKS];

static TASKS: SpinLock<TaskManager> = SpinLock::new(TaskManager {
    tasks: [
        Task {
            func: shell_task,
            state: TaskState::Ready,
            stack: AlignedStack([0; STACK_SIZE]),
        },
        Task {
            func: heartbeat_task,
            state: TaskState::Ready,
            stack: AlignedStack([0; STACK_SIZE]),
        },
        Task {
            func: idle_task,
            state: TaskState::Ready,
            stack: AlignedStack([0; STACK_SIZE]),
        },
    ],
    current: 0,
    started: false,
    runtime: [0; MAX_TASKS],
    switched_at: 0,
});

/// Prepare each task's initial context frame.
pub fn init() {
    let manager = TASKS.lock();
    for index in 0..MAX_TASKS {
        let top = manager.tasks[index].stack.0.as_ptr() as usize + STACK_SIZE;
        // Six saved registers plus the return address occupy 56 bytes. An extra
        // 8 bytes makes RSP 8 (mod 16) after the return into task_trampoline,
        // as required by the SysV ABI for aligned SSE stores in task functions.
        let frame = top - 64;
        unsafe {
            for offset in (0..48).step_by(8) {
                *((frame + offset) as *mut u64) = 0;
            }
            *((frame + 48) as *mut u64) = task_trampoline as *const () as usize as u64;
        }
        unsafe { RSPS[index] = frame as u64 };
    }
}

/// Start the first task. This call never returns.
pub fn start() -> ! {
    {
        let mut manager = TASKS.lock();
        manager.switched_at = timestamp();
        manager.started = true;
    }
    let mut discarded_rsp: u64 = 0;
    let first_rsp = unsafe { RSPS[0] };
    unsafe { switch_context(&mut discarded_rsp, first_rsp) }
    loop {
        unsafe { core::arch::asm!("hlt", options(nomem, nostack)) }
    }
}

/// Voluntarily give the CPU to the next runnable task.
pub fn yield_now() {
    let (old, new_rsp) = {
        let mut manager = TASKS.lock();
        if !manager.started {
            return;
        }

        let old = manager.current;
        let mut next = old;
        for step in 1..=MAX_TASKS {
            let candidate = (old + step) % MAX_TASKS;
            if manager.tasks[candidate].state == TaskState::Ready {
                next = candidate;
                break;
            }
        }
        if next == old {
            return;
        }
        let now = timestamp();
        let elapsed = now.saturating_sub(manager.switched_at);
        manager.runtime[old] += elapsed;
        manager.switched_at = now;
        manager.current = next;
        (old, unsafe { RSPS[next] })
        // The guard is dropped here. Switching while holding it would
        // deadlock the incoming task when it locks TASKS.
    };

    unsafe { switch_context(&mut RSPS[old], new_rsp) }
}

extern "C" fn task_trampoline() {
    let func = {
        let manager = TASKS.lock();
        manager.tasks[manager.current].func
    };

    func();

    {
        let mut manager = TASKS.lock();
        let current = manager.current;
        manager.tasks[current].state = TaskState::Terminated;
    }

    loop {
        yield_now();
    }
}

fn put_hex_byte(byte: u8) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    diagnostics::putc(DIGITS[(byte >> 4) as usize]);
    diagnostics::putc(DIGITS[(byte & 0x0F) as usize]);
}

fn print_mac(mac: [u8; 6]) {
    for index in 0..6 {
        if index > 0 {
            diagnostics::puts(":");
        }
        put_hex_byte(mac[index]);
    }
}

fn print_ip(ip: [u8; 4]) {
    for index in 0..4 {
        if index > 0 {
            diagnostics::puts(".");
        }
        diagnostics::put_dec(ip[index] as u64);
    }
}

fn redraw_line(prompt: &str, text: &str) {
    diagnostics::puts("\r");
    for _ in 0..(prompt.len() + text.len() + 2) {
        diagnostics::puts(" ");
    }
    diagnostics::puts("\r");
    diagnostics::puts(prompt);
    diagnostics::puts(text);
}

/// Run a command entered at the shell prompt.
fn execute_command(line: &str, history: &[[u8; 128]], history_len: usize) {
    let line = line.trim();
    if line.is_empty() {
        return;
    }
    let (command, args) = match line.find(' ') {
        Some(index) => (&line[..index], Some(&line[index + 1..])),
        None => (line, None),
    };

    match command {
        #[cfg(feature="installed-system")]
        "run" => if let Err(e)=crate::native::ipc::foreground::run(args.unwrap_or("")){
            diagnostics::println(e);
        },
        #[cfg(feature = "installed-system")]
        "pkg" => diagnostics::println(&crate::updater::run(args.unwrap_or("status"))),
        #[cfg(feature = "installed-system")]
        "logout" => crate::acpi::restart(),
        #[cfg(feature = "installed-system")]
        "lock" => crate::setup::lock(),
        #[cfg(feature = "installed-system")]
        "disks" => { crate::setup::disks(); crate::wm::invalidate(); }
        "help" => {
            diagnostics::println("Available commands:");
            #[cfg(feature="installed-system")]
            diagnostics::println("  run       terminal, code FILE, photos BMP, lua/python/wasm FILE, echo, upper, sample");
            diagnostics::println("  help      show this list");
            #[cfg(feature = "installed-system")]
            diagnostics::println("  pkg       signed package status, list, install and remove");
            diagnostics::println("  keybinds  list keyboard shortcuts by app");
            diagnostics::println("  browser   open the native web browser");
            diagnostics::println("  sysinfo   system overview");
            diagnostics::println("  pci       list PCI devices");
            diagnostics::println("  mem       memory summary");
            diagnostics::println("  net       network status");
            diagnostics::println("  gpu       detected GPU; status, on, extend, left/right, head N, 1x/2x, clear, off");
            diagnostics::println("  tile      on, off, float, gap 0..48, status");
            diagnostics::println("  acpi      ACPI table pointer");
            diagnostics::println("  history   recent commands");
            diagnostics::println("  version   show OS version");
            diagnostics::println("  about     about Voryael");
            diagnostics::println("  echo      print text");
            diagnostics::println("  uptime    seconds since boot");
            diagnostics::println("  clear     clear the screen");
            diagnostics::println("  flip      change display orientation");
            diagnostics::println("  display   show or set WIDTHxHEIGHT");
            diagnostics::println("  pointer   mouse cursor position");
            diagnostics::println("  shutdown  power off Voryael");
            diagnostics::println("  devices   USB reports, NVMe transfers and PCI interrupts");
            diagnostics::println("  nvmecheck read namespace boundaries without writing");
            diagnostics::println("  restart   reboot Voryael");
            diagnostics::println("  date      firmware wall-clock date and time");
            diagnostics::println("  meminfo   memory summary (alias of mem)");
            diagnostics::println("  tasks     kernel task IDs and cumulative TSC time");
            diagnostics::println("  frames    compositor ticks, frames, cursor-only frames and pixels sent");
            diagnostics::println("  ble [scan]   USB HCI status or five-second passive scan");
            diagnostics::println("  pwd       current directory (/)");
            diagnostics::println("  mounts    list mounted paths and permissions");
            diagnostics::println("  ls [path] list a directory");
            diagnostics::println("  mkdir path / touch path   create folder / file");
            diagnostics::println("  cat path  print a file (up to 64 KiB)");
            diagnostics::println("  put path text / rename path basename / rm path / sync path");
            diagnostics::println("F1 opens the Start menu; F12 changes display orientation.");
        }
        "keybinds" => diagnostics::puts(include_str!("../../docs/keybinds.txt")),
        "coretest" => crate::smp::exercise(),
        "frames" => {
            let (ticks, frames, cursor, pixels) = crate::wm::frame_stats();
            for (key, value) in [("ticks=", ticks), (" frames=", frames), (" cursor=", cursor), (" pixels=", pixels)] {
                diagnostics::puts(key);
                diagnostics::put_dec(value);
            }
            diagnostics::puts("\n");
        }
        "browser" => crate::wm::open_browser(),
        "sysinfo" => {
            diagnostics::println(env!("VORYAEL_RELEASE_ASCII"));
            diagnostics::puts("boot: ");
            diagnostics::println(if crate::limine::is_active() { "Limine native" } else { "PVH direct" });
            let (width, height) = crate::framebuffer::dimensions();
            if width != 0 && height != 0 {
                diagnostics::puts("display: ");
                diagnostics::put_dec(width as u64);
                diagnostics::puts("x");
                diagnostics::put_dec(height as u64);
                diagnostics::puts("x32  ");
                diagnostics::puts(crate::display::backend_name());
                diagnostics::puts("\n");
            }
            let (regions, usable) = crate::limine::memory_summary();
            diagnostics::puts("memory: ");
            diagnostics::put_dec(usable / (1024 * 1024));
            diagnostics::puts(" MiB usable in ");
            diagnostics::put_dec(regions);
            diagnostics::println(" regions");
            diagnostics::puts("hddm: ");
            diagnostics::put_hex(crate::limine::hhdm_offset());
            diagnostics::puts("\n");
            diagnostics::puts("mac: ");
            print_mac(crate::e1000::mac());
            diagnostics::puts("  link: ");
            diagnostics::println(if crate::e1000::link_up() { "up" } else { "down" });
        }
        "pci" => crate::pci::scan(),
        "devices" => {
            crate::xhci::report();
            let (reads,writes,flushes)=crate::nvme::counts();
            diagnostics::puts("[nvme] reads/writes/flushes=");
            diagnostics::put_dec(reads);
            diagnostics::puts("/");
            diagnostics::put_dec(writes);
            diagnostics::puts("/");
            diagnostics::put_dec(flushes);
            diagnostics::puts(" IRQs NVMe/xHCI=");
            for counter in &crate::interrupt::DEVICE_IRQS {
                diagnostics::put_dec(counter.load(core::sync::atomic::Ordering::Relaxed) as u64);
                diagnostics::puts(" ");
            }
            diagnostics::puts("\n");
        }
        "nvmecheck" => diagnostics::println(crate::nvme::check().err().unwrap_or("NVMe range and boundary reads passed")),
        "mem" | "meminfo" => {
            let (regions, usable) = crate::limine::memory_summary();
            diagnostics::puts("usable memory: ");
            diagnostics::put_dec(usable / (1024 * 1024));
            diagnostics::puts(" MiB (");
            diagnostics::put_dec(usable);
            diagnostics::puts(" bytes) in ");
            diagnostics::put_dec(regions);
            diagnostics::println(" regions");
        }
        "ble" => {
            if args == Some("scan") {
                if let Err(e) = crate::xhci::bluetooth::scan() { diagnostics::println(e); return; }
            }
            let (state, count, _) = crate::xhci::bluetooth::status();
            diagnostics::puts(state);
            diagnostics::puts("; advertising reports: ");
            diagnostics::put_dec(count.into());
            diagnostics::puts("\n");
        }
        "net" => {
            diagnostics::puts("mac: ");
            print_mac(crate::e1000::mac());
            diagnostics::puts("\nlink: ");
            diagnostics::println(if crate::e1000::link_up() { "up" } else { "down" });
            diagnostics::puts("ip: ");
            print_ip(crate::net::our_ip());
            diagnostics::puts("\ngateway: ");
            print_ip(crate::net::gateway());
            diagnostics::puts("\ndns: ");
            if let Some(ip) = crate::net::primary_dns() {
                print_ip(ip);
            } else {
                diagnostics::puts("not configured");
            }
            diagnostics::puts("\n");
            let wifi = crate::wifi::snapshot();
            diagnostics::puts("Wi-Fi (PCI; no active driver): ");
            diagnostics::println(wifi.adapter);
            diagnostics::puts("AX200 firmware: ");
            diagnostics::println(wifi.firmware);
            diagnostics::puts("AX211 files: ");
            diagnostics::println(wifi.ax211_files);
        }
        "gpu" if args.is_some_and(|s|s.starts_with("intel-")) => {
            diagnostics::println(&crate::display::intel::command(args.unwrap()).unwrap_or_else(alloc::string::String::from));
        }
        "gpu" if args.is_none() => match crate::nvidia::detected() {
            Some(info) => {
                diagnostics::puts("gpu: ");
                diagnostics::println(crate::nvidia::region_name(info.device));
                diagnostics::puts("  device=");
                diagnostics::put_hex(info.device as u64);
                diagnostics::puts(" boot0=");
                diagnostics::put_hex(info.boot0 as u64);
                diagnostics::puts("\n  bar0=");
                diagnostics::put_hex(info.bar0);
                diagnostics::puts("\n");
                diagnostics::println("  detection/probing only - no driver");
            }
            None => diagnostics::println("gpu: no NVIDIA display controller detected"),
        },
        "acpi" => {
            let rsdp = {
                let limine = crate::limine::rsdp_address();
                if limine != 0 { limine } else { crate::framebuffer::mb2_rsdp() }
            };
            if rsdp != 0 {
                diagnostics::puts("acpi rsdp=");
                diagnostics::put_hex(rsdp);
                diagnostics::puts("\n");
            } else {
                diagnostics::println("acpi: no RSDP reported");
            }
        }
        "history" => {
            if history_len == 0 {
                diagnostics::println("history: empty");
            } else {
                for (index, entry) in history.iter().take(history_len).enumerate() {
                    let length = entry.iter().position(|&byte| byte == 0).unwrap_or(entry.len());
                    diagnostics::put_dec(index as u64 + 1);
                    diagnostics::puts("  ");
                    diagnostics::println(core::str::from_utf8(&entry[..length]).unwrap_or(""));
                }
            }
        }
        "version" => diagnostics::println(concat!(env!("VORYAEL_RELEASE_ASCII"), " (x86_64, Limine)")),
        "about" => {
            diagnostics::println("Voryael - an independent x86_64 operating");
            diagnostics::println("system written in Rust and assembly.");
        }
        "echo" => {
            if let Some(text) = args {
                diagnostics::println(text);
            }
        }
        "uptime" => {
            diagnostics::puts("uptime: ");
            diagnostics::put_dec(timer::ticks() / 100);
            diagnostics::println(" s");
        }
        "clear" => diagnostics::clear_screen(),
        "shutdown" | "restart" => {
            if args.is_some() {
                diagnostics::puts("usage: ");
                diagnostics::println(command);
            } else if !crate::wm::prompt_for_unsaved_draft() {
                match command {
                    "shutdown" => crate::acpi::shutdown(),
                    _ => crate::acpi::restart(),
                }
            }
        }
        "date" => {
            if let Some(t) = crate::rtc::now() {
                diagnostics::println(&alloc::format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} (firmware clock)",
                    t.year,t.month,t.day,t.hour,t.minute,t.second));
            } else { diagnostics::println("date: RTC unavailable"); }
        }
        "pwd" => diagnostics::println("/"),
        "tasks" => {
            let (runtime, live) = accounting();
            for (i, name) in TASK_NAMES.iter().enumerate() {
                if live[i] {
                    diagnostics::println(&alloc::format!("task {}: {} | {} TSC ticks", i + 1, name, runtime[i]));
                }
            }
            diagnostics::println(&alloc::format!("Kernel heap bytes: {} / {}", crate::allocator::used(), crate::allocator::HEAP_SIZE));
        }
        "mounts"=>crate::fs::show_mounts(),
        "ls" => match crate::fs::list(args.unwrap_or("").trim()) {
            Ok(entries) => for (name, directory) in entries {
                diagnostics::puts(&name);
                diagnostics::println(if directory { "/" } else { "" });
            },
            Err(e) => diagnostics::println(&alloc::format!("ls: {e}")),
        },
        "mkdir" | "touch" | "cat" | "put" | "rename" | "rm" | "sync" => {
            use voryael_fs::{FsError,vfs::Edit};
            let args=args.unwrap_or("").trim();
            let (path,value)=if matches!(command,"put"|"rename"){args.split_once(' ').unwrap_or((args,""))}else{(args,"")};
            let write=!matches!(command,"cat"|"sync");
            let result = crate::fs::at(path,write,|fs,path| {
                if write && path.is_empty(){return Err(FsError::InvalidPath);}
                match command {
                    "mkdir"=>fs.edit(path,Edit::Mkdir)?,
                    "touch"=>fs.edit(path,Edit::Touch)?,
                    "put"=>fs.edit(path,Edit::Write(value.as_bytes()))?,
                    "rename"=>fs.edit(path,Edit::Rename(value))?,
                    "rm"=>fs.edit(path,Edit::Delete)?,
                    "sync"=>fs.sync()?,
                    _ => {
                        let file=fs.open(path)?;
                        if file.is_directory {return Err(FsError::InvalidPath);}
                        let size=file.size;
                        let data=fs.preview(&file)?;
                        for b in data {
                            diagnostics::putc(if b == b'\n' || b == b'\t' || (32..=126).contains(&b) { b } else { b'.' });
                        }
                        diagnostics::println("");
                        if size > 65536 { diagnostics::println("[cat: output limited to 64 KiB]"); }
                    }
                }
                Ok(())
            });
            if let Err(e) = result { diagnostics::println(&alloc::format!("{command}: {e}")); }
        }
        "flip" => crate::framebuffer::cycle_orientation(),
        "gpu" => diagnostics::println(&crate::display::gpu::command(args.unwrap_or("status")).unwrap_or_else(alloc::string::String::from)),
        "tile" => diagnostics::println(&crate::wm::tiling::command(args.unwrap_or("status"))),
        "display" => match args {
            Some(text) => match crate::display::parse(text) {
                Some((width, height)) => match crate::wm::apply_display(width, height) {
                    Ok(()) => {
                        diagnostics::puts("[display] applied ");
                        diagnostics::put_dec(width as u64);
                        diagnostics::puts("x");
                        diagnostics::put_dec(height as u64);
                        diagnostics::puts("\n");
                    }
                    Err(message) => {
                        diagnostics::puts("[display] ");
                        diagnostics::println(message);
                    }
                },
                None => diagnostics::println("usage: display WIDTHxHEIGHT (for example 1920x1080)"),
            },
            None => {
                let (width, height) = crate::framebuffer::dimensions();
                diagnostics::puts("display: ");
                diagnostics::put_dec(width as u64);
                diagnostics::puts("x");
                diagnostics::put_dec(height as u64);
                diagnostics::puts(" backend=");
                diagnostics::puts(crate::display::backend_name());
                diagnostics::puts("\n");
                diagnostics::println("refresh: controlled by the host display, not the guest");
                diagnostics::println("physical GPUs need a native display driver (not implemented)");
            }
        },
        "pointer" => {
            let (x, y) = crate::mouse::position();
            diagnostics::puts("pointer: ");
            diagnostics::put_dec(x.max(0) as u64);
            diagnostics::puts(",");
            diagnostics::put_dec(y.max(0) as u64);
            diagnostics::puts("\n");
        }
        other => {
            diagnostics::puts("unknown command: ");
            diagnostics::println(other);
            diagnostics::println("Type 'help' for a command list.");
        }
    }
}

/// Interactive line-editing shell over the PS/2 keyboard.
fn shell_task() {
    const CAPACITY: usize = 16;

    diagnostics::println(concat!(env!("VORYAEL_RELEASE_ASCII"), " - interactive shell"));
    diagnostics::println("Type 'help' for available commands.");
    diagnostics::puts("voryael> ");

    let mut line = [0u8; 128];
    let mut length = 0usize;
    let mut history = [[0u8; 128]; CAPACITY];
    let mut history_len = 0usize;
    let mut history_index = 0usize;

    loop {
        keyboard::poll();
        crate::usb::poll();

        // Mouse events drive the window manager.
        macro_rules! dispatch {
            ($action:expr) => { match $action {
                crate::wm::Action::Shutdown => crate::acpi::shutdown(),
                crate::wm::Action::Restart => crate::acpi::restart(),
                #[cfg(feature = "installed-system")]
                crate::wm::Action::Logout => crate::acpi::restart(),
                #[cfg(not(feature = "installed-system"))]
                crate::wm::Action::Logout => {
                    line.fill(0);
                    length=0;
                    history.fill([0;128]);
                    history_len=0;
                    history_index=0;
                    crate::framebuffer::clear_screen();
                    diagnostics::puts("voryael> ");
                }
                crate::wm::Action::Disks => inspect_disks(),
                #[cfg(feature="installed-system")]
                crate::wm::Action::Foreground(app) => if let Err(e)=crate::native::ipc::foreground::run(app){
                    diagnostics::println(e);
                },
                crate::wm::Action::DisplayMode(w,h) => { let _=crate::wm::apply_display(w,h); }
                crate::wm::Action::None => {}
            } };
        }
        dispatch!(crate::wm::pump());
        #[cfg(feature="installed-system")]
        {
            crate::updater::poll();
            if let Some((app,path))=crate::wm::take_selected_app(){
                if let Err(e)=crate::native::ipc::foreground::open_document(app,&path){diagnostics::println(e);}
            }
        }

        while let Some(event) = keyboard::take_event() {
            #[cfg(feature = "installed-system")]
            if event.pressed && event.super_key && event.key == keyboard::Key::Char(b'l') {
                crate::setup::lock();
                continue;
            }
            if !event.pressed {
                crate::wm::browser_key(event);
                continue;
            }
            if crate::wm::welcome_key(event) { continue; }
            if event.key == keyboard::Key::F(10) {
                if !event.repeat { crate::wm::capture_screenshot(); }
                continue;
            }
            if let Some(action) = crate::wm::overlay_key(event) {
                dispatch!(action);
                continue;
            }
            if crate::wm::context_key(event) { continue; }
            if crate::wm::shortcut_help_key(event) { continue; }
            match event.key {
                keyboard::Key::F(1) => {
                    if !event.repeat { crate::wm::toggle_menu(); }
                    continue;
                }
                keyboard::Key::F(3) => {
                    crate::wm::open_control();
                    continue;
                }
                keyboard::Key::F(12) => {
                    crate::framebuffer::cycle_orientation();
                    continue;
                }
                _ => {}
            }

            // While the Start menu is open it owns all keyboard input.
            if crate::start_menu::is_open() {
                dispatch!(crate::wm::menu_key(event));
                continue;
            }

            if event.alt && event.key == keyboard::Key::Tab {
                crate::wm::cycle_window(event.shift);
                continue;
            }
            if event.ctrl && event.alt {
                let action = match event.key {
                    keyboard::Key::Char(b't') => Some("toggle"),
                    keyboard::Key::Char(b'f') => Some("float"),
                    _ => None,
                };
                if let Some(action) = action {
                    if !event.repeat { crate::wm::tiling::command(action); }
                    continue;
                }
                if crate::wm::snap_key(event.key) { continue; }
            }
            if crate::wm::settings_navigation(event) { continue; }
            if crate::wm::monitor_key(event) { continue; }
            if crate::wm::browser_key(event) {
                continue;
            }
            if crate::wm::file_key(event) { continue; }
            if crate::wm::scroll_key(event.key) {
                continue;
            }

            // The Settings custom-resolution field owns typing while active.
            if crate::wm::settings_input_active() {
                if let Some(action) = crate::wm::settings_key(event) {
                    if let crate::wm::Action::DisplayMode(width, height) = action {
                        let _ = crate::wm::apply_display(width, height);
                    }
                }
                continue;
            }

            // Typing belongs to the terminal only while it has focus.
            if !crate::wm::terminal_focused() {
                continue;
            }

            match event.key {
                keyboard::Key::Up => {
                    if history_index > 0 {
                        history_index -= 1;
                        length = 0;
                        while length < line.len() && history[history_index][length] != 0 {
                            length += 1;
                        }
                        line[..length].copy_from_slice(&history[history_index][..length]);
                        redraw_line("voryael> ", core::str::from_utf8(&line[..length]).unwrap_or(""));
                    }
                }
                keyboard::Key::Down => {
                    if history_index + 1 < history_len {
                        history_index += 1;
                        length = 0;
                        while length < line.len() && history[history_index][length] != 0 {
                            length += 1;
                        }
                        line[..length].copy_from_slice(&history[history_index][..length]);
                        redraw_line("voryael> ", core::str::from_utf8(&line[..length]).unwrap_or(""));
                    } else if history_index < history_len {
                        history_index = history_len;
                        length = 0;
                        redraw_line("voryael> ", "");
                    }
                }
                keyboard::Key::PageUp => crate::framebuffer::scroll_lines(10),
                #[cfg(feature="installed-system")]
                keyboard::Key::Tab => {
                    if let Some(prefix)=core::str::from_utf8(&line[..length]).ok().and_then(|s|s.strip_prefix("run ")){
                        if let Some(name)=crate::native::ipc::foreground::complete(prefix){
                            line[4..4+name.len()].copy_from_slice(name.as_bytes());length=4+name.len();
                            redraw_line("voryael> ",core::str::from_utf8(&line[..length]).unwrap());
                        }
                    }
                }
                keyboard::Key::PageDown => crate::framebuffer::scroll_lines(-10),
                keyboard::Key::Enter => {
                    diagnostics::puts("\n");
                    if length > 0 {
                        let command = core::str::from_utf8(&line[..length]).unwrap_or("");
                        let slot = if history_len < CAPACITY {
                            let slot = history_len;
                            history_len += 1;
                            slot
                        } else {
                            for index in 0..CAPACITY - 1 {
                                history[index] = history[index + 1];
                            }
                            CAPACITY - 1
                        };
                        history[slot] = [0u8; 128];
                        history[slot][..length].copy_from_slice(&line[..length]);
                        history_index = history_len;

                        execute_command(command, &history, history_len);
                        length = 0;
                    }
                    diagnostics::puts("voryael> ");
                }
                keyboard::Key::Backspace => {
                    if length > 0 {
                        length -= 1;
                        diagnostics::puts("\x08 \x08");
                    }
                }
                keyboard::Key::Char(b'l') if event.ctrl => crate::framebuffer::clear_screen(),
                keyboard::Key::Char(b'C' | b'c') if event.ctrl && event.shift => {
                    crate::clipboard::set(core::str::from_utf8(&line[..length]).unwrap_or(""));
                }
                keyboard::Key::Char(b'v') if event.ctrl => {
                    let text = crate::clipboard::text();
                    // Never submit clipboard contents as a command. Only the
                    // first line is eligible and it must fit the prompt.
                    let first = text.lines().next().unwrap_or("");
                    if length + first.len() < line.len() {
                        line[length..length + first.len()].copy_from_slice(first.as_bytes());
                        length += first.len();
                        for &b in first.as_bytes() { diagnostics::console_putc(b); }
                    }
                }
                keyboard::Key::Char(b'c') if event.ctrl => {
                    length = 0;
                    diagnostics::println("^C");
                    diagnostics::puts("voryael> ");
                }
                keyboard::Key::Char(other) if (0x20..=0x7E).contains(&other) => {
                    if length + 1 < line.len() {
                        line[length] = other;
                        length += 1;
                        diagnostics::console_putc(other);
                    }
                }
                _ => {}
            }
        }

        crate::wm::tick();
        yield_now();
    }
}

/// Show read-only storage information.
fn inspect_disks() {
    crate::display::gpu::firmware_console();
    crate::mouse::flush_events();
    #[cfg(feature = "installed-system")]
    crate::setup::disks();
    #[cfg(not(feature = "installed-system"))]
    diagnostics::println(&crate::fs::inspect_gpt());
    crate::mouse::flush_events();
    crate::wm::invalidate();
}

/// Keeps the scheduler and NIC alive; tick logs go to COM1 only.
fn heartbeat_task() {
    let mut next = timer::ticks() + 100;
    loop {
        crate::net::poll();
        if timer::ticks() >= next {
            next = timer::ticks() + 100;
            diagnostics::serial_puts("[sched] tick=");
            diagnostics::serial_put_hex(timer::ticks());
            diagnostics::serial_puts("\n");
        }
        yield_now();
    }
}

fn idle_task() {
    loop {
        // IRQs remain enabled; the PIT wakes us within 10 ms for USB polling.
        unsafe { core::arch::asm!("hlt", options(nomem, nostack)); }
        yield_now();
    }
}
