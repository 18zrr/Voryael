//! Timer-preemptible desktop tasks with per-task kernel stacks.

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

type AlignedStack = crate::page_table::protect::Stack<STACK_SIZE>;

#[derive(Clone, Copy, PartialEq)]
enum TaskState {
    Ready,
    Terminated,
}

struct Task {
    func: fn(),
    state: TaskState,
}

struct TaskManager {
    tasks: [Task; MAX_TASKS],
    current: usize,
    started: bool,
    runtime: [u64; MAX_TASKS],
    switched_at: u64,
    queue: crate::scheduler::Queue<MAX_TASKS>,
    yielded: u32,
}

// All three tasks execute on the boot CPU. Compare deltas on that CPU;
// TSC units are not instruction counts, wall-clock seconds or CPU frequency.
pub(crate) fn timestamp() -> u64 {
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
    (
        runtime,
        core::array::from_fn(|i| manager.tasks[i].state == TaskState::Ready),
    )
}

extern "C" {
    pub(crate) fn switch_context(old_rsp: *mut u64, new_rsp: u64);
}

static mut RSPS: [u64; MAX_TASKS] = [0; MAX_TASKS];
// Stack bytes are live Rust call frames and must never be covered by an
// exclusive borrow of scheduler metadata.
static mut STACKS: [AlignedStack; MAX_TASKS] =
    [const { AlignedStack::EMPTY }; MAX_TASKS];

pub(crate) fn stack_guards() -> [usize; MAX_TASKS] {
    core::array::from_fn(|i| unsafe { core::ptr::addr_of!(STACKS[i]) as usize })
}

static TASKS: SpinLock<TaskManager> = SpinLock::new(TaskManager {
    tasks: [
        Task {
            func: shell_task,
            state: TaskState::Ready,
        },
        Task {
            func: heartbeat_task,
            state: TaskState::Ready,
        },
        Task {
            func: idle_task,
            state: TaskState::Ready,
        },
    ],
    current: 0,
    started: false,
    runtime: [0; MAX_TASKS],
    switched_at: 0,
    queue: crate::scheduler::Queue::new(),
    yielded: 0,
});

/// Prepare each task's initial context frame.
pub fn init() {
    for index in 0..MAX_TASKS {
        let top = unsafe { core::ptr::addr_of_mut!(STACKS[index].bytes) as usize + STACK_SIZE };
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
    crate::interrupt::disable_interrupts();
    {
        let mut manager = TASKS.lock();
        let now = timestamp();
        manager.switched_at = now;
        manager.queue.resume(now);
        manager.started = true;
    }
    let mut discarded_rsp: u64 = 0;
    let first_rsp = unsafe { RSPS[0] };
    unsafe { switch_context(&mut discarded_rsp, first_rsp) }
    loop {
        unsafe { core::arch::asm!("hlt", options(nomem, nostack)) }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Schedule {
    Wait,
    #[cfg(feature = "installed-system")]
    Ready,
    Preempt,
}

/// This task has exhausted its work for the current pass.
pub fn yield_now() {
    relinquish(Schedule::Wait);
}

#[cfg(feature = "installed-system")]
fn yield_desktop(foreground: &crate::native::ipc::foreground::Foreground) {
    relinquish(if foreground.runnable() { Schedule::Ready } else { Schedule::Wait });
}

fn relinquish(reason: Schedule) {
    if crate::cpu::pinned() || !crate::interrupt::interrupts_enabled() {
        debug_assert!(false, "yield in atomic context");
        return;
    }
    crate::interrupt::without_interrupts(|| schedule(reason));
}

/// Called after EOI with IF clear. Never suspend a lock holder, a pending
/// ticket, or the native broker while a foreign CR3 is installed.
pub(crate) fn preempt() {
    if !crate::cpu::pinned() && crate::cpu::slot() == 0 {
        schedule(Schedule::Preempt);
    }
}

fn schedule(reason: Schedule) {
    let (old, new_rsp) = {
        let mut manager = TASKS.lock();
        if !manager.started {
            return;
        }

        let old = manager.current;
        if old == IDLE_TASK && reason == Schedule::Preempt { return; }
        // A runnable broker finished a bounded turn. Open another fair
        // election including the heartbeat, without making idle eligible.
        if reason != Schedule::Wait || old == IDLE_TASK {
            manager.yielded = 0;
        } else {
            manager.yielded |= 1 << old;
        }
        let ready = (0..IDLE_TASK).fold(0u32, |mask, i|
            mask | (u32::from(manager.tasks[i].state == TaskState::Ready) << i));
        let runnable = ready & !manager.yielded;
        let now = timestamp();
        let next = manager.queue.pick_at(old, runnable, now).unwrap_or(IDLE_TASK);
        if next == old {
            return;
        }
        let elapsed = now.saturating_sub(manager.switched_at);
        manager.runtime[old] += elapsed;
        manager.switched_at = now;
        manager.current = next;
        diagnostics::trace::count(diagnostics::trace::Counter::Switch);
        if reason == Schedule::Preempt {
            diagnostics::trace::record(diagnostics::trace::Event::Switch, next as u16);
        }
        (old, unsafe { RSPS[next] })
        // The guard is dropped here. Switching while holding it would
        // deadlock the incoming task when it locks TASKS.
    };

    unsafe { switch_context(core::ptr::addr_of_mut!(RSPS[old]), new_rsp) }
}

extern "C" fn task_trampoline() {
    crate::interrupt::enable_interrupts();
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
    diagnostics::console_putc(DIGITS[(byte >> 4) as usize]);
    diagnostics::console_putc(DIGITS[(byte & 0x0F) as usize]);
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
fn execute_command(line: &str, history: &[[u8; 128]], history_len: usize,
                   touch: &mut Option<crate::touch::Touch>,
                   #[cfg(feature = "installed-system")]
                   foreground: &mut crate::native::ipc::foreground::Foreground) {
    let line = line.trim();
    if line.is_empty() {
        return;
    }
    let (command, args) = match line.find(' ') {
        Some(index) => (&line[..index], Some(&line[index + 1..])),
        None => (line, None),
    };

    match command {
        #[cfg(feature = "installed-system")]
        "run" => {
            if let Err(e) = foreground.launch(args.unwrap_or(""), true) {
                diagnostics::println(e);
            }
        }
        #[cfg(feature = "installed-system")]
        "bg" | "jobs" | "fg" | "wait" | "stop" | "cont" | "kill" | "weight" | "affinity" => {
            if let Err(e) = foreground.job_command(command, args.unwrap_or("")) {
                diagnostics::println(e);
            }
        }
        #[cfg(feature = "installed-system")]
        "pkg" if args==Some("repository") && crate::setup::session_owner() => {
            if let Some(url)=crate::updater::REPOSITORY{
                crate::wm::navigate(url);
            }else{diagnostics::println("No provisioned HTTPS repository")}
        }
        #[cfg(feature="installed-system")]
        "pkg" => diagnostics::println(&crate::updater::run(args.unwrap_or("status"))),
        #[cfg(feature = "installed-system")]
        "logout" => {
            foreground.end_jobs();
            crate::acpi::restart(touch.take());
        }
        #[cfg(feature = "installed-system")]
        "lock" => {
            foreground.end_jobs();
            crate::setup::lock(touch);
        }
        #[cfg(feature = "installed-system")]
        "disks" => {
            crate::setup::disks();
            crate::wm::invalidate();
        }
        "help" => {
            diagnostics::println("Available commands:");
            #[cfg(feature="installed-system")]
            diagnostics::println("  run       terminal, code FILE, photos BMP, lua/python/wasm FILE, echo, upper, sample");
            #[cfg(feature="installed-system")]
            diagnostics::println("  bg [--paused] PIPELINE; jobs; fg/wait/stop/cont/kill GROUP");
            #[cfg(feature="installed-system")]
            diagnostics::println("  weight GROUP 64..4096; affinity GROUP CPU-MASK (decimal)");
            diagnostics::println("  help      show this list");
            #[cfg(feature = "installed-system")]
            diagnostics::println("  pkg       signed package status, list, install and remove");
            diagnostics::println("  keybinds  list keyboard shortcuts by app");
            diagnostics::println("  browser   open the native web browser");
            diagnostics::println("  sysinfo   system overview");
            diagnostics::println("  pci       list PCI devices");
            diagnostics::println("  mem       memory summary");
            diagnostics::println("  net       network status");
            diagnostics::println("  net list | dhcp ID | static ID IP/PREFIX GW DNS | priority ID N");
            diagnostics::println("  wifi scan | list | join | save | saved | forget | disconnect | off");
            diagnostics::println("  ping | nslookup | traceroute | http | https HOST");
            diagnostics::println("  gpu       status, on, extend, left/right, head N, 1x/2x, clear, blit, verify, 2d, off");
            diagnostics::println("  tile      on, off, float, gap 0..48, status");
            diagnostics::println("  acpi      firmware tables and power support");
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
            diagnostics::println("  suspend   suspend to idle; wake with Esc or the power button");
            diagnostics::println("  devices   USB reports, NVMe transfers and PCI interrupts");
            diagnostics::println("  nvmecheck read namespace boundaries without writing");
            diagnostics::println("  restart   reboot Voryael");
            diagnostics::println("  date      firmware wall-clock date and time");
            diagnostics::println("  meminfo   memory summary (alias of mem)");
            diagnostics::println("  tasks     kernel task IDs and cumulative TSC time");
            diagnostics::println("  kstats    per-CPU counters and recent kernel trace on serial");
            diagnostics::println("  cpustat   processor topology, halt time and wake sources");
            diagnostics::println("  cpufreq   sample CPU rates; performance, balanced, efficiency, restore");
            diagnostics::println(
                "  frames    compositor ticks, frames, cursor-only frames and pixels sent",
            );
            diagnostics::println("  ble [scan]   USB HCI status or five-second passive scan");
            diagnostics::println("  pwd       current directory (/)");
            diagnostics::println("  mounts    list mounted paths and permissions");
            diagnostics::println("  fsinfo    show filesystem information for a path");
            diagnostics::println("  fscheck   check ext4 metadata without repair");
            diagnostics::println("  chmod PATH MODE | link PATH NAME | symlink PATH NAME");
            diagnostics::println("  umount    sync and detach an external mount");
            diagnostics::println("  ls [path] list a directory");
            diagnostics::println("  mkdir path / touch path   create folder / file");
            diagnostics::println("  cat path  print a file (up to 64 KiB)");
            diagnostics::println("  put path text / rename path basename / rm path / sync path");
            diagnostics::println("F1 opens the Start menu; F12 changes display orientation.");
        }
        "keybinds" => diagnostics::puts(include_str!("../../docs/keybinds.txt")),
        "coretest" => crate::smp::exercise(),
        "cpustat" => crate::smp::idle::report(),
        "cpufreq" => crate::smp::frequency::command(args),
        "frames" => {
            let (ticks, frames, cursor, pixels, blinks) = crate::wm::frame_stats();
            let [n, median, p95, p99] = crate::wm::render_times();
            diagnostics::record(format_args!(
                "scene ticks (10ms) n={n} p50={median} p95={p95} p99={p99}\n"
            ), true);
            for (key, value) in [
                ("ticks=", ticks),
                (" frames=", frames),
                (" cursor=", cursor),
                (" pixels=", pixels),
                (" blinks=", blinks),
            ] {
                diagnostics::puts(key);
                diagnostics::put_dec(value);
            }
            diagnostics::puts("\n");
        }
        "browser" => crate::wm::open_browser(),
        "sysinfo" => {
            diagnostics::println(env!("VORYAEL_RELEASE_ASCII"));
            diagnostics::puts("boot: ");
            diagnostics::println(if crate::limine::is_active() {
                "Limine native"
            } else {
                "PVH direct"
            });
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
            diagnostics::puts("mac: ");
            print_mac(crate::net::mac());
            diagnostics::puts("  link: ");
            diagnostics::println(if crate::net::link_up() {
                "up"
            } else {
                "down"
            });
        }
        "pci" => crate::pci::scan(),
        "devices" => {
            crate::pci::registry::report();
            crate::pci::iommu::report();
            crate::usb::report();
            crate::xhci::report();
            diagnostics::record(format_args!(
                "[input] pointer buttons={} HID LEDs={}\n",
                crate::mouse::buttons(), keyboard::led_mask()
            ), true);
            let (reads, writes, flushes) = crate::nvme::counts();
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
            diagnostics::puts("waits/IRQs ");
            for index in 0..2 {
                let (sleeps, irqs) = crate::pci::device::wait_counts(index);
                diagnostics::put_dec(sleeps);
                diagnostics::puts("/");
                diagnostics::put_dec(irqs);
                diagnostics::puts(" ");
            }
            diagnostics::puts("AP wake IPIs=");
            diagnostics::put_dec(crate::pci::device::forwarded(0));
            diagnostics::puts("/");
            diagnostics::put_dec(crate::pci::device::forwarded(1));
            diagnostics::puts("\n");
        }
        "nvmecheck" => diagnostics::println(
            crate::nvme::check()
                .err()
                .unwrap_or("NVMe range and boundary reads passed"),
        ),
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
                if let Err(e) = crate::xhci::bluetooth::scan() {
                    diagnostics::println(e);
                    return;
                }
            }
            let (state, count, _) = crate::xhci::bluetooth::status();
            diagnostics::puts(state);
            diagnostics::puts("; advertising reports: ");
            diagnostics::put_dec(count.into());
            diagnostics::puts("\n");
        }
        "net" if args.is_none() => {
            diagnostics::puts("mac: ");
            print_mac(crate::net::mac());
            diagnostics::puts("\nlink: ");
            diagnostics::println(if crate::net::link_up() {
                "up"
            } else {
                "down"
            });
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
            match crate::net::tools::interfaces() {
                Ok(text) => diagnostics::puts(&text),
                Err(e) => diagnostics::println(e),
            }
            diagnostics::puts("Wi-Fi (PCI): ");
            diagnostics::println(wifi.adapter);
            diagnostics::println(&crate::wifi::status());
            diagnostics::puts("AX200 firmware: ");
            diagnostics::println(wifi.firmware);
            diagnostics::puts("AX211 files: ");
            diagnostics::println(wifi.ax211_files);
        }
        "net"|"wifi"|"ping"|"nslookup"|"traceroute"|"http"|"https"=>{
            match crate::net::tools::command(command,args.unwrap_or("").trim()){
                Ok(s)=>diagnostics::println(&s),Err(e)=>diagnostics::println(e),
            }
        }
        "gpu" if args.is_some_and(|s| s.starts_with("intel-")) => {
            diagnostics::println(
                &crate::display::intel::command(args.unwrap())
                    .unwrap_or_else(alloc::string::String::from),
            );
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
            crate::acpi::sensors();
            if crate::acpi::has_root() {
                diagnostics::println("acpi: RSDP reported");
            } else {
                diagnostics::println("acpi: no RSDP reported");
            }
        }
        "history" => {
            if history_len == 0 {
                diagnostics::println("history: empty");
            } else {
                for (index, entry) in history.iter().take(history_len).enumerate() {
                    let length = entry
                        .iter()
                        .position(|&byte| byte == 0)
                        .unwrap_or(entry.len());
                    diagnostics::put_dec(index as u64 + 1);
                    diagnostics::puts("  ");
                    diagnostics::println(core::str::from_utf8(&entry[..length]).unwrap_or(""));
                }
            }
        }
        "version" => {
            diagnostics::println(concat!(env!("VORYAEL_RELEASE_ASCII"), " (x86_64, Limine)"))
        }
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
        "suspend" if args.is_some() => diagnostics::println("usage: suspend"),
        "suspend" => if let Err(e) = crate::acpi::suspend(touch, || {
            #[cfg(feature = "installed-system")]
            foreground.end_jobs();
        }) {
            diagnostics::record(format_args!("suspend: {e}\n"), true);
        },
        "shutdown" | "restart" => {
            if args.is_some() {
                diagnostics::puts("usage: ");
                diagnostics::println(command);
            } else if !crate::wm::prompt_for_unsaved_draft() {
                #[cfg(feature = "installed-system")]
                foreground.end_jobs();
                match command {
                    "shutdown" => crate::acpi::shutdown(touch.take()),
                    _ => crate::acpi::restart(touch.take()),
                }
            }
        }
        "date" => {
            if let Some(t) = crate::rtc::now() {
                diagnostics::println(&alloc::format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}:{:02} (firmware clock)",
                    t.year,
                    t.month,
                    t.day,
                    t.hour,
                    t.minute,
                    t.second
                ));
            } else {
                diagnostics::println("date: RTC unavailable");
            }
        }
        #[cfg(feature = "installed-system")]
        "hostname" => diagnostics::println(&crate::setup::hostname()),
        "pwd" => diagnostics::println("/"),
        "kstats" => diagnostics::trace::report(),
        "tasks" => {
            let (runtime, live) = accounting();
            for (i, name) in TASK_NAMES.iter().enumerate() {
                if live[i] {
                    diagnostics::record(format_args!(
                        "task {}: {} | {} TSC ticks\n", i + 1, name, runtime[i]
                    ), true);
                }
            }
            diagnostics::record(format_args!(
                "Kernel heap bytes: {} / {}\n",
                crate::allocator::used(),
                crate::allocator::committed()
            ), true);
        }
        "mounts" => crate::fs::show_mounts(),
        "fsinfo" | "fscheck" => {
            let path = args.unwrap_or("/").trim();
            #[cfg(feature = "installed-system")]
            if path == "--system" {
                let result = crate::fs::system(|root| {
                    if command == "fsinfo" {
                        root.info()
                    } else if crate::setup::session_owner() {
                        root.check()
                    } else {
                        Err(voryael_storage::FsError::PermissionDenied)
                    }
                });
                match result {
                    Ok(text) => diagnostics::println(&text),
                    Err(e) => diagnostics::println(&alloc::format!("{command}: {e}")),
                }
                return;
            }
            let result = crate::fs::at(path, false, |fs, _| {
                if command == "fsinfo" {
                    fs.info()
                } else {
                    fs.check()
                }
            });
            match result {
                Ok(text) => diagnostics::println(&text),
                Err(e) => diagnostics::println(&alloc::format!("{command}: {e}")),
            }
        }
        "umount" => match crate::fs::unmount_external(args.unwrap_or("").trim()) {
            Ok(()) => diagnostics::println("Volume unmounted"),
            Err(e) => diagnostics::println(&alloc::format!("umount: {e}")),
        },
        "ls" => match crate::fs::list(args.unwrap_or("").trim()) {
            Ok(entries) => {
                for (name, directory) in entries {
                    diagnostics::puts(&name);
                    diagnostics::println(if directory { "/" } else { "" });
                }
            }
            Err(e) => diagnostics::println(&alloc::format!("ls: {e}")),
        },
        "cat" => {
            // Return the owned preview before printing: neither serial waits
            // nor rendering a long file should hold the mount-table lock.
            let result = crate::fs::at(args.unwrap_or("").trim(), false, |fs, path| {
                let file = fs.open(path)?;
                if file.is_directory {
                    return Err(voryael_storage::FsError::InvalidPath);
                }
                Ok((fs.preview(&file)?, file.size))
            });
            match result {
                Ok((mut data, size)) => {
                    for byte in &mut data {
                        if !matches!(*byte, b'\n' | b'\t' | b' '..=b'~') {
                            *byte = b'.';
                        }
                    }
                    diagnostics::println(core::str::from_utf8(&data).expect("sanitized ASCII"));
                    if size > 65536 {
                        diagnostics::println("[cat: output limited to 64 KiB]");
                    }
                }
                Err(e) => diagnostics::println(&alloc::format!("cat: {e}")),
            }
        }
        "mkdir" | "touch" | "put" | "rename" | "rm" | "sync" | "chmod" | "link" | "symlink" => {
            use voryael_storage::{vfs::Edit, FsError};
            let args = args.unwrap_or("").trim();
            let (path, value) = if matches!(command, "put" | "rename" | "chmod" | "link" | "symlink") {
                args.split_once(' ').unwrap_or((args, ""))
            } else {
                (args, "")
            };
            let write = command != "sync";
            let result = crate::fs::at(path, write, |fs, path| {
                if write && path.is_empty() {
                    return Err(FsError::InvalidPath);
                }
                match command {
                    "mkdir" => fs.edit(path, Edit::Mkdir)?,
                    "touch" => fs.edit(path, Edit::Touch)?,
                    "put" => fs.edit(path, Edit::Write(value.as_bytes()))?,
                    "rename" => fs.edit(path, Edit::Rename(value))?,
                    "link" => fs.edit(path, Edit::HardLink(value))?,
                    "symlink" => fs.edit(path, Edit::Symlink(value))?,
                    "chmod" => fs.edit(path, Edit::Chmod(u16::from_str_radix(value, 8).map_err(|_| FsError::InvalidPath)?))?,
                    "rm" => fs.edit(path, Edit::Delete)?,
                    _ => fs.sync()?,
                }
                Ok(())
            });
            if let Err(e) = result {
                diagnostics::println(&alloc::format!("{command}: {e}"));
            }
        }
        "flip" => crate::framebuffer::cycle_orientation(),
        "gpu" => diagnostics::println(
            &crate::display::gpu::command(args.unwrap_or("status"))
                .unwrap_or_else(alloc::string::String::from),
        ),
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
                diagnostics::println(
                    "physical GPUs need a native display driver (not implemented)",
                );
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
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TabAction {
    New,
    Close,
    Next(bool),
    Select(usize),
}

#[derive(Clone, Copy)]
struct Prompt {
    line: [u8; 128],
    length: usize,
    history: [[u8; 128]; 16],
    history_len: usize,
    history_index: usize,
}
impl Default for Prompt {
    fn default() -> Self {
        Self {
            line: [0; 128],
            length: 0,
            history: [[0; 128]; 16],
            history_len: 0,
            history_index: 0,
        }
    }
}

fn switch_tab(
    action: TabAction,
    saved: &mut [Prompt; crate::framebuffer::TAB_LIMIT],
    current: &mut Prompt,
) {
    use crate::framebuffer::{self as fb, TAB_LIMIT};
    let (active, mut mask) = fb::tabs();
    let open = |n: usize| mask & (1 << n) != 0;
    let next = match action {
        TabAction::New => (0..TAB_LIMIT).find(|&n| !open(n)),
        TabAction::Select(n) => (n < TAB_LIMIT && open(n)).then_some(n),
        TabAction::Close | TabAction::Next(_) => {
            let step = if action == TabAction::Next(true) {
                TAB_LIMIT - 1
            } else {
                1
            };
            (1..TAB_LIMIT)
                .map(|i| (active + i * step) % TAB_LIMIT)
                .find(|&n| open(n))
        }
    };
    let Some(next) = next.filter(|&n| n != active) else {
        return;
    };
    if action == TabAction::Close {
        mask &= !(1 << active);
        *current = Prompt::default();
    }
    saved[active] = core::mem::take(current);
    *current = core::mem::take(&mut saved[next]);
    fb::select_tab(next, mask | (1 << next));
    if action == TabAction::New {
        diagnostics::puts("voryael> ");
    }
}

fn shell_task() {
    const CAPACITY: usize = 16;
    let mut touch = crate::touch::Touch::discover();

    diagnostics::println(concat!(
        env!("VORYAEL_RELEASE_ASCII"),
        " - interactive shell"
    ));
    diagnostics::println("Type 'help' for available commands.");
    diagnostics::puts("voryael> ");

    let mut saved = [Prompt::default(); crate::framebuffer::TAB_LIMIT];
    let mut prompt = Prompt::default();
    let mut next_power = 0;
    #[cfg(feature = "installed-system")]
    let mut foreground = crate::native::ipc::foreground::Foreground::default();

    loop {
        if timer::ticks() >= next_power {
            next_power = timer::ticks() + 10;
            if crate::acpi::power_button() && !crate::wm::prompt_for_unsaved_draft() {
                #[cfg(feature = "installed-system")]
                foreground.end_jobs();
                crate::acpi::shutdown(touch.take());
            }
            crate::pci::hotplug::service(false);
            crate::acpi::poll_sensors();
        }
        // A release or disconnect may have arrived while painting or
        // servicing storage. Retire HID reports before deciding to repeat.
        crate::usb::poll();
        keyboard::poll();

        #[cfg(feature = "installed-system")]
        foreground.advance_jobs();

        // A foreground modal owns input, but the compositor, Browser and
        // device service paths must keep advancing during a long command.
        #[cfg(feature = "installed-system")]
        if foreground.active() {
            foreground.tick(|| crate::setup::lock(&mut touch));
            crate::mouse::isolate();
            if let Some(t) = &mut touch { t.discard(); }
            crate::wm::tick();
            yield_desktop(&foreground);
            continue;
        }

        // Mouse events drive the window manager.
        macro_rules! dispatch {
            ($action:expr) => {
                match $action {
                    crate::wm::Action::Network(i)=>crate::wm::network_action(i),
                    crate::wm::Action::Shutdown => {
                        #[cfg(feature = "installed-system")]
                        foreground.end_jobs();
                        crate::acpi::shutdown(touch.take());
                    }
                    crate::wm::Action::Restart => {
                        #[cfg(feature = "installed-system")]
                        foreground.end_jobs();
                        crate::acpi::restart(touch.take());
                    }
                    #[cfg(feature = "installed-system")]
                    crate::wm::Action::Logout => {
                        foreground.end_jobs();
                        crate::acpi::restart(touch.take());
                    }
                    #[cfg(not(feature = "installed-system"))]
                    crate::wm::Action::Logout => {
                        prompt = Prompt::default();
                        saved.fill(Prompt::default());
                        crate::framebuffer::select_tab(0, 1);
                        crate::framebuffer::clear_screen();
                        diagnostics::puts("voryael> ");
                    }
                    crate::wm::Action::Disks => inspect_disks(),
                    crate::wm::Action::Tab(action) => switch_tab(action, &mut saved, &mut prompt),
                    #[cfg(feature = "installed-system")]
                    crate::wm::Action::Foreground(app) => {
                        if let Err(e) = foreground.launch(app, false) {
                            diagnostics::println(e);
                        }
                    }
                    crate::wm::Action::DisplayMode(w, h) => {
                        let _ = crate::wm::apply_display(w, h);
                    }
                    crate::wm::Action::None => {}
                }
            };
        }
        dispatch!(crate::wm::pump());
        if let Some(action) = touch.as_mut().and_then(|t| t.poll()) {
            crate::wm::tiling::gesture(action);
        }
        #[cfg(feature = "installed-system")]
        {
            crate::updater::poll();
            if !foreground.active() {
                if let Some((app, path)) = crate::wm::take_selected_app() {
                    if let Err(e) = foreground.document(app, &path) {
                        diagnostics::println(e);
                    }
                }
            }
        }

        loop {
            #[cfg(feature = "installed-system")]
            if foreground.active() { break; }
            let Some(event) = keyboard::take_event() else { break };
            #[cfg(feature = "installed-system")]
            if event.pressed && event.super_key && matches!(event.key, keyboard::Key::Char(b'l' | b'L')) {
                foreground.end_jobs();
                crate::setup::lock(&mut touch);
                if let Some(t) = &mut touch {
                    t.discard();
                }
                continue;
            }
            if !event.pressed {
                crate::wm::browser_key(event);
                continue;
            }
            if crate::wm::welcome_key(event) {
                continue;
            }
            if event.key == keyboard::Key::F(10) {
                if !event.repeat {
                    crate::wm::capture_screenshot();
                }
                continue;
            }
            if let Some(action) = crate::wm::overlay_key(event) {
                dispatch!(action);
                continue;
            }
            if crate::wm::context_key(event) {
                continue;
            }
            if crate::wm::shortcut_help_key(event) {
                continue;
            }
            match event.key {
                keyboard::Key::F(1) => {
                    if !event.repeat {
                        crate::wm::toggle_menu();
                    }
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

            if crate::wm::tiling::shortcut(event) {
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
                    if !event.repeat {
                        crate::wm::tiling::command(action);
                    }
                    continue;
                }
                if crate::wm::snap_key(event.key) {
                    continue;
                }
            }
            if crate::wm::settings_navigation(event) {
                continue;
            }
            if crate::wm::monitor_key(event) {
                continue;
            }
            if crate::wm::browser_key(event) {
                continue;
            }
            if crate::wm::file_key(event) {
                continue;
            }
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

            if event.ctrl && !event.alt {
                let tab = match event.key {
                    keyboard::Key::Char(b'T' | b't') if event.shift => Some(TabAction::New),
                    keyboard::Key::Char(b'W' | b'w') if event.shift => Some(TabAction::Close),
                    keyboard::Key::Tab => Some(TabAction::Next(event.shift)),
                    _ => None,
                };
                if let Some(action) = tab {
                    if !event.repeat {
                        switch_tab(action, &mut saved, &mut prompt);
                    }
                    continue;
                }
            }
            let Prompt {
                ref mut line,
                mut length,
                ref mut history,
                mut history_len,
                mut history_index,
            } = prompt;
            match event.key {
                keyboard::Key::Up => {
                    if history_index > 0 {
                        history_index -= 1;
                        length = 0;
                        while length < line.len() && history[history_index][length] != 0 {
                            length += 1;
                        }
                        line[..length].copy_from_slice(&history[history_index][..length]);
                        redraw_line(
                            "voryael> ",
                            core::str::from_utf8(&line[..length]).unwrap_or(""),
                        );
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
                        redraw_line(
                            "voryael> ",
                            core::str::from_utf8(&line[..length]).unwrap_or(""),
                        );
                    } else if history_index < history_len {
                        history_index = history_len;
                        length = 0;
                        redraw_line("voryael> ", "");
                    }
                }
                keyboard::Key::PageUp => crate::framebuffer::scroll_lines(10),
                #[cfg(feature = "installed-system")]
                keyboard::Key::Tab => {
                    if let Some(prefix) = core::str::from_utf8(&line[..length])
                        .ok()
                        .and_then(|s| s.strip_prefix("run "))
                    {
                        if let Some(name) = crate::native::ipc::foreground::complete(prefix) {
                            line[4..4 + name.len()].copy_from_slice(name.as_bytes());
                            length = 4 + name.len();
                            redraw_line(
                                "voryael> ",
                                core::str::from_utf8(&line[..length]).unwrap(),
                            );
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

                        execute_command(command, history, history_len, &mut touch,
                                        #[cfg(feature = "installed-system")] &mut foreground);
                        // Drop reports accumulated while a command or the
                        // authentication prompt owned input.
                        if let Some(t) = &mut touch {
                            t.discard();
                        }
                        length = 0;
                    }
                    #[cfg(feature = "installed-system")]
                    let pending = foreground.active();
                    #[cfg(not(feature = "installed-system"))]
                    let pending = false;
                    if !pending { diagnostics::puts("voryael> "); }
                }
                keyboard::Key::Backspace => {
                    if length > 0 {
                        length -= 1;
                        diagnostics::puts("\x08 \x08");
                    }
                }
                keyboard::Key::Char(b'l') if event.ctrl => diagnostics::clear_screen(),
                keyboard::Key::Char(b'C' | b'c') if event.ctrl && event.shift => {
                    crate::clipboard::set(core::str::from_utf8(&line[..length]).unwrap_or(""));
                }
                keyboard::Key::Char(b'v') if event.ctrl => {
                    // Never submit clipboard contents as a command. Only the
                    // first line is eligible and it must fit the prompt.
                    let start = length;
                    crate::clipboard::read(|text| {
                        let first = text.lines().next().unwrap_or("");
                        if length + first.len() < line.len() {
                            line[length..length + first.len()].copy_from_slice(first.as_bytes());
                            length += first.len();
                        }
                    });
                    for &b in &line[start..length] {
                        diagnostics::console_putc(b);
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
            prompt.length = length;
            prompt.history_len = history_len;
            prompt.history_index = history_index;
        }

        #[cfg(feature = "installed-system")]
        if foreground.active() { foreground.tick(|| crate::setup::lock(&mut touch)); }
        crate::wm::tick();
        #[cfg(feature = "installed-system")]
        yield_desktop(&foreground);
        #[cfg(not(feature = "installed-system"))]
        yield_now();
    }
}

/// Show read-only storage information.
fn inspect_disks() {
    crate::display::gpu::firmware_console();
    crate::mouse::isolate();
    #[cfg(feature = "installed-system")]
    crate::setup::disks();
    #[cfg(not(feature = "installed-system"))]
    diagnostics::println(&crate::fs::inspect_gpt());
    crate::mouse::isolate();
    crate::wm::invalidate();
}

/// Keeps the scheduler and NIC alive; tick logs go to COM1 only.
fn heartbeat_task() {
    let mut next = timer::ticks() + 100;
    loop {
        diagnostics::trace::progress();
        crate::net::poll();
        if timer::ticks() >= next {
            next = timer::ticks() + 100;
            let _record = crate::cpu::Pin::new();
            diagnostics::serial_puts("[sched] tick=");
            diagnostics::serial_put_hex(timer::ticks());
            diagnostics::serial_puts("\n");
        }
        yield_now();
    }
}

fn idle_task() {
    loop {
        park(crate::smp::idle::Reason::Idle, || {
            #[cfg(feature = "installed-system")]
            if crate::native::ipc::foreground::Foreground::jobs_ready() { return true; }
            crate::net::pending()
        });
        yield_now();
    }
}

/// Freeze BSP tasks with no lock held. Interrupts still service wake
/// devices. Exclude the sleep interval from the desktop's service debt
/// and charge the residency to idle instead.
pub(crate) fn standby<T>(wait: impl FnOnce() -> T) -> (T, u64) {
    let _pin = crate::cpu::Pin::new();
    let start = timestamp();
    TASKS.lock().queue.pause(start);
    let first = timer::standby(true);
    let result = wait();
    let last = timer::standby(false);
    let mut manager = TASKS.lock();
    let now = timestamp();
    let elapsed = now.saturating_sub(start);
    manager.runtime[IDLE_TASK] = manager.runtime[IDLE_TASK].saturating_add(elapsed);
    manager.switched_at = manager.switched_at.saturating_add(elapsed);
    manager.queue.resume(now);
    diagnostics::trace::progress();
    (result, last.wrapping_sub(first))
}

/// Avoid sleeping across an already delivered RX interrupt. On the BSP
/// the PIT still bounds polling latency for devices without MSI support.
pub(crate) fn idle_until_event(ready: impl FnOnce() -> bool) {
    park(crate::smp::idle::Reason::Wait, ready);
}

pub(crate) fn park(reason: crate::smp::idle::Reason, ready: impl FnOnce() -> bool) {
    debug_assert!(crate::interrupt::interrupts_enabled());
    crate::interrupt::disable_interrupts();
    if ready() {
        crate::interrupt::enable_interrupts();
    } else {
        crate::smp::idle::halt(reason);
    }
}
