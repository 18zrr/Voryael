//! Interactive embedder. All WebViews share one software painter; only the
//! selected tab is visible and receives desktop input.
use super::{syscall::call, window_abi as event};
use dpi::PhysicalSize;
use servo::{
    Code, DeviceIntPoint, DeviceIntRect, DeviceIntSize, DevicePoint, InputEvent, Key, KeyState,
    KeyboardEvent, LoadStatus, Location, Modifiers, MouseButton, MouseButtonAction, MouseButtonEvent,
    MouseMoveEvent, NamedKey, RenderingContext, Servo, WebView, WebViewBuilder, WebViewDelegate,
    WheelDelta, WheelEvent, WheelMode,
};
use std::{cell::{Cell, RefCell}, rc::Rc, thread, time::Duration};
use url::Url;

pub(super) fn configuration() -> Option<(PhysicalSize<u32>, bool, bool)> {
    let word = unsafe { call(64, 0, 0, 0) };
    (word >= 0).then(|| (PhysicalSize::new(word as u32 & 0xffff, (word as u32) >> 16),
                         word & (1 << 32) != 0, word & (1 << 33) != 0))
}

#[derive(Default)]
struct Tab {
    dirty: Cell<bool>,
    initialized: Cell<bool>,
    crash: RefCell<Option<String>>,
}

impl WebViewDelegate for Tab {
    fn notify_new_frame_ready(&self, _: WebView) { self.dirty.set(true); }
    fn notify_load_status_changed(&self, _: WebView, state: LoadStatus) {
        if state == LoadStatus::Complete { self.initialized.set(true); }
    }
    fn notify_crashed(&self, _: WebView, reason: String, _: Option<String>) {
        self.crash.replace(Some(reason));
    }
}

fn new_tab(servo: &Servo, context: Rc<dyn RenderingContext>, url: Url) -> (WebView, Rc<Tab>) {
    let tab = Rc::new(Tab::default());
    let view = WebViewBuilder::new(servo, context).delegate(tab.clone()).url(url).build();
    view.notify_theme_change(servo::Theme::Dark);
    (view, tab)
}

fn destination(text: &str) -> Option<Url> {
    let text = text.trim();
    if text.is_empty() { return None; }
    let url = if text.contains("://") { Url::parse(text) }
              else { Url::parse(&format!("https://{text}")) }.ok()?;
    matches!(url.scheme(), "http" | "https" | "file").then_some(url)
}

fn send_input(view: &WebView, kind: u32, a: u32, b: u32, c: u32, text: &str) {
    let point = DevicePoint::new(a as f32, b as f32).into();
    let input = match kind {
        event::POINTER_MOVE => InputEvent::MouseMove(MouseMoveEvent::new(point)),
        event::POINTER_DOWN | event::POINTER_UP => {
            let action = if kind == event::POINTER_DOWN { MouseButtonAction::Down } else { MouseButtonAction::Up };
            let button = match c {
                1 => MouseButton::Primary, 2 => MouseButton::Auxiliary, 3 => MouseButton::Secondary,
                _ => return,
            };
            InputEvent::MouseButton(MouseButtonEvent::new(action, button, point))
        }
        event::SCROLL => {
            let (x, y) = match c { 4 => (0., 48.), 5 => (0., -48.), 6 => (48., 0.), 7 => (-48., 0.), _ => return };
            InputEvent::Wheel(WheelEvent::new(WheelDelta { x, y, z: 0., mode: WheelMode::DeltaPixel },
                                               point, Modifiers::empty()))
        }
        event::KEY => {
            let key = if text.chars().count() == 1 { Key::Character(text.into()) }
                      else if let Ok(name) = text.parse::<NamedKey>() { Key::Named(name) }
                      else { return };
            let mut mods = Modifiers::empty();
            mods.set(Modifiers::SHIFT, b & 1 != 0);
            mods.set(Modifiers::CONTROL, b & 2 != 0);
            mods.set(Modifiers::ALT, b & 4 != 0);
            let state = if a == 0 { KeyState::Up } else { KeyState::Down };
            InputEvent::Keyboard(KeyboardEvent::new_without_event(state, key, Code::Unidentified,
                Location::Standard, mods, c != 0, false))
        }
        _ => return,
    };
    view.notify_input_event(input);
}

fn status(text: &str) {
    unsafe { call(69, text.as_ptr().addr(), text.len(), 0); }
}

fn download(url: Url, cancel: tokio::sync::oneshot::Receiver<()>) -> Result<(String, Vec<u8>), String> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let bytes = runtime.block_on(async {
        tokio::select! {
            _ = cancel => Err("Download cancelled".to_owned()),
            result = tokio::time::timeout(Duration::from_secs(30), super::fetch::get(url.clone(), &[])) => {
                result.map_err(|_| "Download timed out")?.map_err(|e| e.to_string())
            }
        }
    })?;
    let name: String = url.path_segments().and_then(|mut s| s.next_back()).unwrap_or("")
        .chars().take(40).map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    let name = name.trim_start_matches('.');
    Ok((if name.is_empty() { "download".into() } else { name.into() }, bytes))
}

pub(super) fn run(servo: &Servo, context: Rc<dyn RenderingContext>, home: Url,
                  mut reduce_motion: bool) -> Result<(), String> {
    let mut tabs = vec![new_tab(servo, context.clone(), home.clone())];
    let mut active = 0;
    tabs[0].0.show();
    let mut last_location = None;
    let mut focus = None;
    let mut buf = [0u8; 2064];
    let profile = super::profile::Profile::open().map_err(|e| e.to_string())?;
    let mut worker: Option<thread::JoinHandle<Result<(String, Vec<u8>), String>>> = None;
    let mut cancel_download: Option<tokio::sync::oneshot::Sender<()>> = None;
    loop {
        let (size, focused, reduce) = configuration().ok_or("Browser window disconnected")?;
        if reduce != reduce_motion {
            servo.set_preference("layout_prefers_reduced_motion", servo::PrefValue::Bool(reduce));
            reduce_motion = reduce;
        }
        if size != context.size() { tabs[active].0.resize(size); }
        // The builder's initial navigation is asynchronous. Let the local
        // start page commit before it can race an already queued URL request.
        while tabs[active].1.initialized.get() {
            let len = unsafe { call(66, buf.as_mut_ptr().addr(), buf.len(), 0) };
            if len == 0 { break; }
            if len < 16 || len as usize > buf.len() { return Err("invalid Browser window event".into()); }
            let word = |i| u32::from_le_bytes(buf[i..i+4].try_into().unwrap());
            let kind = word(0);
            let text = std::str::from_utf8(&buf[16..len as usize]).unwrap_or("");
            let view = &tabs[active].0;
            match kind {
                event::NAVIGATE => if let Some(url) = destination(text) { view.load(url); },
                event::BACK => { view.go_back(1); }
                event::FORWARD => { view.go_forward(1); }
                event::RELOAD => view.reload(),
                event::BOOKMARK => {
                    if let Some(url) = view.url().filter(|url| matches!(url.scheme(), "http" | "https")) {
                        match profile.record(&url, true) {
                            Ok(()) => status(if profile.persistent { "Bookmark saved" } else { "Bookmark saved for this session" }),
                            Err(_) => status("Could not save bookmark"),
                        }
                    }
                }
                event::BOOKMARKS | event::HISTORY => match profile.list(kind == event::BOOKMARKS) {
                    Ok(page) => view.load(page),
                    Err(_) => status("Could not read profile"),
                },
                event::DOWNLOAD => {
                    if worker.is_some() {
                        if let Some(cancel) = cancel_download.take() { let _ = cancel.send(()); }
                        unsafe { call(68, 0, 0, 0); }
                        status("Download cancelled");
                    } else if let Some(url) = view.url().filter(|u| matches!(u.scheme(), "http" | "https")) {
                        let (cancel, receiver) = tokio::sync::oneshot::channel();
                        match thread::Builder::new().name("Download".into()).spawn(move || download(url, receiver)) {
                            Ok(job) => { worker = Some(job); cancel_download = Some(cancel); status("Downloading (Save again to cancel)"); }
                            Err(_) => { unsafe { call(68, 0, 0, 0); } status("Cannot start download"); }
                        }
                    } else {
                        unsafe { call(68, 0, 0, 0); }
                        status("Open an HTTP or HTTPS address to download");
                    }
                }
                event::NEW_TAB | event::NEXT_TAB | event::CLOSE_TAB => {
                    if kind == event::NEW_TAB && tabs.len() >= 8 { continue; }
                    view.set_focused(false);
                    view.hide();
                    match kind {
                        event::NEW_TAB => {
                            tabs.push(new_tab(servo, context.clone(), home.clone()));
                            active = tabs.len() - 1;
                        }
                        event::CLOSE_TAB if tabs.len() > 1 => {
                            tabs.remove(active);
                            active = active.min(tabs.len() - 1);
                        }
                        event::CLOSE_TAB => tabs[0].0.load(home.clone()),
                        _ => active = (active + 1) % tabs.len(),
                    }
                    tabs[active].0.show();
                    tabs[active].1.dirty.set(true);
                    focus = None;
                }
                _ => send_input(view, kind, word(4), word(8), word(12), text),
            }
        }
        let (view, tab) = &tabs[active];
        if focus != Some(focused) { view.set_focused(focused); focus = Some(focused); }
        servo.spin_event_loop();
        if worker.as_ref().is_some_and(|job| job.is_finished()) {
            let result = worker.take().unwrap().join();
            if cancel_download.take().is_some() {
                match result {
                    Ok(Ok((name, data))) => {
                        let packet = [name.as_ptr().addr(), name.len()];
                        let saved = unsafe { call(68, packet.as_ptr().addr(), data.as_ptr().addr(), data.len()) };
                        status(if saved == 0 { "Saved to Downloads" } else { "Cannot save to Downloads" });
                    }
                    _ => { unsafe { call(68, 0, 0, 0); } status("Download failed"); }
                }
            }
        }
        if let Some(reason) = tab.crash.take() { return Err(reason); }
        let location = (view.url(), active, tabs.len());
        if last_location.as_ref() != Some(&location) {
            let text = location.0.as_ref().map_or("", Url::as_str);
            if let Some(url) = location.0.as_ref() {
                if profile.record(url, false).is_err() { status("Cannot save history"); }
            }
            let label = if text.starts_with("data:") { "Browser library" }
                else if text.len() <= 2048 { text } else { "Address exceeds display limit" };
            unsafe { call(67, label.as_ptr().addr(), label.len(), (tabs.len() << 16) | (active + 1)); }
            last_location = Some(location);
        }
        if tab.dirty.replace(false) {
            view.paint();
            context.present();
            let rect = DeviceIntRect::from_origin_and_size(DeviceIntPoint::zero(),
                DeviceIntSize::new(size.width as i32, size.height as i32));
            if let Some(image) = context.read_to_image(rect) {
                unsafe { call(65, image.as_ptr().addr(), size.width as usize, size.height as usize); }
            }
        }
        thread::park_timeout(Duration::from_millis(16));
    }
}
