//! Browser process and surface broker. Only the desktop task enters this
//! process. Timer interrupts return to that task even if web content spins.
use super::{enter, prepare, zen_threads, zenapp, Space, BOOT_NETWORK, BROKER_FRAME, RESUME, SPACE};
use crate::{diagnostics, interrupt::InterruptFrame, limine, net::streams::Streams, sync::SpinLock, timer};
use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::{ptr::addr_of_mut, sync::atomic::{AtomicBool, Ordering}};

#[path = "../../../userland/browser/port/window_abi.rs"]
pub(crate) mod event;

struct Process {
    entry: (u64, u64, u64),
    resume: Option<super::ipc::Context>,
    streams: Streams,
    profile: super::profile::Profile,
}

struct Window {
    process: Option<Process>,
    events: VecDeque<([u32; 4], String)>,
    viewport: (u32, u32),
    focused: bool,
    reduce_motion: bool,
    pixels: Vec<u32>,
    frame_size: (usize, usize),
    location: String,
    status: String,
    download_granted: bool,
    documents: Vec<(String, Vec<u8>)>,
    tabs: (usize, usize),
    error: Option<&'static str>,
}

static WINDOW: SpinLock<Option<Window>> = SpinLock::new(None);
static BUNDLED: AtomicBool = AtomicBool::new(false);
pub(super) static RUNNING: AtomicBool = AtomicBool::new(false);

/// Enable only for a desktop entry explicitly identifying the browser module.
pub(crate) fn init() {
    BUNDLED.store(limine::cmdline().split_ascii_whitespace().any(|a| a == "browser-app")
        && limine::module_bytes(0).is_some(), Ordering::Release);
}

pub(crate) fn bundled() -> bool { BUNDLED.load(Ordering::Acquire) }

pub(crate) fn open() {
    WINDOW.lock().get_or_insert_with(|| Window {
        process: None, events: VecDeque::new(), viewport: (640, 400), focused: true, reduce_motion: false,
        pixels: Vec::new(), frame_size: (0, 0), location: String::new(), status: String::new(),
        download_granted: false, documents: Vec::new(), tabs: (1, 1), error: None,
    });
}

/// Snapshot a document selected in Explorer. Loading another URL in web
/// content cannot cause a disk path to be resolved by this broker.
pub(crate) fn open_document(path: &str) -> Result<(), &'static str> {
    let mut slot = WINDOW.lock();
    let w = slot.as_mut().ok_or("Browser window unavailable")?;
    if w.documents.len() >= 8 { return Err("Close Browser to open more local documents"); }
    let data = crate::fs::volume(|vol| {
        let id = vol.resolve(path)?;
        let (size, dir) = vol.stat(id)?;
        if dir || size > 1024 * 1024 { return Err(voryael_fs::FsError::InvalidPath); }
        vol.contents(id)
    }).map_err(|_| "Cannot open document (1 MiB maximum)")?;
    let name = alloc::format!("/opened/{}.html", w.documents.len() + 1);
    if w.events.len() >= 128 { return Err("Browser is busy"); }
    w.events.push_back(([event::NAVIGATE, 0, 0, 0], alloc::format!("file://{name}")));
    w.documents.push((name, data));
    Ok(())
}

pub(crate) fn close() {
    WINDOW.lock().take();
    super::release();
}

pub(crate) fn input(kind: u32, a: u32, b: u32, c: u32, text: &str) {
    let mut slot = WINDOW.lock();
    let Some(w) = slot.as_mut() else { return };
    if kind == event::POINTER_MOVE && w.events.back().is_some_and(|(e, _)| e[0] == kind) {
        w.events.pop_back();
    }
    if w.events.len() < 128 && text.len() <= 2048 {
        w.events.push_back(([kind, a, b, c], text.into()));
    }
}

pub(crate) fn configure(width: usize, height: usize, focused: bool, reduce_motion: bool) {
    if let Some(w) = WINDOW.lock().as_mut() {
        w.viewport = (width.clamp(1, 1280) as u32, height.clamp(1, 800) as u32);
        w.focused = focused;
        w.reduce_motion = reduce_motion;
    }
}

/// Report the last location and tab index confirmed by the embedder.
pub(crate) fn chrome<R>(f: impl FnOnce(&str, usize, usize, &str, Option<&str>) -> R) -> R {
    let slot = WINDOW.lock();
    match slot.as_ref() {
        Some(w) => f(&w.location, w.tabs.0, w.tabs.1, &w.status, w.error),
        None => f("", 0, 0, "", None),
    }
}

/// Blit the last complete frame, clipped to the composited desktop. While a
/// resize is in flight, the most recent committed surface remains visible.
pub(crate) fn draw(dst: &mut [u32], stride: usize, rect: voryael_ui::geometry::Rect) {
    let slot = WINDOW.lock();
    let Some(w) = slot.as_ref() else { return };
    let (width, height) = w.frame_size;
    if width == 0 || rect.w == 0 || rect.h == 0 { return; }
    let left = rect.x.max(0);
    let right = rect.right().min(stride as i32);
    if right <= left { return; }
    for y in rect.y.max(0)..rect.bottom().min((dst.len() / stride) as i32) {
        let row = (y - rect.y) as usize * height / rect.h * width;
        if rect.w == width {
            let start = y as usize * stride + left as usize;
            let source = row + (left - rect.x) as usize;
            let count = (right - left) as usize;
            dst[start..start + count].copy_from_slice(&w.pixels[source..source + count]);
            continue;
        }
        for x in left..right {
            dst[y as usize * stride + x as usize] = w.pixels[row + (x - rect.x) as usize * width / rect.w];
        }
    }
}

fn window_call(w: &mut Window, space: &mut Space, f: &InterruptFrame) -> i64 {
    match f.rax {
        62 => {
            if !(1..=101).contains(&f.rsi) { return -22; }
            let Some(name) = space.data(f.rdi, f.rsi as usize) else { return -14 };
            let Some((_, data)) = w.documents.iter().find(|(path, _)| path.as_bytes() == name) else { return -2 };
            zenapp::read_resource(space, f.rdx, data)
        }
        64 => i64::from(w.viewport.0) | (i64::from(w.viewport.1) << 16)
            | (i64::from(w.focused) << 32) | (i64::from(w.reduce_motion) << 33),
        65 => {
            let (width, height) = (f.rsi as usize, f.rdx as usize);
            if (width, height) != (w.viewport.0 as usize, w.viewport.1 as usize) { return -11; }
            let Some(rgba) = space.data(f.rdi, width * height * 4) else { return -14 };
            w.pixels.resize(width * height, 0);
            for (dst, src) in w.pixels.iter_mut().zip(rgba.chunks_exact(4)) {
                *dst = u32::from_be_bytes([0, src[0], src[1], src[2]]);
            }
            w.frame_size = (width, height);
            crate::wm::invalidate();
            0
        }
        66 => {
            let Some((header, text)) = w.events.front() else { return 0 };
            let len = 16 + text.len();
            if len > f.rsi as usize { return -28; }
            if !space.valid(f.rdi, len, true) { return -14; }
            // Commit the entire event before copying its first word. A
            // failed allocation leaves both the output and the queue intact.
            if space.prime_output(f.rdi, len).is_err() { return -12; }
            for (i, word) in header.iter().enumerate() {
                space.write(f.rdi + (i * 4) as u64, &word.to_le_bytes()).unwrap();
            }
            space.write(f.rdi + 16, text.as_bytes()).unwrap();
            if header[0] == event::DOWNLOAD { w.download_granted = true; }
            w.events.pop_front();
            len as i64
        }
        67 => {
            if f.rsi > 2048 { return -22; }
            let Some(bytes) = space.data(f.rdi, f.rsi as usize) else { return -14 };
            let Ok(text) = core::str::from_utf8(bytes) else { return -22 };
            w.location.clear();
            w.location.push_str(text);
            w.tabs = ((f.rdx & 65535) as usize, (f.rdx >> 16) as usize);
            crate::wm::invalidate();
            0
        }
        68 => {
            if !core::mem::take(&mut w.download_granted) { return -13; }
            if f.rdi == 0 { return 0; } // Relinquish a cancelled or failed save.
            if f.rdx > 512 << 10 { return -28; }
            let Some(request) = space.data(f.rdi, 16) else { return -14 };
            let ptr = u64::from_le_bytes(request[..8].try_into().unwrap());
            let len = usize::from_le_bytes(request[8..].try_into().unwrap());
            if !(1..=40).contains(&len) { return -22; }
            let Some(name) = space.data(ptr, len) else { return -14 };
            if name[0] == b'.' || !name.iter().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(c)) { return -22; }
            let Some(data) = space.data(f.rsi, f.rdx as usize) else { return -14 };
            let name = core::str::from_utf8(name).unwrap();
            crate::fs::volume(|vol| {
                if matches!(vol.resolve("Downloads"), Err(voryael_fs::FsError::FileNotFound)) {
                    vol.create_path("Downloads", true)?;
                }
                for suffix in 0..64 {
                    let path = if suffix == 0 { alloc::format!("Downloads/{name}") }
                               else { alloc::format!("Downloads/{suffix}-{name}") };
                    if matches!(vol.resolve(&path), Err(voryael_fs::FsError::FileNotFound)) {
                        vol.create_with_data(&path, data)?;
                        return Ok(());
                    }
                }
                Err(voryael_fs::FsError::DiskFull)
            }).map_or(-5, |()| 0)
        }
        69 => {
            if f.rsi > 128 { return -22; }
            let Some(bytes) = space.data(f.rdi, f.rsi as usize) else { return -14 };
            let Ok(text) = core::str::from_utf8(bytes) else { return -22 };
            w.status = text.into();
            crate::wm::invalidate();
            0
        }
        _ => -38,
    }
}

/// Run at most one timer slice or 32 broker requests before handing control
/// back to the compositor. All disk, NIC and surface I/O uses kernel mappings.
pub(crate) fn tick() {
    // The desktop task is the sole window owner. Take it out of the
    // registry while executing CPL3, polling streams and doing storage I/O.
    let Some(mut window) = WINDOW.lock().take() else { return };
    run_window(&mut window);
    *WINDOW.lock() = Some(window);
}

fn run_window(w: &mut Window) {
    if w.error.is_some() { return; }
    if w.process.is_none() && core::arch::x86_64::__cpuid(1).ecx & (1 << 30) == 0 {
        w.error = Some("Browser needs CPU entropy (in QEMU use -cpu max).");
        crate::wm::invalidate();
        return;
    }
    let mut p = match w.process.take() {
        Some(p) => p,
        None => match prepare(true) {
            Ok(entry) => Process { entry, resume: None, streams: Streams::default(), profile: super::profile::Profile::new() },
            Err(error) => { super::release(); w.error = Some(error); crate::wm::invalidate(); return; }
        },
    };
    let start = timer::ticks();
    p.profile.progress();
    p.streams.poll();
    for _ in 0..32 {
        if let Some(ctx) = p.resume.as_mut() {
            if !zen_threads::resume_network(&mut ctx.user, &mut ctx.fx, &p.streams) { break; }
        }
        RUNNING.store(true, Ordering::Relaxed);
        BOOT_NETWORK.store(true, Ordering::Relaxed);
        let resume=p.resume.as_mut().map_or(0, |c| c as *mut _ as usize);
        let status = enter(p.entry, true, resume, u64::MAX);
        BOOT_NETWORK.store(false, Ordering::Relaxed);
        RUNNING.store(false, Ordering::Relaxed);
        if status != 514 {
            diagnostics::serial_puts("[browser] process status=");
            diagnostics::serial_put_dec(status);
            diagnostics::serial_puts("\n");
            w.error = Some("Browser process stopped. Close the window to restart.");
            super::release();
            w.frame_size = (0, 0);
            crate::wm::invalidate();
            return;
        }
        let frame_start = RESUME.swap(0, Ordering::Relaxed);
        let frame = BROKER_FRAME.swap(0, Ordering::Relaxed) as *mut InterruptFrame;
        if let Some(f) = unsafe { frame.as_mut() } {
            let space = unsafe { &mut *addr_of_mut!(SPACE) };
            f.rax = match f.rax {
                62 | 64..=69 => window_call(w, space, f),
                50..=60 => zenapp::tcp_call(&mut p.streams, space, f),
                _ => p.profile.call(space, f).unwrap_or_else(|e| e),
            } as u64;
        } else {
            p.profile.progress();
        }
        // The BSP entry stack is shared with foreground SDK processes.
        // Copy after broker calls have written their return value.
        // The hardware frame ends at SS. The broker-only fault address and
        // trailing alignment padding are not on the privilege stack.
        p.resume = Some(unsafe { super::ipc::Context {
            fx: (frame_start as *const crate::cpu::State).read(),
            user: ((frame_start + size_of::<crate::cpu::State>()) as *const crate::interrupt::UserFrame).read(),
            fault: 0,
        } });
        if timer::ticks() != start { break; }
    }
    w.process = Some(p);
}
