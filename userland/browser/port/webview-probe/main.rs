//! Render a granted HTML byte stream through Servo and report its screenshot.
#![no_main]

use dpi::PhysicalSize;
use servo::{EventLoopWaker, LoadStatus, Preferences, RenderingContext, ServoBuilder,
            SoftwareRenderingContext, WebView, WebViewBuilder, WebViewDelegate};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::thread::{self, Thread};
use std::time::{Duration, Instant};
use url::Url;

mod syscall;
mod desktop;
mod profile;
mod fetch;
mod window_abi;

extern "C" {
    fn __libc_init_array();
    fn exit(code: i32) -> !;
    fn getentropy(dst: *mut u8, size: usize) -> i32;
}

#[no_mangle]
unsafe fn __getrandom_v03_custom(mut dst: *mut u8, mut size: usize) -> Result<(), getrandom::Error> {
    while size > 0 {
        let n = size.min(256);
        if getentropy(dst, n) != 0 { return Err(getrandom::Error::UNEXPECTED); }
        size -= n;
        dst = dst.add(n);
    }
    Ok(())
}

fn report(text: &str) {
    for bytes in text.as_bytes().chunks(4096) {
        unsafe { syscall::call(2, bytes.as_ptr().addr(), bytes.len(), 0); }
    }
}

struct Waker(Thread);

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> { Box::new(Self(self.0.clone())) }
    fn wake(&self) { self.0.unpark(); }
}

#[derive(Default)]
struct View {
    complete: Cell<bool>,
    crash: RefCell<Option<String>>,
}

impl WebViewDelegate for View {
    fn notify_new_frame_ready(&self, webview: WebView) { webview.paint(); }

    fn notify_load_status_changed(&self, _: WebView, status: LoadStatus) {
        self.complete.set(status == LoadStatus::Complete);
    }

    fn notify_crashed(&self, _: WebView, reason: String, _: Option<String>) {
        self.crash.replace(Some(reason));
    }
}

fn launch_url() -> Result<Url, String> {
    let mut address = [0; 2048];
    let size = unsafe { syscall::call(63, address.as_mut_ptr().addr(), address.len(), 0) };
    if size >= 0 {
        let text = std::str::from_utf8(&address[..size as usize]).map_err(|_| "invalid launch URL")?;
        let url = Url::parse(text).map_err(|err| err.to_string())?;
        return match url.scheme() {
            "http" | "https" => Ok(url),
            _ => Err("expected an HTTP or HTTPS launch URL".into()),
        };
    }
    if size != -2 { return Err("cannot read launch URL".into()); }
    let path = std::path::Path::new("/document.html");
    let metadata = path.metadata().map_err(|_| "document not granted")?;
    if metadata.len() > 1024 * 1024 { return Err("document exceeds 1 MiB".into()); }
    Url::from_file_path(path).map_err(|_| "invalid grant path".into())
}

fn render() -> Result<(), String> {
    let url = launch_url()?;
    fonts_traits::zenith_fonts::register_fonts(&[include_bytes!("FiraSans-Regular.ttf")])?;
    let window = desktop::configuration();
    let size = window.map_or(PhysicalSize::new(160, 120), |(size, _, _)| size);
    let context = Rc::new(SoftwareRenderingContext::new(size)?);
    context.make_current()?;
    let mut prefs = Preferences::default();
    prefs.layout_threads = 1;
    prefs.layout_prefers_reduced_motion = window.is_some_and(|(_, _, reduce)| reduce);
    let mut opts = servo::Opts::default();
    // Test boots may grant a separate immutable CA fixture. Desktop Browser
    // always uses its built-in WebPKI roots, including for downloaded files.
    if window.is_none() && std::path::Path::new("/qa-ca.pem").is_file() {
        opts.certificate_path = Some("/qa-ca.pem".into());
    }
    let servo = ServoBuilder::default().opts(opts).preferences(prefs)
        .event_loop_waker(Box::new(Waker(thread::current()))).build();
    if let Some((_, _, reduce)) = window {
        return desktop::run(&servo, context, url, reduce);
    }
    let delegate = Rc::new(View::default());
    let view = WebViewBuilder::new(&servo, context).delegate(delegate.clone()).url(url).build();
    view.show();
    let screenshot = Rc::new(RefCell::new(None));
    let mut requested = false;
    let started = Instant::now();
    loop {
        servo.spin_event_loop();
        if let Some(reason) = delegate.crash.take() { return Err(reason); }
        if delegate.complete.get() && !requested {
            requested = true;
            let result = screenshot.clone();
            view.take_screenshot(None, move |image| { result.replace(Some(image)); });
        }
        if let Some(image) = screenshot.take() {
            let image = image.map_err(|e| format!("screenshot failed: {e:?}"))?;
            let (w, h) = image.dimensions();
            if (w, h) != (160, 120) { return Err(format!("unexpected viewport {w}x{h}")); }
            let [r, g, b, a] = image.get_pixel(w / 2, h / 2).0;
            if let Some(title) = view.page_title() { report(&format!("Servo title: {title}\n")); }
            report(&format!("Servo WebView {w}x{h} center #{r:02x}{g:02x}{b:02x}{a:02x}\n"));
            // Count painted pixels against the background of each half. The
            // host supplies the document; no expected image enters the guest.
            for start in [0, w / 2] {
                let background = image.get_pixel(start, 0);
                let mut count = 0;
                let mut hash = 0xcbf29ce484222325u64;
                for y in 0..h {
                    for x in start..start + w / 2 {
                        let pixel = image.get_pixel(x, y);
                        if pixel != background { count += 1; }
                        hash ^= u64::from(u32::from_le_bytes(pixel.0));
                        hash = hash.wrapping_mul(0x100000001b3);
                    }
                }
                report(&format!("Servo region x={start} ink={count} hash={hash:016x}\n"));
            }
            return Ok(());
        }
        if started.elapsed() > Duration::from_secs(30) { return Err("WebView timed out".into()); }
        thread::park_timeout(Duration::from_millis(16));
    }
}

#[no_mangle]
extern "C" fn _start() -> ! {
    unsafe { __libc_init_array() };
    std::panic::set_hook(Box::new(|info| report(&format!("Browser panic: {info}\n"))));
    let status = match render() {
        Ok(()) => 0,
        Err(err) => { report(&format!("{err}\n")); 1 }
    };
    unsafe { exit(status) }
}
