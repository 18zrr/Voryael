//! Browser process and surface broker. Only the desktop task enters this
//! process. Timer interrupts return to that task even if web content spins.
use super::{zen_threads::{Group, Turn}, zenapp, Space};
use crate::{diagnostics, interrupt::InterruptFrame, limine, net::streams::Streams, sync::SpinLock, timer};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};

#[path = "../../../userland/browser/port/window_abi.rs"]
pub(crate) mod event;
#[path = "browser_io.rs"]
mod browser_io;

struct Process {
    group: Group,
    streams: Streams,
    profile: super::profile::Profile,
}

struct Window {
    process: Option<Process>,
    inbox: browser_io::Inbox,
    mount: Option<crate::fs::AccountLease>,
    viewport: (u32, u32),
    focused: bool,
    reduce_motion: bool,
    pixels: Vec<u32>,
    frame_size: (usize, usize),
    location: String,
    status: String,
    download: Option<crate::fs::Download>,
    tabs: (usize, usize),
    error: Option<&'static str>,
}

static WINDOW: SpinLock<Option<Window>> = SpinLock::new(None);
static BUNDLED: AtomicBool = AtomicBool::new(false);

/// Enable only for a desktop entry explicitly identifying the browser module.
pub(crate) fn init() {
    BUNDLED.store(limine::cmdline().split_ascii_whitespace().any(|a| a == "browser-app")
        && limine::module_bytes(0).is_some(), Ordering::Release);
}

pub(crate) fn bundled() -> bool { BUNDLED.load(Ordering::Acquire) }

pub(crate) fn open() {
    WINDOW.lock().get_or_insert_with(|| Window {
        process: None, inbox: browser_io::Inbox::default(), mount: crate::fs::account_lease().ok(),
        viewport: (640, 400), focused: true, reduce_motion: false,
        pixels: Vec::new(), frame_size: (0, 0), location: String::new(), status: String::new(),
        download: None, tabs: (1, 1), error: None,
    });
}

/// Snapshot a document selected in Explorer. Loading another URL in web
/// content cannot cause a disk path to be resolved by this broker.
pub(crate) fn open_document(path: &str) -> Result<(), &'static str> {
    // As in tick(), the desktop exclusively owns this window. Release
    // the registry guard before entering a potentially blocking backend.
    let mut w = WINDOW.lock().take().ok_or("Browser window unavailable")?;
    let result = w.inbox.open(|| w.mount.as_ref().ok_or("No account volume")?.apply(|vol, _| {
        let id = vol.resolve(path)?;
        let (size, dir) = vol.stat(id)?;
        if dir || size > 1024 * 1024 { return Err(voryael_storage::FsError::InvalidPath); }
        vol.contents(id)
    }).map_err(|_| "Cannot open document (1 MiB maximum)"));
    *WINDOW.lock() = Some(w);
    result
}

pub(crate) fn close() {
    let old = WINDOW.lock().take();
    drop(old);
}

pub(crate) fn input(kind: u32, a: u32, b: u32, c: u32, text: &str) -> bool {
    let result = {
        let mut slot = WINDOW.lock();
        let Some(w) = slot.as_mut() else { return false };
        w.inbox.input([kind, a, b, c], text)
    };
    if let Err(message) = result {
        // Avoid flooding the session history with pointer or repeat events.
        if !matches!(kind, event::POINTER_MOVE | event::SCROLL | event::KEY) {
            crate::notifications::post("Browser", message);
        }
        return false;
    }
    true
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
            let Some(data) = w.inbox.document(name) else { return -2 };
            zenapp::read_resource(space, f.rdx, data)
        }
        64 => i64::from(w.viewport.0) | (i64::from(w.viewport.1) << 16)
            | (i64::from(w.focused) << 32) | (i64::from(w.reduce_motion) << 33),
        65 => {
            let (width, height) = (f.rsi as usize, f.rdx as usize);
            if (width, height) != (w.viewport.0 as usize, w.viewport.1 as usize) { return -11; }
            let Some(rgba) = space.data(f.rdi, width * height * 4) else { return -14 };
            if w.pixels.try_reserve_exact((width * height).saturating_sub(w.pixels.len())).is_err() {
                return -12;
            }
            w.pixels.resize(width * height, 0);
            for (dst, src) in w.pixels.iter_mut().zip(rgba.chunks_exact(4)) {
                *dst = u32::from_be_bytes([0, src[0], src[1], src[2]]);
            }
            w.frame_size = (width, height);
            crate::wm::invalidate();
            0
        }
        66 => {
            let (kind, len) = match w.inbox.deliver(f.rsi as usize, |len| space.output(f.rdi, len)) {
                Ok(Some(item)) => item,
                Ok(None) => return 0,
                Err(e) => return e,
            };
            if kind == event::DOWNLOAD {
                w.download = w.mount.as_ref().and_then(|mount| crate::fs::Download::select(mount).ok());
            }
            len as i64
        }
        67 => {
            if f.rsi > 2048 { return -22; }
            let Some(bytes) = space.data(f.rdi, f.rsi as usize) else { return -14 };
            let Ok(text) = core::str::from_utf8(bytes) else { return -22 };
            if let Err(e) = browser_io::replace(&mut w.location, text) { return e; }
            w.tabs = ((f.rdx & 65535) as usize, (f.rdx >> 16) as usize);
            crate::wm::invalidate();
            0
        }
        68 => {
            let Some(download) = w.download.take() else { return -13 };
            if f.rdi == 0 { return 0; } // Relinquish a cancelled or failed save.
            if f.rdx > 512 << 10 { return -28; }
            let Some(request) = space.data(f.rdi, 16) else { return -14 };
            let ptr = u64::from_le_bytes(request[..8].try_into().unwrap());
            let len = usize::from_le_bytes(request[8..].try_into().unwrap());
            if !(1..=40).contains(&len) { return -22; }
            let Some(name) = space.data(ptr, len) else { return -14 };
            let mut basename = [0; 40];
            basename[..len].copy_from_slice(name);
            let Some(data) = space.data(f.rsi, f.rdx as usize) else { return -14 };
            let Ok(name) = core::str::from_utf8(&basename[..len]) else { return -22 };
            match download.save(name, data) {
                Ok(()) => 0,
                Err(voryael_storage::FsError::InvalidPath) => -22,
                Err(voryael_storage::FsError::PermissionDenied) => -13,
                Err(_) => -5,
            }
        }
        69 => {
            if f.rsi > 128 { return -22; }
            let Some(bytes) = space.data(f.rdi, f.rsi as usize) else { return -14 };
            let Ok(text) = core::str::from_utf8(bytes) else { return -22 };
            if let Err(e) = browser_io::replace(&mut w.status, text) { return e; }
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
    if w.process.is_none() && super::fill_random(&mut [0; 8]).is_err() {
        w.error = Some("Browser needs CPU entropy (in QEMU use -cpu max).");
        crate::wm::invalidate();
        return;
    }
    let mut p = match w.process.take() {
        Some(p) => p,
        None => match Group::load("Browser") {
            Ok(group) => Process { group, streams: Streams::default(), profile: super::profile::Profile::on_mount(w.mount.clone()) },
            Err(error) => { w.error = Some(error); crate::wm::invalidate(); return; }
        },
    };
    let start = timer::ticks();
    p.streams.poll();
    let mut budget = 32usize;
    while budget > 0 && timer::ticks() == start {
        match p.group.turn(Some(&mut p.streams), Some(&mut p.profile), |s, f| window_call(w, s, f)) {
            Turn::Idle => break,
            Turn::Running(n) => budget = budget.saturating_sub(n),
            Turn::Exit(status) => {
                diagnostics::serial_puts("[browser] process status=");
                diagnostics::serial_put_dec(status);
                diagnostics::serial_puts("\n");
                w.error = Some("Browser process stopped. Close the window to restart.");
                w.frame_size = (0, 0);
                crate::wm::invalidate();
                return;
            }
        }
    }
    w.process = Some(p);
}
