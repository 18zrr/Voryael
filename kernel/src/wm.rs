//! Native Voryael UI software compositor.
//!
//! A cached wallpaper and a full-screen frame buffer live in normal RAM. Every
//! dirty frame is composed there (windows, taskbar, Start menu, cursor) and
//! then blitted to the linear framebuffer in one pass, which avoids the
//! per-pixel flicker of drawing directly to VRAM.
//!
//! Interaction is keyboard plus PS/2 mouse: click to focus, drag title bars,
//! minimise/maximise/close, use the taskbar and the Start menu.

use core::mem;
mod files;
mod caret;
mod prefs;
mod wallpaper;
pub(crate) use wallpaper::Wallpaper;
mod context;
mod monitor;
mod screenshot;
#[cfg(feature = "installed-system")]
pub(crate) mod surface;
pub use screenshot::capture as capture_screenshot;
pub use monitor::key as monitor_key;
mod settings;
pub(crate) use settings::network_action;
mod control;
pub(crate) mod tiling;
use settings::Page;
pub use context::key as context_key;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use alloc::vec::Vec;

use crate::display;
use crate::font::{blend, COL_PITCH, GLYPH_HEIGHT, ROW_PITCH};
use crate::ui_art;
use voryael_ui::Theme;
use voryael_ui::geometry::Rect;
use voryael_ui::scene::{self, Plan, Request};
#[cfg(feature = "installed-system")]
use crate::native::ipc::scene::Client;
use voryael_ui::{design, motion::{Preset, Transition}};
mod palette;
mod overview;
mod panel;
mod dock;
mod editor;
use panel::backend_label;
use voryael_ui::motion::Spring;
#[cfg(feature = "native-run")]
mod browser_window;
#[cfg(feature = "native-run")]
use crate::native::desktop as native_browser;
pub use palette::overlay_key;
use crate::framebuffer as fb;
use crate::keyboard::{Key, KeyEvent};
use crate::logo;
use crate::{diagnostics, net, limine, mouse, rtc, start_menu, timer};

const MAX_WINDOWS: usize = scene::WINDOWS;
const TITLEBAR_H: usize = 40;
const MAX_SURFACE_PIXELS: usize = display::MAX_WIDTH * display::MAX_HEIGHT;
static SURFACE_CAPACITY: AtomicUsize = AtomicUsize::new(0);
const DISPLAY_CARD_H: usize = 214;
const DISPLAY_PRESETS: [(usize, usize, &str); 4] = [
    (1280, 720, "720p"),
    (1920, 1080, "1080p"),
    (2560, 1440, "1440p"),
    (3840, 2160, "4K"),
];
const CUSTOM_CAPACITY: usize = 12;

const FG: u32 = Theme::DARK.text;
const MUTED: u32 = Theme::DARK.muted;
const CLOSE_HOVER: u32 = 0x00E8_1111;
const SHADOW: u32 = 0x0002_060C;

pub(crate) const ACCENTS: [u32; 4] = [Theme::DARK.accent, 0x0085_DDD0, 0x008D_BDFF, 0x00FF_BA8C];

#[cfg(feature="installed-system")]
pub(crate) fn setup_preferences(record:&[u8;512],slot:usize){
    use prefs::Prefs;
    use voryael_storage::FsError;
    if slot!=0 || !matches!(crate::fs::volume(|fs|fs.resolve("voryael.prefs")),Err(FsError::FileNotFound)){return;}
    let mut prefs=Prefs::DEFAULT;
    prefs.accent=record[290].min(3);
    prefs.wallpaper = Wallpaper::from_id(record[291]).unwrap_or(Wallpaper::DEFAULT);
    prefs.reduced_motion=record[206]&4!=0;
    if record[206]&1!=0 {prefs.style.glass=0;}
    if prefs.save().is_err(){diagnostics::serial_puts("[oobe] could not seed desktop preferences\n");}
}
pub(crate) const ACCENT_NAMES: [&str; 4] = ["Lilac", "Mint", "Sky", "Apricot"];

static DIRTY: AtomicBool = AtomicBool::new(false);
static LOGGED_OUT: AtomicBool = AtomicBool::new(false);
static SAFE_MODE: AtomicBool = AtomicBool::new(false);
static NEXT_FRAME: AtomicU64 = AtomicU64::new(0);
static LAST_MINUTE: AtomicU64 = AtomicU64::new(u64::MAX);
static NEXT_CLOCK_CHECK: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WindowKind {
    Files,
    Browser,
    Terminal,
    Monitor,
    Settings,
    About,
    Control,
}

impl WindowKind {
    fn title(self) -> &'static str {
        match self {
            WindowKind::Files => "Voryael Explorer",
            WindowKind::Browser => "Browser",
            WindowKind::Terminal => "Terminal",
            WindowKind::Monitor => "Voryael Monitor",
            WindowKind::Settings => "Voryael Settings",
            WindowKind::About => "About Voryael",
            WindowKind::Control => "Control Center",
        }
    }

    fn icon(self) -> usize {
        match self {
            WindowKind::Terminal => 0,
            WindowKind::Monitor => 1,
            WindowKind::Settings => 2,
            WindowKind::About => 3,
            WindowKind::Browser => 5,
            WindowKind::Files => 6,
            WindowKind::Control => 2,
        }
    }
}

#[derive(Clone, Copy)]
struct Window {
    calendar: Option<i16>,
    compact: bool,
    pinned: bool,
    space: usize,
    column: usize,
    percent: usize,
    tile: Option<tiling::Saved>,
    floating: bool,
    kind: WindowKind,
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    minimized: bool,
    maximized: bool,
    restore: (i32, i32, usize, usize),
    motion: Option<BoundsMotion>,
    scroll: usize,
    shortcut_help: bool,
}

impl Window {
    fn bounds(&self) -> Rect { Rect::new(self.x,self.y,self.w,self.h) }

    fn set_bounds(&mut self, r: Rect) {
        (self.x,self.y,self.w,self.h) = (r.x,r.y,r.w,r.h);
    }

    fn settle(&mut self) {
        if let Some(motion) = self.motion.take() { self.set_bounds(motion.to); }
    }

    fn animate_to(&mut self, target: Rect, duration: u64) {
        if duration == 0 || target == self.bounds() {
            self.motion = None;
            self.set_bounds(target);
            return;
        }
        let now = timer::ticks();
        let springs = self
            .motion
            .map(|m| m.springs)
            .unwrap_or_else(|| [self.x, self.y, self.w as i32, self.h as i32].map(|v| Spring::new(v, now)));
        self.motion = Some(BoundsMotion { springs, to: target });
    }

    fn enter(&mut self, duration: u64) {
        self.minimized = false;
        self.settle();
        let target = self.bounds();
        self.y += 8;
        self.animate_to(target,duration);
    }

    fn sample_bounds(&mut self, now: u64, duration: u64, d: voryael_ui::style::Details) -> bool {
        let Some(motion) = &mut self.motion else {
            return false;
        };
        let r = motion.to;
        let mut values = [r.x, r.y, r.w as i32, r.h as i32];
        let mut pending = false;
        for (spring, value) in motion.springs.iter_mut().zip(&mut values) {
            let (next, moving) = spring.sample(
                *value,
                now,
                if duration == 0 {
                    0
                } else if d.stiffness!=0 {
                    d.stiffness.into()
                } else if duration > 14 {
                    20
                } else {
                    14
                },
                d.damping.into(),
            );
            *value = next;
            pending |= moving;
        }
        self.set_bounds(Rect::new(
            values[0],
            values[1],
            values[2].max(1) as usize,
            values[3].max(1) as usize,
        ));
        if !pending {
            self.motion = None;
        }
        pending
    }

    fn max_scroll(self, page: Page) -> usize {
        let content: usize = match self.kind {
            WindowKind::Settings => settings::content_height(&self, page),
            WindowKind::Control if self.calendar.is_some() => 346,
            WindowKind::Control => control::content_height(self.compact),
            WindowKind::Monitor => 14 + 388 + 126 + 146 + 116 + 12,
            WindowKind::About => 12 + 78 + 82 + 7*24 + 20 + 12,
            _ => 0,
        };
        content.saturating_sub(self.h.saturating_sub(TITLEBAR_H + 2))
    }

    fn offset(self, page: Page) -> i32 { self.scroll.min(self.max_scroll(page)) as i32 }
}

#[derive(Clone, Copy)]
struct BoundsMotion {
    springs: [Spring; 4],
    to: Rect,
}

#[derive(Clone, Copy)]
struct Drag {
    window: usize,
    moved: bool,
    origin: (i32,i32,usize,usize),
    offset_x: i32,
    offset_y: i32,
}

#[derive(Clone, Copy)]
struct Resize {
    window: usize,
    start_x: i32,
    start_y: i32,
    start_w: usize,
    start_h: usize,
}

struct Wm {
    #[cfg(feature = "installed-system")]
    scene: Client,
    banner_until:u64,
    banner_start:u64,
    banner_id:u64,
    geometry: [Option<Rect>;7],
    colors: design::Colors,
    departure:Option<(Rect,Rect,usize,Transition)>,
    control_cursor:Option<usize>,
    search_history:Option<Vec<alloc::string::String>>,
    icons: Vec<u8>,
    glass_cache: [core::cell::RefCell<voryael_ui::paint::GlassCache>; 3],
    space_names: [[u8; 12]; MAX_WINDOWS+1],
    #[cfg(feature="installed-system")]
    app_surface: surface::Surface,
    space: usize,
    empty: usize,
    fullscreen: Option<(usize, Rect)>,
    margin: usize,
    overview: Option<usize>,
    pickup: Option<usize>,
    overview_light: Transition,
    editor: Option<editor::Editor>,
    editor_second: u64,
    widget_drag: Option<(usize,i32, i32)>,
    tiling: bool,
    tile_gap: usize,
    last_pointer: (i32, i32),
    caret: core::cell::RefCell<caret::Caret<GLYPH_HEIGHT>>,
    blink_frames: u64,
    samples: [u16; 128],
    sampled: usize,
    frames: u64,
    cursor_frames: u64,
    pixels_sent: u64,
    focus_light: [Transition; MAX_WINDOWS],
    bar: dock::Dock,
    other_files: [Option<alloc::boxed::Box<files::Files>>;MAX_WINDOWS],
    primary_files: Option<usize>,
    start_light: Transition,
    menu_reveal: Transition,
    overlay_light: Transition,
    motion_pending: bool,
    search: Option<palette::Search>,
    confirm_action: Option<palette::Confirmation>,
    monitor: monitor::Monitor,
    settings_page: Page,
    confirm_defaults: bool,
    copied_until: u64,
    context: Option<(i32, i32, usize)>,
    clock: Option<rtc::DateTime>,
    files: files::Files,
    prefs: prefs::Prefs,
    pending_preferences: Option<prefs::Prefs>,
    save_failed: bool,
    initialized: bool,
    width: usize,
    height: usize,
    wallpaper: Vec<u32>,
    frame: Vec<u32>,
    presented: Vec<u32>,
    windows: [Option<Window>; MAX_WINDOWS],
    order: [usize; MAX_WINDOWS],
    order_len: usize,
    accent: u32,
    dragging: Option<Drag>,
    resizing: Option<Resize>,
    browser_buttons: u8,
    #[cfg(feature = "native-run")]
    browser_controls: browser_window::Controls,
    display_input: [u8; CUSTOM_CAPACITY],
    display_input_len: usize,
    display_input_active: bool,
    display_status: [u8; 64],
    display_status_len: usize,
}

impl Wm {
    const fn new() -> Self {
        Wm {
            #[cfg(feature = "installed-system")]
            scene: Client::New,
            departure:None,
            control_cursor:None,
            search_history:None,
            icons:Vec::new(),
            glass_cache: [const {core::cell::RefCell::new(voryael_ui::paint::GlassCache::new())};3],
            space_names: [[0;12];MAX_WINDOWS+1],
            #[cfg(feature="installed-system")]
            app_surface:surface::Surface::new(),
            last_pointer: (-1, -1),
            caret: core::cell::RefCell::new(caret::Caret::new()),
            blink_frames: 0,
            space: 0,
            empty: 0,
            fullscreen: None,
            margin: 12,
            overview: None,
            pickup: None,
            overview_light: Transition::OFF,
            editor: None,
            editor_second: 0,
            widget_drag: None,
            tiling: false,
            tile_gap: 12,
            samples: [0; 128],
            sampled: 0,
            frames: 0,
            cursor_frames: 0,
            pixels_sent: 0,
            focus_light: [Transition::OFF; MAX_WINDOWS],
            bar: dock::Dock::new(),
            other_files:[const{None};MAX_WINDOWS],
            primary_files:None,
            start_light: Transition::OFF,
            menu_reveal: Transition::OFF,
            overlay_light: Transition::OFF,
            motion_pending: false,
            search: None,
            confirm_action: None,
            monitor: monitor::Monitor::new(),
            settings_page: Page::System,
            confirm_defaults: false,
            copied_until: 0,
            context: None,
            clock: None,
            files: files::Files::new(),
            prefs: prefs::Prefs::DEFAULT,
            pending_preferences: None,
            save_failed: false,
            initialized: false,
            width: 0,
            height: 0,
            wallpaper: Vec::new(),
            frame: Vec::new(),
            presented: Vec::new(),
            windows: [None; MAX_WINDOWS],
            order: [0; MAX_WINDOWS],
            order_len: 0,
            accent: ACCENTS[0],
            colors: design::Appearance::DEFAULT.base_colors(ACCENTS[0]),
            geometry: [None;7],
            banner_until:0,
            banner_start:0,
            banner_id:0,
            dragging: None,
            resizing: None,
            browser_buttons: 0,
            #[cfg(feature = "native-run")]
            browser_controls: browser_window::Controls::new(),
            display_input: [0; CUSTOM_CAPACITY],
            display_input_len: 0,
            display_input_active: false,
            display_status: [0; 64],
            display_status_len: 0,
        }
    }
}

static WM: crate::sync::SpinLock<Wm> = crate::sync::SpinLock::new(Wm::new());

impl Wm {
    fn plan(&self) -> Option<&(Request, Plan)> {
        #[cfg(feature = "installed-system")]
        { self.scene.plan() }
        #[cfg(not(feature = "installed-system"))]
        { None }
    }
}

/// Only the desktop task changes this state. Dispatch outside all locks;
/// consumers also check that the corresponding layout inputs still match.
#[cfg(feature = "installed-system")]
fn refresh_layout(mut wm: crate::sync::SpinLockGuard<'static, Wm>) -> crate::sync::SpinLockGuard<'static, Wm> {
    if !wm.initialized || matches!(wm.scene, Client::Offline) || crate::setup::session_uid() == 0 {
        return wm;
    }
    let request = Request {
        dock: wm.launchers(&wm.dock_groups()),
        view: scene::View {
            panel: wm.status_layout().map_or(scene::EMPTY, |(panel, _, _)| panel),
            ..wm.overview_view()
        },
        strips: core::array::from_fn(|i| wm.strip(i).0),
    };
    if wm.plan().is_some_and(|(previous, _)| *previous == request) { return wm; }
    let client = mem::take(&mut wm.scene);
    drop(wm);
    let client = if crate::cpu::pinned() || !crate::interrupt::interrupts_enabled() {
        client
    } else {
        client.update(request)
    };
    let mut wm = WM.lock();
    wm.scene = client;
    wm
}

#[cfg(feature = "installed-system")]
pub(crate) fn stop_layout() {
    let old = mem::replace(&mut WM.lock().scene, Client::Offline);
    drop(old);
}

/// Revoke transient interaction state before leaving the desktop.
#[cfg(feature="installed-system")]
pub(crate) fn suspend_session(){
    flush_preferences();
    let old = mem::take(&mut WM.lock().scene);
    drop(old);
    let mut wm=WM.lock();
    wm.cancel_edit();
    wm.bar.clear();
    wm.caret.get_mut().clear();
    wm.departure=None;
    wm.banner_until=0;
    wm.dragging=None;
    wm.resizing=None;
    wm.widget_drag=None;
    wm.pickup=None;
    wm.browser_buttons=0;
    wm.search_history=None;
    start_menu::forget();
    wm.presented.clear();
    for cache in &wm.glass_cache {
        cache.borrow_mut().clear();
        cache.replace(voryael_ui::paint::GlassCache::new());
    }
}

/// Return true if a shell power command must wait for an unsaved editor draft.
pub fn prompt_for_unsaved_draft() -> bool {
    WM.lock().prompt_for_unsaved_draft()
}

/// Open quick settings and notification history.
pub fn open_control() {
    let mut wm = WM.lock();
    if wm.initialized && !LOGGED_OUT.load(Ordering::Acquire) {
        start_menu::close();
        wm.context = None;
        wm.open_window(WindowKind::Control);
    }
}

fn welcome_button(width: usize, height: usize) -> Rect {
    Rect::new(width as i32/2-110, height as i32/2+20, 220, 44)
}

pub fn welcome_key(event: KeyEvent) -> bool {
    if !LOGGED_OUT.load(Ordering::Acquire) { return false; }
    if event.pressed && event.key == Key::Enter {
        LOGGED_OUT.store(false, Ordering::Release);
        invalidate();
    }
    true
}

/// An action that must run outside the window-manager lock.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Network(usize),
    Tab(crate::task::TabAction),
    #[cfg(feature="installed-system")]
    Foreground(&'static str),
    Logout,
    None,
    Disks,
    Shutdown,
    Restart,
    /// Apply a live display mode outside the window-manager lock.
    DisplayMode(usize, usize),
}

// ---------------------------------------------------------------------------
// Small geometry and drawing helpers
// ---------------------------------------------------------------------------

fn fill(
    frame: &mut [u32],
    stride: usize,
    height: usize,
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    color: u32,
) {
    if w == 0 || h == 0 {
        return;
    }
    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = ((x as i64 + w as i64).clamp(0, stride as i64)) as usize;
    let y1 = ((y as i64 + h as i64).clamp(0, height as i64)) as usize;
    if x0 >= x1 || y0 >= y1 || x0 >= stride || y0 >= height {
        return;
    }
    for row in y0..y1 {
        let start = row * stride;
        frame[start + x0..start + x1].fill(color);
    }
}

fn rounded_rect(
    frame: &mut [u32],
    stride: usize,
    height: usize,
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    radius: usize,
    color: u32,
) {
    let size = frame.len().min(stride.saturating_mul(height));
    voryael_ui::paint::rounded(&mut frame[..size], stride, Rect::new(x,y,w,h), radius, color);
}

/// Feather the rounded silhouette, skipping pixels that the window will cover.
fn soft_shadow(
    frame: &mut [u32],
    stride: usize,
    height: usize,
    x: i32,
    y: i32,
    w: usize,
    h: usize,
) {
    let right = x + w as i32;
    let bottom = y + h as i32;
    let outer = (x-14).max(0)..(right+14).min(stride as i32);
    for py in (y-8).max(0)..(bottom+20).min(height as i32) {
        let dy = (y+18-py).max(py-(bottom-6)).max(0);
        let mut shade = |px: i32| {
            let dx = (x+12-px).max(px-(right-12)).max(0);
            let a = (676 - dx*dx - dy*dy).clamp(0, 532) * 64 / 532;
            if a != 0 {
                let i = py as usize * stride + px as usize;
                frame[i] = blend(frame[i], SHADOW, a as u8);
            }
        };
        if py >= y && py < bottom {
            for px in outer.start..(x+12).min(outer.end) { shade(px); }
            for px in (right-12).max(outer.start)..outer.end { shade(px); }
        } else {
            for px in outer.clone() { shade(px); }
        }
    }
}

fn put(frame: &mut [u32], stride: usize, height: usize, x: i32, y: i32, color: u32) {
    if x < 0 || y < 0 {
        return;
    }
    let (x, y) = (x as usize, y as usize);
    if x < stride && y < height {
        frame[y * stride + x] = color;
    }
}

// Seven 32x32 RGBA tiles. User-supplied icons must already be decoded.
fn load_icons()->Vec<u8>{
    if safe_mode(){return Vec::new();}
    crate::fs::volume(|fs|{
        let id=fs.resolve("desktop.vicons")?;
        let bytes=fs.read_range(id,0,5+7*4096)?;
        if bytes.len()!=4+7*4096 || !bytes.starts_with(b"VI\x01\x07"){
            return Err(voryael_storage::FsError::InvalidPath);
        }
        Ok(bytes)
    }).unwrap_or_default()
}
impl Wm {
fn app_icon(&self,frame: &mut [u32], stride: usize, height: usize, x: i32, y: i32, size: usize, app: usize) {
    let tint = if self.prefs.details.icons==1 {self.accent}
        else if self.colors.light {blend(start_menu::APPS[app].1,0x15122e,122)}
        else {start_menu::APPS[app].1};
    rounded_rect(frame, stride, height, x, y, size, size, size / 4, blend(self.colors.bg, tint, 95));
    rounded_rect(frame, stride, height, x+1, y+1, size-2, size-2, size / 4, blend(self.colors.bg, tint, 36));
    for row in 0..size {
        for col in 0..size {
            let (px, py) = (x + col as i32, y + row as i32);
            if px >= 0 && py >= 0 && (px as usize) < stride && (py as usize) < height {
                let offset=app*1024 + row*32/size*32 + col*32/size;
                // VI1 has seven tiles; extra launcher entries retain native masks.
                let (tint,a)=if app<7 && self.prefs.details.icons==2 && !self.icons.is_empty(){
                    let p=&self.icons[4+offset*4..];
                    (u32::from_be_bytes([0,p[0],p[1],p[2]]),p[3])
                }else{(tint,ui_art::ICONS[offset])};
                let i = py as usize * stride + px as usize;
                frame[i] = blend(frame[i], tint, a);
            }
        }
    }
}
}

fn draw_text(
    frame: &mut [u32],
    stride: usize,
    height: usize,
    x: i32,
    y: i32,
    max_x: i32,
    text: &str,
    color: u32,
) {
    ui_art::text(x, y, max_x, text, |px, py, a| {
        if px >= 0 && py >= 0 && (px as usize) < stride && (py as usize) < height {
            let i = py as usize * stride + px as usize;
            frame[i] = blend(frame[i], color, a);
        }
    });
}

fn draw_text_centered(
    frame: &mut [u32],
    stride: usize,
    height: usize,
    center_x: i32,
    y: i32,
    text: &str,
    color: u32,
) {
    let width = ui_art::text_width(text);
    draw_text(
        frame,
        stride,
        height,
        center_x - width / 2,
        y,
        center_x + width / 2 + 1,
        text,
        color,
    );
}

fn draw_line(
    frame: &mut [u32],
    stride: usize,
    height: usize,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: u32,
) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut error = dx + dy;
    let (mut x, mut y) = (x0, y0);
    loop {
        put(frame, stride, height, x, y, color);
        if x == x1 && y == y1 {
            break;
        }
        let doubled = error * 2;
        if doubled >= dy {
            error += dy;
            x += sx;
        }
        if doubled <= dx {
            error += dx;
            y += sy;
        }
    }
}

struct TextBuffer {
    bytes: [u8; 56],
    len: usize,
}

impl core::fmt::Write for TextBuffer {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let mut count = s.len().min(self.bytes.len() - self.len);
        while !s.is_char_boundary(count) { count -= 1; }
        self.push_str(&s[..count]);
        if count == s.len() { Ok(()) } else { Err(core::fmt::Error) }
    }
}

impl TextBuffer {
    fn formatted(args: core::fmt::Arguments<'_>) -> Self {
        let mut text = Self::new();
        let _ = core::fmt::write(&mut text, args);
        text
    }

    fn date(t: rtc::DateTime) -> Self {
        let mut text = Self::new();
        let _ = rtc::write_date(&mut text, t);
        text
    }

    fn time(t: rtc::DateTime) -> Self {
        let mut text = Self::new();
        text.push_time(t.hour, t.minute);
        text
    }

    fn new() -> Self {
        TextBuffer {
            bytes: [0; 56],
            len: 0,
        }
    }

    fn push(&mut self, byte: u8) {
        if self.len < self.bytes.len() {
            self.bytes[self.len] = byte;
            self.len += 1;
        }
    }

    fn push_str(&mut self, text: &str) {
        for &byte in text.as_bytes() {
            self.push(byte);
        }
    }

    fn push_dec(&mut self, mut value: u64) {
        if value == 0 {
            self.push(b'0');
            return;
        }
        let mut digits = [0u8; 20];
        let mut index = digits.len();
        while value > 0 {
            index -= 1;
            digits[index] = b'0' + (value % 10) as u8;
            value /= 10;
        }
        for &digit in &digits[index..] {
            self.push(digit);
        }
    }

    fn push_signed(&mut self, value: i32) {
        if value < 0 {
            self.push(b'-');
            self.push_dec(value.unsigned_abs() as u64);
        } else {
            self.push_dec(value as u64);
        }
    }

    fn push_time(&mut self, hour: u8, minute: u8) {
        let pm = hour>=12;
        let hour=if rtc::twelve_hour(){(hour+11)%12+1}else{hour};
        if hour < 10 {
            self.push(b'0');
        }
        self.push_dec(hour as u64);
        self.push(b':');
        if minute < 10 {
            self.push(b'0');
        }
        self.push_dec(minute as u64);
        if rtc::twelve_hour(){self.push_str(if pm{" PM"}else{" AM"});}
    }

    fn push_hex_rgb(&mut self, value: u32) {
        const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
        self.push(b'#');
        for shift in [16u32, 8, 0] {
            let byte = ((value >> shift) & 0xFF) as usize;
            self.push(DIGITS[byte >> 4]);
            self.push(DIGITS[byte & 0x0F]);
        }
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

/// Whether the compositor owns the screen.
pub fn initialized() -> bool {
    WM.lock().initialized
}

/// Reduce visual effects for the "safe graphics" Limine entry.
pub fn set_safe_mode(enabled: bool) {
    SAFE_MODE.store(enabled, Ordering::Relaxed);
}

/// Whether the compositor is running with reduced effects.
pub fn safe_mode() -> bool {
    SAFE_MODE.load(Ordering::Relaxed)
}

/// Mark the desktop as needing a repaint.
pub fn invalidate() {
    DIRTY.store(true, Ordering::Release);
}

/// The desktop task is the sole mode setter. Prepare all three buffers
/// before programming a mode; publishing them never acquires the GPU lock.
/// A secondary scanout retains enough room for immediate firmware recovery.
pub(crate) struct Viewport {
    width: usize,
    height: usize,
    replacement: Option<[Vec<u32>; 3]>,
}

impl Viewport {
    pub(crate) fn prepare(width: usize, height: usize, secondary: bool) -> Result<Self, &'static str> {
        Self::reserve(width, height, secondary, None)
    }

    fn reserve(width: usize, height: usize, secondary: bool, initial: Option<Wallpaper>) -> Result<Self, &'static str> {
        let firmware = if secondary {
            let (w, h) = fb::dimensions();
            w.saturating_mul(h)
        } else { 0 };
        let count = width.saturating_mul(height).max(firmware);
        if width == 0 || height == 0 || count > MAX_SURFACE_PIXELS {
            return Err("unsupported compositor size");
        }
        let current = SURFACE_CAPACITY.load(Ordering::Acquire);
        let replacement = if count == current {
            None
        } else {
            let mut wallpaper = Vec::new();
            let mut frame = Vec::new();
            let mut presented = Vec::new();
            let reserved = wallpaper.try_reserve_exact(count).is_ok();
            if let Some(artwork) = initial.filter(|_| reserved) {
                // At startup the two other surfaces are still empty. Decode
                // here so the large RGB scratch space can be returned before
                // reserving them, outside WM and before programming the mode.
                wallpaper.resize(width * height, 0);
                fill_wallpaper(&mut wallpaper, width, height, artwork);
                crate::allocator::reclaim();
            }
            if reserved && frame.try_reserve_exact(count).is_ok() && presented.try_reserve_exact(count).is_ok() {
                Some([wallpaper, frame, presented])
            } else if count <= current {
                // Shrinking under pressure can always reuse the old buffers.
                None
            } else {
                return Err("insufficient memory for compositor");
            }
        };
        Ok(Self { width, height, replacement })
    }

    fn firmware(width: usize, height: usize, initial: Option<Wallpaper>) -> Result<Self, &'static str> {
        display::validate(width, height)?;
        let plan = Self::reserve(width, height, false, initial)?;
        display::set_mode(width, height)?;
        Ok(plan)
    }

    fn install(self, wm: &mut Wm) {
        let mut rendered = false;
        if let Some([wallpaper, frame, presented]) = self.replacement {
            rendered = !wallpaper.is_empty();
            wm.wallpaper = wallpaper;
            wm.frame = frame;
            wm.presented = presented;
        }
        let pixels = self.width * self.height;
        let capacity = wm.wallpaper.capacity().min(wm.frame.capacity()).min(wm.presented.capacity());
        assert!(capacity >= pixels);
        SURFACE_CAPACITY.store(capacity, Ordering::Release);
        wm.width = self.width;
        wm.height = self.height;
        wm.wallpaper.resize(pixels, 0);
        wm.frame.resize(pixels, 0);
        if !rendered {
            fill_wallpaper(&mut wm.wallpaper, self.width, self.height, wm.prefs.wallpaper);
        }
        wm.frame.copy_from_slice(&wm.wallpaper);
        wm.update_accent();
        wm.presented.clear();
        mouse::set_bounds(self.width, self.height);
    }
}

/// Allocate the compositor surfaces and start with an empty desktop.
pub fn init() {
    if initialized() { return; }
    let prefs = prefs::Prefs::load();
    let saved = (!safe_mode() && prefs.width != 0)
        .then(|| Viewport::firmware(prefs.width as usize, prefs.height as usize, Some(prefs.wallpaper)).ok()).flatten();
    let (width, height) = fb::dimensions();
    if width == 0 || height == 0 { return; }
    let Some(plan) = saved.or_else(|| Viewport::reserve(width, height, false, Some(prefs.wallpaper)).ok()) else {
        diagnostics::serial_puts("[wm] insufficient memory for compositor\n");
        return;
    };

    let icons = load_icons();
    let mut wm = WM.lock();
    wm.prefs = prefs;
    wm.icons = icons;
    wm.tiling = prefs.style.layout != 0;
    wm.tile_gap = prefs.style.gap as usize;
    wm.margin = prefs.style.margin as usize;
    wm.files.restore_view(prefs.explorer);
    wm.accent = ACCENTS[prefs.accent as usize];
    plan.install(&mut wm);
    // Keep the capacity but start empty, so the first composite is a full
    // present; the damage path then compares only the active viewport.
    wm.initialized = true;
    drop(wm);

    diagnostics::serial_puts("[wm] compositor ");
    diagnostics::serial_put_dec(width as u64);
    diagnostics::serial_puts("x");
    diagnostics::serial_put_dec(height as u64);
    diagnostics::serial_puts(", mouse=");
    diagnostics::serial_put_dec(mouse::present() as u64);
    diagnostics::serial_puts("\n");

    invalidate();
}

/// Compose and present one frame immediately (used for boot and resets).
pub fn render_now() {
    if !initialized() {
        return;
    }
    // A modal framebuffer client or the splash may have replaced every pixel
    // without touching the compositor's previous-frame cache.
    WM.lock().presented.clear();
    render();
}

/// Transfer the Explorer document grant outside the compositor lock.
#[cfg(feature="installed-system")]
pub(crate) fn take_selected_app()->Option<(&'static str,alloc::string::String)>{
    WM.lock().files.selected_app.take()
}

/// Commit a complete broker copy. The desktop presents on its normal
/// refresh deadline, including when the client is parked for keyboard input.
#[cfg(feature = "installed-system")]
pub(crate) fn show_app_surface(pid: u32, rgba: &mut Vec<u8>, app: Option<u8>) {
    let mut wm = WM.lock();
    if wm.app_surface.commit(pid, rgba) {
        wm.bar.foreground = app;
        invalidate();
    }
}

#[cfg(feature = "installed-system")]
pub(crate) fn owns_app_surface(pid: u32) -> bool {
    WM.lock().app_surface.owned_by(pid)
}

#[cfg(feature = "installed-system")]
pub(crate) fn dismiss_app_surface(pid: u32) {
    let mut wm = WM.lock();
    if wm.app_surface.dismiss(pid) {
        wm.bar.foreground = None;
        invalidate();
    }
}

/// Apply a display mode requested from Settings. Runs outside the
/// window-manager lock so the compositor can rebuild itself afterwards.
pub fn apply_display(width: usize, height: usize) -> Result<(), &'static str> {
    match Viewport::firmware(width, height, None) {
        Ok(plan) => {
            on_display_change(plan);
            let mut wm = WM.lock();
            if wm.initialized {
                let mut text = TextBuffer::new();
                text.push_str("Applied ");
                text.push_dec(width as u64);
                text.push(b'x');
                text.push_dec(height as u64);
                wm.set_display_status(text.as_str());
                wm.prefs.width = width as u16;
                wm.prefs.height = height as u16;
                wm.save_preferences();
            }
            drop(wm);
            flush_preferences();
            invalidate();
            Ok(())
        }
        Err(message) => {
            let mut wm = WM.lock();
            if wm.initialized {
                wm.set_display_status(message);
            }
            drop(wm);
            invalidate();
            Err(message)
        }
    }
}

/// Rebuild the cached wallpaper and clamp windows after a mode change.
pub(crate) fn on_display_change(plan: Viewport) {
    let mut wm = WM.lock();
    if !wm.initialized { return; }
    wm.cancel_edit();
    wm.leave_fullscreen();
    wm.bar.clear();
    plan.install(&mut wm);

    wm.fit_panel();
    drop(wm);

    invalidate();
    render();
}

/// Keyboard handling for the Settings custom-resolution field. Returns an
/// action that the caller applies after releasing the window-manager lock.
pub fn settings_key(event: KeyEvent) -> Option<Action> {
    if !event.pressed {
        return None;
    }
    let mut wm = WM.lock();
    if !wm.initialized || !wm.settings_focused() || !wm.display_input_active {
        return None;
    }

    match event.key {
        Key::Char(byte) if byte.is_ascii_digit() || byte == b'x' || byte == b'X' => {
            if wm.display_input_len < CUSTOM_CAPACITY {
                let index = wm.display_input_len;
                wm.display_input[index] = byte;
                wm.display_input_len += 1;
                invalidate();
            }
            None
        }
        Key::Backspace => {
            if wm.display_input_len > 0 {
                wm.display_input_len -= 1;
                invalidate();
            }
            None
        }
        Key::Escape => {
            wm.display_input_active = false;
            wm.set_display_status("Custom resolution cancelled");
            invalidate();
            None
        }
        Key::Enter => {
            let input = &wm.display_input[..wm.display_input_len];
            match parse_dimensions(input) {
                Some((w, h)) => match display::validate(w, h) {
                    Ok(()) => {
                        wm.display_input_active = false;
                        Some(Action::DisplayMode(w, h))
                    }
                    Err(message) => {
                        wm.set_display_status(message);
                        invalidate();
                        None
                    }
                },
                None => {
                    wm.set_display_status("Type WIDTHxHEIGHT, for example 1920x1080");
                    invalidate();
                    None
                }
            }
        }
        _ => None,
    }
}

fn parse_dimensions(bytes: &[u8]) -> Option<(usize, usize)> {
    let separator = bytes
        .iter()
        .position(|byte| *byte == b'x' || *byte == b'X')?;
    let width = parse_decimal(&bytes[..separator])?;
    let height = parse_decimal(&bytes[separator + 1..])?;
    if width == 0 || height == 0 {
        return None;
    }
    Some((width, height))
}

fn parse_decimal(bytes: &[u8]) -> Option<usize> {
    if bytes.is_empty() {
        return None;
    }
    let mut value = 0usize;
    for byte in bytes {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add((*byte - b'0') as usize)?;
    }
    Some(value)
}

/// Save one coherent snapshot without keeping the compositor pinned across
/// a filesystem transaction. Also drain it before session/power transitions.
pub(crate) fn flush_preferences() -> bool {
    save_pending(true)
}

fn save_pending(retry: bool) -> bool {
    let snapshot = {
        let mut wm = WM.lock();
        if wm.save_failed && !retry { return false; }
        let Some(snapshot) = wm.pending_preferences.take() else { return true };
        snapshot
    };
    let saved = snapshot.save().is_ok();
    let message = if saved { "Preferences saved to disk" }
        else { "Session only: preferences could not be saved" };
    let mut wm = WM.lock();
    wm.set_display_status(message);
    // Retry an unsaved snapshot on the next explicit flush. Never retry
    // a failing volume at compositor frequency or overwrite a newer edit.
    if wm.pending_preferences.is_none() {
        wm.save_failed = !saved;
        if !saved { wm.pending_preferences = Some(snapshot); }
    }
    drop(wm);
    if !saved {
        diagnostics::serial_puts("[wm] preferences save failed\n");
        crate::notifications::post("Settings", message);
    }
    invalidate();
    saved
}

/// Called from the shell loop. Rates-limit redraws to roughly 100 Hz.
pub fn tick() {
    crate::allocator::reclaim();
    #[cfg(feature = "native-run")]
    crate::native::swap::reap();
    save_pending(false);
    display::gpu::poll();
    if !initialized() {
        return;
    }

    let now = timer::ticks();
    {
        let mut wm = WM.lock();
        wm.edit_tick(now);
        wm.banner_tick(now);
        wm.files.step_transfer(now,false);
        for files in wm.other_files.iter_mut().flatten(){files.step_transfer(now,false);}
        if wm.copied_until != 0 && now >= wm.copied_until {
            wm.copied_until = 0;
            invalidate();
        }
        let visible = wm
            .find(WindowKind::Monitor)
            .and_then(|i| wm.windows[i])
            .is_some_and(|w| wm.visible(w));
        let seconds = wm.prefs.sample_seconds;
        let sampling = visible || matches!(wm.prefs.style.widget,2|3)
            || wm.prefs.placement.extra.iter().any(|w|matches!(w.kind,2|3)) || wm.status_visible().is_some();
        if wm.monitor.update(now, sampling, seconds) {
            invalidate();
        }
    }
    #[cfg(feature = "native-run")]
    if native_browser::bundled() {
        let wm = WM.lock();
        if let Some(i) = wm.find(WindowKind::Browser) {
            let w = wm.windows[i].unwrap();
            let r = browser_window::viewport(&w);
            native_browser::configure(r.w, r.h, !wm.modal_surface() && wm.top_visible() == Some(i) && !w.minimized,
                                      wm.motion_duration() == 0);
            drop(wm);
            native_browser::tick();
        }
    }
    // Repaint when the wall-clock minute changes, even with no input events.
    if now >= NEXT_CLOCK_CHECK.load(Ordering::Relaxed) {
        NEXT_CLOCK_CHECK.store(now + 50, Ordering::Relaxed);
        let clock = rtc::local();
        let value = clock.map_or(u64::MAX - 1, |t|
            ((((t.year as u64 * 13 + t.month as u64) * 32 + t.day as u64) * 24
                + t.hour as u64) * 60) + t.minute as u64);
        WM.lock().clock = clock;
        if value != LAST_MINUTE.load(Ordering::Relaxed) {
            LAST_MINUTE.store(value, Ordering::Relaxed);
            invalidate();
        }
    }

    let wm = WM.lock();
    #[cfg(feature = "installed-system")]
    let pending = wm.app_surface.pending();
    #[cfg(not(feature = "installed-system"))]
    let pending = false;
    if !pending && !wm.caret.borrow().pending(now) && !DIRTY.load(Ordering::Acquire) && !wm.motion_pending && !wm.bar.pending
        && !wm.bar.wake(now) && mouse::position() == wm.last_pointer { return; }
    // Fractional deadlines preserve a 60 Hz target on a 100 Hz clock.
    // Never queue missed frames: sample the current time on the next paint.
    let now_scaled = now * 60;
    let deadline = NEXT_FRAME.load(Ordering::Relaxed);
    if now_scaled < deadline { return; }
    let interval = 6000 / wm.prefs.preset.fps();
    NEXT_FRAME.store(if now_scaled >= deadline + interval { now_scaled + interval }
        else { deadline + interval }, Ordering::Relaxed);
    drop(wm);
    render();
}

/// Handle context help before app shortcuts. Shift+F1 always reaches Launchpad.
pub fn shortcut_help_key(event: KeyEvent) -> bool {
    if start_menu::is_open() || event.alt && event.key == Key::Tab || event.key == Key::F(1) && event.shift {
        return false;
    }
    let mut wm = WM.lock();
    let Some(i) = wm.top_visible() else { return false };
    let w = wm.windows[i].as_mut().unwrap();
    if !matches!(w.kind, WindowKind::Files | WindowKind::Monitor) { return false; }
    if event.key == Key::F(1) {
        if !event.repeat { w.shortcut_help = !w.shortcut_help; }
    } else if w.shortcut_help {
        if event.key == Key::Escape { w.shortcut_help = false; }
    } else {
        return false;
    }
    invalidate();
    true
}

/// Toggle the Start menu.
pub fn toggle_menu() {
    let mut wm = WM.lock();
    if wm.initialized && !LOGGED_OUT.load(Ordering::Acquire) {
        wm.toggle_menu();
    }
}

/// Keyboard handling while the Start menu is open. Returns an action that must
/// be executed after the caller releases all window-manager locks.
pub fn menu_key(event: KeyEvent) -> Action {
    if !start_menu::is_open() || !event.pressed {
        return Action::None;
    }

    let session = start_menu::session();
    if matches!(event.key,Key::PageDown|Key::PageUp) {
        start_menu::filter(start_menu::group()+if event.key==Key::PageDown {1}else{start_menu::GROUPS.len()-1});
        invalidate();
        return Action::None;
    }
    if event.key == Key::Tab {
        let next = match (session,event.shift) {
            (None,false) => Some(0), (None,true) => Some(2),
            (Some(2),false) | (Some(0),true) => None,
            (Some(i),true) => Some(i-1), (Some(i),false) => Some(i+1),
        };
        start_menu::focus_session(next);
        invalidate();
        return Action::None;
    }
    if let Some(i) = session {
        match event.key {
            Key::Left => start_menu::focus_session(Some((i+2)%3)),
            Key::Right => start_menu::focus_session(Some((i+1)%3)),
            Key::Up => start_menu::focus_session(None),
            Key::Enter if !event.repeat => return WM.lock().session_action(i),
            Key::Escape => start_menu::close(),
            _ => {}
        }
        invalidate();
        return Action::None;
    }
    match event.key {
        Key::Escape => {
            start_menu::close();
            invalidate();
            Action::None
        }
        Key::Up | Key::Down | Key::Left | Key::Right => {
            let wm = WM.lock();
            let layout = wm.menu_layout();
            let step = match event.key {
                Key::Up => -(layout.cols as isize),
                Key::Down => layout.cols as isize,
                Key::Left => -1,
                _ => 1,
            };
            start_menu::move_selection(step, layout.cols, layout.rows);
            invalidate();
            Action::None
        }
        Key::Insert if !event.repeat=>{
            if let Some(app)=start_menu::selected_app(){WM.lock().toggle_pin(app as u8);}
            Action::None
        }
        Key::Enter => activate_selected(),
        Key::Backspace => {
            start_menu::backspace();
            invalidate();
            Action::None
        }
        Key::Char(byte) if (0x20..=0x7E).contains(&byte) => {
            start_menu::type_char(byte);
            invalidate();
            Action::None
        }
        _ => Action::None,
    }
}

/// True when the Settings custom-resolution field owns keyboard input.
pub fn settings_input_active() -> bool {
    let wm = WM.lock();
    wm.initialized && wm.settings_focused() && wm.display_input_active
}

/// Cycle open windows in stable slot order, including minimized windows.
pub fn cycle_window(reverse: bool) {
    let mut wm = WM.lock();
    let start = wm.top_visible().unwrap_or(if reverse { 0 } else { MAX_WINDOWS - 1 });
    for step in 1..=MAX_WINDOWS {
        let i = (start + if reverse { MAX_WINDOWS - step } else { step }) % MAX_WINDOWS;
        if wm.windows[i].is_some_and(|w| w.space == wm.space) {
            wm.restore_window(i);
            wm.focus_index(i);
            wm.dragging = None;
            wm.resizing = None;
            invalidate();
            break;
        }
    }
}

/// True when the terminal is the topmost visible window, so typed characters
/// belong to the shell.
pub fn terminal_focused() -> bool {
    let wm = WM.lock();
    if !wm.initialized {
        return true;
    }
    if wm.editor.is_some()
        || wm.overview.is_some()
        || wm.search.is_some()
        || wm.confirm_action.is_some()
        || start_menu::is_open()
    {
        return false;
    }
    match wm.top_visible() {
        Some(index) => wm
            .windows
            .get(index)
            .and_then(|window| *window)
            .map(|window| window.kind == WindowKind::Terminal)
            .unwrap_or(false),
        None => false,
    }
}

pub fn open_browser() {
    let mut wm = WM.lock();
    if wm.initialized {
        wm.open_window(WindowKind::Browser);
    } else {
        drop(wm);
        diagnostics::println("Browser requires the graphical desktop.");
    }
}

#[cfg(feature="native-run")]
pub(crate) fn navigate(url:&str){
    open_browser();
    native_browser::input(native_browser::event::NAVIGATE,0,0,0,url);
    invalidate();
}

pub fn browser_key(_event: KeyEvent) -> bool {
    #[allow(unused_mut)]
    let mut wm = WM.lock();
    if wm.top_visible().and_then(|i| wm.windows[i]).is_some_and(|w| w.kind == WindowKind::Browser) {
        #[cfg(feature = "native-run")]
        if native_browser::bundled() {
            if !start_menu::is_open() && wm.search.is_none() && wm.confirm_action.is_none() {
                wm.browser_controls.key(_event);
            }
            return true;
        }
        true
    } else {
        false
    }
}

/// Page through settings or system details that do not fit a short window.
pub fn scroll_key(key: Key) -> bool {
    if !matches!(key, Key::PageUp | Key::PageDown) { return false; }
    let mut wm = WM.lock();
    let Some(i) = wm.top_visible() else { return false };
    let settings_page = wm.settings_page;
    let w = wm.windows[i].as_mut().unwrap();
    let max = w.max_scroll(settings_page);
    if max == 0 { return false; }
    let page = (w.h - TITLEBAR_H - 24) as i32;
    w.scroll = (w.scroll.min(max) as i32 + if key == Key::PageDown {page} else {-page})
        .clamp(0, max as i32) as usize;
    invalidate();
    true
}

/// Drain queued mouse events and update the desktop. Runs in the shell task.
pub fn pump() -> Action {
    let mut wm = WM.lock();
    if !wm.initialized {
        return Action::None;
    }

    let mut action = Action::None;
    while let Some(event) = mouse::take_event() {
        if let Some(result) = wm.overlay_pointer(event) {
            if result != Action::None { return result; }
            continue;
        }
        if event.kind == mouse::EVENT_BUTTON_DOWN
            && !(event.button == mouse::BUTTON_LEFT && !start_menu::is_open() && wm.context.is_none()
                && matches!(wm.hit_test(event.x,event.y), Hit::Body(i)
                    if wm.windows[i].is_some_and(|w| w.kind == WindowKind::Files))) {
            wm.files.cancel_click();
        }
        if LOGGED_OUT.load(Ordering::Acquire) {
            if event.kind == mouse::EVENT_BUTTON_DOWN && event.button == mouse::BUTTON_LEFT
                && welcome_button(wm.width, wm.height).contains(event.x, event.y) {
                LOGGED_OUT.store(false, Ordering::Release);
            }
            invalidate();
            continue;
        }
        if wm.edit_pointer(event) {
            continue;
        }
        if wm.overview_pointer(event) {
            continue;
        }
        if wm.banner_click(event) {continue;}
        if start_menu::is_open() && event.kind==mouse::EVENT_BUTTON_DOWN && event.button==mouse::BUTTON_RIGHT{
            if let Hit::MenuApp(id)=wm.hit_test(event.x,event.y){wm.toggle_pin(id as u8);}
            continue;
        }
        if let Some(result)=wm.dock_pointer(event){
            if result!=Action::None{return result;}
            continue;
        }
        if wm.desktop_pointer(event) {
            continue;
        }
        if event.kind == mouse::EVENT_BUTTON_DOWN
            && event.button == mouse::BUTTON_RIGHT
            && matches!(wm.hit_test(event.x, event.y), Hit::Desktop)
        {
            start_menu::close();
            let area = wm.work_on_output(event.x);
            wm.context = Some((
                event.x.clamp(area.x, (area.right() - 220).max(area.x)),
                event.y.clamp(area.y, (area.bottom() - 196).max(area.y)), 0));
            invalidate();
            continue;
        }
        if wm.context.is_some() {
            if event.kind == mouse::EVENT_BUTTON_DOWN {
                wm.context_click(event.x,event.y);
                continue;
            }
        } else if wm.browser_pointer(event) { continue; }
        match event.kind {
            mouse::EVENT_MOVE => {
                wm.handle_move(event.x, event.y);
            }
            mouse::EVENT_BUTTON_DOWN if event.button == mouse::BUTTON_LEFT => {
                action = wm.handle_click(event.x, event.y);
            }
            mouse::EVENT_BUTTON_UP if event.button == mouse::BUTTON_LEFT => {
                invalidate(); // release pressed-state feedback
                if wm.dragging.is_some() || wm.resizing.is_some() {
                    if let Some(drag)=wm.dragging.filter(|d|d.moved) {
                        let area=wm.work_on_output(event.x);
                        let duration=wm.motion_duration();
                        if let Some(w)=wm.windows[drag.window].as_mut() {
                            if let Some(target)=voryael_ui::layout::snap(area,event.x,event.y) {
                                w.restore=drag.origin;
                                w.maximized=true;
                                w.animate_to(target,duration);
                            }
                        }
                    }
                    if let Some(i)=wm.dragging.filter(|d|d.moved).map(|d|d.window).or_else(||wm.resizing.map(|r|r.window)) {
                        if let Some(w)=wm.windows[i].filter(|w|!w.maximized && w.tile.is_none()){
                            wm.geometry[w.kind as usize]=Some(w.bounds());
                            if wm.prefs.placement.remember && w.w>=320 && w.h>=220 {
                                let mut bounds=w.bounds();
                                bounds.x=bounds.x.max(0);
                                wm.prefs.placement.windows[w.kind as usize]=Some(bounds);
                                wm.save_preferences();
                            }
                        }
                    }
                    wm.dragging = None;
                    wm.resizing = None;
                    invalidate();
                }
            }
            mouse::EVENT_WHEEL => {
                if wm.context.is_some() { continue; }
                if start_menu::is_open() {
                    let menu = wm.menu_layout();
                    if event.y < menu.clip_bottom && menu.grid.contains(event.x, event.y)
                        && start_menu::scroll(event.scroll, menu.cols, menu.rows, menu.count) {
                        invalidate();
                    }
                } else if !wm.dock().panel.contains(event.x, event.y) {
                    if let Some(i) = wm.window_at(event.x, event.y) {
                        let w = wm.windows[i].unwrap();
                        if w.shortcut_help || event.y < w.y + TITLEBAR_H as i32 { continue; }
                        if w.kind == WindowKind::Terminal {
                            fb::scroll_lines(event.scroll * 3);
                        } else if w.kind == WindowKind::Files {
                            if !wm.explorer_mut(i).wheel(&w, event.x, event.y, event.scroll) { continue; }
                        } else {
                            let max = w.max_scroll(wm.settings_page);
                            let old = w.scroll.min(max) as i32;
                            let offset = (old-event.scroll*42).clamp(0,max as i32);
                            if offset == old { continue; }
                            wm.windows[i].as_mut().unwrap().scroll = offset as usize;
                        }
                        invalidate();
                    }
                }
            }
            _ => {}
        }
        if action != Action::None {
            break;
        }
    }
    action
}

fn activate_selected() -> Action {
    let Some(app) = start_menu::selected_app() else {
        return Action::None;
    };
    start_menu::close();
    invalidate();
    WM.lock().launch(app)
}

// ---------------------------------------------------------------------------
// Compositor
// ---------------------------------------------------------------------------

fn render() {
    let started = timer::ticks();
    let dirty = DIRTY.swap(false, Ordering::AcqRel);

    let mut wm = WM.lock();
    if !wm.initialized {
        return;
    }
    if dirty { wm.sync_spaces(); }
    #[cfg(feature = "installed-system")]
    if dirty || matches!(wm.scene, Client::New) {
        wm = refresh_layout(wm);
    }
    let mut frame = mem::take(&mut wm.frame);
    let stride = wm.width;
    let height = wm.height;
    let pixels = stride.saturating_mul(height);
    if frame.len() < pixels || wm.wallpaper.len() < pixels {
        wm.frame = frame;
        return;
    }

    let (mouse_x, mouse_y) = mouse::position();
    let full = fb::take_display_changed() || wm.presented.len() != pixels;
    let bounds = Rect::new(0, 0, stride, height);
    let damage = |pos| ui_art::pointer_rect(pos, false).intersection(bounds)
        .unwrap_or(Rect::new(0, 0, 0, 0));
    let old = damage(wm.last_pointer);
    let new = damage((mouse_x, mouse_y));
    let scene_motion=wm.motion_pending;
    let was_animating = scene_motion || wm.bar.pending || wm.bar.wake(started);
    if dirty {
        wm.retile();
    }
    wm.advance_motion(mouse_x, mouse_y);
    let background = full || dirty || was_animating || wm.motion_pending || wm.bar.pending
        || wm.pointer_changes_scene(wm.last_pointer, (mouse_x, mouse_y));
    #[cfg(feature = "installed-system")]
    let updated = wm.app_surface.damage();
    #[cfg(not(feature = "installed-system"))]
    let updated = None::<core::ops::Range<usize>>;
    let blink = wm.caret.get_mut().pending(started);
    let scene = background || updated.is_some() || blink;
    let sent = if scene {
        let surface = &mut frame[..pixels];
        let strip = if blink {
            // The retained frame has no pointer; composite it once below
            // even if the pointer has moved across the blinking character.
            if !background && updated.is_none() {
                let accent = wm.accent;
                let changed = wm.caret.get_mut().update(surface, stride, started, accent);
                if let Some(r) = changed {
                    wm.invalidate_underlay(r);
                    wm.blink_frames += 1;
                }
                changed
            } else { None }
        } else if wm.modal_surface() {
            // Dock and window changes below a modal must preserve its pixels.
            #[cfg(feature = "installed-system")]
            if !background {
                wm.app_surface.draw(surface, stride, height, updated)
            } else { None }
            #[cfg(not(feature = "installed-system"))]
            None
        } else if full || dirty || scene_motion || wm.motion_pending { None }
        else {
            let strip = wm.redraw_dock(surface, mouse_x, mouse_y);
            if strip.is_some() { wm.caret.get_mut().revoke(); }
            strip
        };
        if strip.is_none() {
            wm.draw_scene(surface, mouse_x, mouse_y);
        }
        // Include the pointer in the same present as the scene. Keep a tiny
        // underlay so the retained RAM scene is again cursor-free afterwards.
        let mut underlay = [0; ui_art::POINTER_W * ui_art::POINTER_H];
        for (i,y) in (new.y..new.bottom()).enumerate() {
            let p = y as usize * stride + new.x as usize;
            underlay[i*new.w..(i+1)*new.w].copy_from_slice(&surface[p..p+new.w]);
        }
        ui_art::draw_pointer(surface, stride, (mouse_x, mouse_y), false);
        let rows = strip.map_or(0..height, |r| {
            if wm.last_pointer == (mouse_x, mouse_y) {
                r.y as usize..r.bottom() as usize
            } else {
                r.y.min(old.y).min(new.y) as usize..r.bottom().max(old.bottom()).max(new.bottom()) as usize
            }
        });
        let sent = wm.present_scene(surface, full,rows);
        for (i,y) in (new.y..new.bottom()).enumerate() {
            let p = y as usize * stride + new.x as usize;
            surface[p..p+new.w].copy_from_slice(&underlay[i*new.w..(i+1)*new.w]);
        }
        sent
    } else {
        old.copy(&frame, &mut wm.presented, stride);
        ui_art::draw_pointer(&mut wm.presented, stride, (mouse_x, mouse_y), false);
        for r in [old,new]{
            display::present(&wm.presented,stride,r);
        }
        wm.cursor_frames += 1;
        old.w * old.h + new.w * new.h
    };
    if scene {
        let slot = wm.sampled % 128;
        wm.samples[slot] = timer::ticks().saturating_sub(started).min(u16::MAX as u64) as u16;
        if wm.bar.pending && !wm.motion_pending && !dirty && !full {
            let ticks=wm.samples[slot];
            wm.bar.record_cost(ticks);
        }
        wm.sampled = wm.sampled.saturating_add(1);
    }
    wm.frames += 1;
    wm.pixels_sent += sent as u64;
    wm.last_pointer = (mouse_x, mouse_y);
    wm.frame = frame;
}

/// Last 128 scene composition and submission times in 10 ms timer units.
pub(crate) fn render_times() -> [usize; 4] {
    let (mut samples, n) = {
        let wm = WM.lock();
        (wm.samples, wm.sampled.min(128))
    };
    if n == 0 {
        return [0; 4];
    }
    samples[..n].sort_unstable();
    let percentile = |p: usize| samples[(n * p).div_ceil(100) - 1] as usize;
    [n, percentile(50), percentile(95), percentile(99)]
}

/// Cumulative compositor work. Snapshot before printing into the terminal.
pub fn frame_stats() -> (u64, u64, u64, u64, u64) {
    let wm = WM.lock();
    (timer::ticks(), wm.frames, wm.cursor_frames, wm.pixels_sent, wm.blink_frames)
}

impl Wm {
    fn toggle_menu(&mut self) {
        self.search = None;
        self.context = None;
        self.dragging = None;
        self.resizing = None;
        if start_menu::is_open() {
            start_menu::close();
        } else {
            start_menu::open(self.prefs.dock.pins);
        }
        invalidate();
    }

    fn menu_layout(&self) -> MenuLayout {
        let output=self.dock_output();
        MenuLayout::new(self.work_on_output(output.x), self.menu_reveal.value())
    }

    fn draw_scene(&self, frame: &mut [u32], mx: i32, my: i32) {
        self.caret.borrow_mut().clear();
        let (w,h) = (self.width,self.height);
        // Overview draws its own tinted wallpaper across the entire scene.
        if !LOGGED_OUT.load(Ordering::Acquire) && (self.overview.is_some() || self.overview_light.value() != 0) {
            self.draw_overview(frame);
            return;
        }
        frame.copy_from_slice(&self.wallpaper[..w*h]);
        if LOGGED_OUT.load(Ordering::Acquire) {
            let (cx,cy) = (w as i32/2,h as i32/2);
            voryael_ui::paint::panel(frame,w,Rect::new(cx-211,cy-137,422,247),24,self.colors.line,self.colors.bg);
            logo::draw(frame,w,h,cx-26,cy-126,52);
            draw_text_centered(frame,w,h,cx,cy-70,"Welcome to Voryael",self.colors.fg);
            draw_text_centered(frame,w,h,cx,cy-30,"Workspace closed. Ready for a fresh start.",self.colors.muted);
            let r = welcome_button(w,h);
            rounded_rect(frame,w,h,r.x,r.y,r.w,r.h,16,self.accent);
            draw_text_centered(frame,w,h,cx,r.y+12,"Enter workspace",self.colors.bg);
            return;
        }
        if self.fullscreen.is_none() {
            self.draw_widget(frame);
        }
        self.draw_windows(frame, mx, my);
        if self.dragging.is_some_and(|d|d.moved) {
            if let Some(r)=voryael_ui::layout::snap(self.work_on_output(mx),mx,my) {
                for x in [r.x+3,r.right()-6] {
                    fill(frame,w,h,x,r.y+4,3,r.h-8,self.accent);
                }
                for y in [r.y+3,r.bottom()-6] {
                    fill(frame,w,h,r.x+4,y,r.w-8,3,self.accent);
                }
            }
        }
        if let Some((from,to,icon,light))=self.departure {
            // Only public app identity survives close. No client pixel cache.
            let a=i32::from(light.value());
            let lerp=|x:i32,y:i32|x+(y-x)*a/255;
            let (x,y)=(lerp(from.x,to.x),lerp(from.y,to.y));
            let size=lerp(from.w as i32,to.w as i32) as usize;
            self.app_icon(frame,w,h,x,y,size,icon);
        }
        self.remember_dock(frame);
        self.draw_taskbar(frame, mx, my);
        if self.fullscreen.is_none() {
            self.draw_status(frame);
            self.draw_banner(frame);
        }
        if self.menu_reveal.value() != 0 {
            self.draw_start_menu(frame, mx, my);
        }
        self.draw_context(frame, mx, my);
        self.draw_overlay(frame, mx, my);
        self.draw_editor(frame, mx, my);
        #[cfg(feature = "installed-system")]
        self.app_surface.draw(frame, w, h, None);
    }

    fn present_scene(&mut self, frame: &[u32], full: bool, range:core::ops::Range<usize>) -> usize {
        if full {
            display::present(frame,self.width,Rect::new(0,0,self.width,self.height));
            self.presented.clear();
            self.presented.extend_from_slice(frame);
            return frame.len();
        }
        let mut sent = 0;
        let mut damage=None::<Rect>;
        let gpu=display::gpu::active();
        let rows = frame.chunks_exact(self.width).zip(self.presented.chunks_exact_mut(self.width));
        for (y,(src,dst)) in rows.enumerate().take(range.end).skip(range.start) {
            if src == dst { continue; }
            // Trim equal blocks from both ends of a changed scanline.
            let left = src.chunks(32).zip(dst.chunks(32)).take_while(|(a,b)| a == b).count()*32;
            let tail = src[left..].rchunks(32).zip(dst[left..].rchunks(32))
                .take_while(|(a,b)| a == b).count()*32;
            let end = self.width - tail;
            dst[left..end].copy_from_slice(&src[left..end]);
            let r=Rect::new(left as i32,y as i32,end-left,1);
            if gpu{
                damage=Some(if let Some(prev)=damage{
                    let x=prev.x.min(r.x);Rect::new(x,prev.y,(prev.right().max(r.right())-x) as usize,(r.bottom()-prev.y) as usize)
                }else{r});
            }else{fb::present_rect(frame,r)}
            sent += end-left;
        }
        if let Some(r)=damage{display::gpu::paint(frame,self.width,r)}
        sent
    }

    fn advance_motion(&mut self, x: i32, y: i32) {
        let now = timer::ticks();
        let duration = self.motion_duration();
        let active = self.focused_client();
        self.advance_dock(x,y,now);
        let layout = self.dock();
        let overlay = self.search.is_some() || self.confirm_action.is_some();
        let curve=self.prefs.appearance.curve;
        self.motion_pending = self.overlay_light.ease(overlay, now, duration,curve) && overlay;
        if let Some((_,_,_,fade))=&mut self.departure {
            if fade.ease(true,now,duration,curve) {self.motion_pending=true;}
            else {self.departure=None;}
        }
        self.motion_pending |= self
            .overview_light
            .ease(self.overview.is_some(), now, duration,curve);
        let menu = start_menu::is_open();
        let menu_duration = if overlay || self.context.is_some() { 0 } else { duration };
        self.motion_pending |= self.menu_reveal.ease(menu, now, menu_duration,curve);
        let start_hover = !self.modal_surface() && layout.start.contains(x, y);
        self.motion_pending |= self.start_light.ease(menu || start_hover, now, duration,curve);
        for (i, light) in self.focus_light.iter_mut().enumerate() {
            self.motion_pending |= light.ease(active == Some(i), now, duration,curve);
        }
        for w in self.windows.iter_mut().flatten() {
            self.motion_pending |= w.sample_bounds(now,duration,self.prefs.details);
        }
    }

    fn glass(&self, frame: &mut [u32], r: Rect, radius: usize, tint: u32) {
        let slot=if r.w*r.h>60_000 {2} else if r.w*r.h>15_000 {1} else {0};
        self.glass_cache[slot].borrow_mut().material(
            frame,
            self.width,
            r,
            radius,
            tint,
            if !safe_mode() && !self.prefs.appearance.contrast && self.prefs.preset!=Preset::Economy { self.prefs.style.glass } else { 0 },
            self.prefs.details.opacity,
            self.prefs.preset==Preset::Ultra,
            self.prefs.appearance.refraction,
        );
    }

    fn shadows(&self) -> bool {
        self.prefs.details.shadows && !safe_mode() && self.prefs.preset != Preset::Economy
    }

    fn modal_surface(&self) -> bool {
        #[cfg(feature = "installed-system")]
        return self.app_surface.active();
        #[cfg(not(feature = "installed-system"))]
        false
    }

    // The broker owns input while a committed surface covers the desktop.
    // Retain the MRU stack for when it returns.
    fn focused_client(&self) -> Option<usize> {
        if self.modal_surface() { None } else { self.top_visible() }
    }

    fn motion_duration(&self) -> u64 {
        // Settle overlays and focus when input passes to the modal.
        if self.modal_surface() { return 0; }
        let a=self.prefs.appearance;
        let standard=self.prefs.preset.duration(self.prefs.reduced_motion || safe_mode());
        if standard==0 {return 0;}
        match a.motion {1=>24,2=>8,3=>0,4=>a.ticks.into(),_=>standard}
    }

    fn restore_window(&mut self, i: usize) {
        self.departure=None;
        let duration = self.motion_duration();
        if let Some(w) = &mut self.windows[i] {
            if w.minimized { w.enter(duration); }
        }
    }

    fn pointer_changes_scene(&self, old: (i32, i32), new: (i32, i32)) -> bool {
        if old == new {
            return false;
        }
        if self.overview.is_some() {
            return self.overview_hover(old) != self.overview_hover(new);
        }
        let trigger=self.panel_layout().trigger;
        if let Some((_,trigger,_))=self.status_layout(){
            if trigger.contains(old.0,old.1)!=trigger.contains(new.0,new.1) {return true;}
        }
        if (self.prefs.details.hide!=0 || self.prefs.dock.smart!=0) && trigger.contains(old.0,old.1)!=trigger.contains(new.0,new.1) {return true;}
        if self.editor.is_some()
            || self.context.is_some()
            || self.search.is_some()
            || self.confirm_action.is_some()
            || start_menu::is_open()
        {
            return true;
        }
        let passive = |(x, y)| match self.hit_test(x, y) {
            Hit::Desktop | Hit::Resize(_) => true,
            Hit::Titlebar(i) => !self.windows[i].is_some_and(|w| w.kind == WindowKind::Terminal
                && terminal_add(&w).is_some_and(|r| r.contains(x,y))),
            Hit::Body(i) => self.windows[i].is_some_and(|w| matches!(w.kind,
                WindowKind::Terminal | WindowKind::About | WindowKind::Monitor)),
            _ => false,
        };
        !(passive(old) && passive(new))
    }
    fn save_explorer_view(&mut self) {
        let view = self.files.view();
        if self.prefs.explorer != view {
            self.prefs.explorer = view;
            self.save_preferences();
        }
    }

    fn save_preferences(&mut self) {
        self.save_failed = false;
        self.pending_preferences = Some(self.prefs);
    }

    fn session_action(&mut self, index: usize) -> Action {
        start_menu::close();
        self.confirm_action = Some(palette::Confirmation::Session(index));
        invalidate();
        Action::None
    }

    fn prompt_for_unsaved_draft(&mut self) -> bool {
        if !self.files.dirty() {
            let Some(i)=self.other_files.iter().position(|f| f.as_ref().is_some_and(|f|f.dirty())) else{return false};
            self.focus_index(i);
        }
        self.files.request_close(false);
        self.open_window(WindowKind::Files);
        invalidate();
        true
    }

    fn finish_session(&mut self, index: usize) -> Action {
        invalidate();
        if self.prompt_for_unsaved_draft() {
            return Action::None; // Finish the draft, then retry the session action.
        }
        match index {
            0 => {
                #[cfg(feature = "native-run")]
                if native_browser::bundled() {
                    native_browser::close();
                    self.browser_controls = browser_window::Controls::new();
                }
                self.fullscreen = None;
                self.space = 0;
                self.space_names.fill([0;12]);
                self.search_history=None;
                start_menu::forget();
                self.banner_until=0;
                for cache in &self.glass_cache {cache.borrow_mut().clear();}
                self.empty = 0;
                self.windows = [None; MAX_WINDOWS];
                self.geometry.fill(None);
                self.tiling = false;
                self.tile_gap = 12;
                self.order_len = 0;
                self.bar.clear();
                self.primary_files=None;
                self.other_files=[const {None};MAX_WINDOWS];
                self.files = files::Files::new();
                self.files.restore_view(self.prefs.explorer);
                crate::clipboard::set("");
                crate::notifications::clear();
                self.display_input_active = false;
                self.browser_buttons = 0;
                LOGGED_OUT.store(true, Ordering::Release);
                Action::Logout
            }
            1 => Action::Restart,
            _ => Action::Shutdown,
        }
    }

    fn find(&self, kind: WindowKind) -> Option<usize> {
        if kind==WindowKind::Files {return self.primary_files;}
        self.windows
            .iter()
            .position(|window| window.map(|window| window.kind == kind).unwrap_or(false))
    }

    fn top_visible(&self) -> Option<usize> {
        for position in (0..self.order_len).rev() {
            let index = self.order[position];
            if let Some(window) = self.windows[index] {
                if self.visible(window) {
                    return Some(index);
                }
            }
        }
        None
    }

    // Focus history remains independent from the pinned paint layer.
    fn stacking(&self) -> [usize; MAX_WINDOWS] {
        let mut order = self.order;
        let mut n = 0;
        for pinned in [false,true] {
            for &i in &self.order[..self.order_len] {
                if self.windows[i].is_some_and(|w| w.pinned == pinned) {
                    order[n]=i;
                    n+=1;
                }
            }
        }
        order
    }

    fn settings_focused(&self) -> bool {
        self.top_visible()
            .and_then(|index| self.windows.get(index).and_then(|window| *window))
            .map(|window| window.kind == WindowKind::Settings)
            .unwrap_or(false)
    }

    fn set_display_status(&mut self, text: &str) {
        let length = text.len().min(self.display_status.len() - 1);
        self.display_status[..length].copy_from_slice(&text.as_bytes()[..length]);
        self.display_status_len = length;
    }

    fn focus_index(&mut self, index: usize) {
        self.control_cursor=None;
        if let Some(mut other)=self.other_files[index].take(){
            mem::swap(&mut self.files,&mut other);
            if let Some(old)=self.primary_files.replace(index){self.other_files[old]=Some(other);}
        }
        if self.fullscreen.is_some_and(|(i, _)| i != index) {
            self.leave_fullscreen();
        }
        if let Some(w) = self.windows[index] {
            self.space = w.space;
        }
        if !self.windows[index].is_some_and(|w| w.kind == WindowKind::Settings) {
            self.confirm_defaults = false;
        }
        if let Some(position) = self.order[..self.order_len]
            .iter()
            .position(|&entry| entry == index)
        {
            for offset in position..self.order_len.saturating_sub(1) {
                self.order[offset] = self.order[offset + 1];
            }
            if self.order_len > 0 {
                self.order[self.order_len - 1] = index;
            }
        }
    }

    fn open_window(&mut self, kind: WindowKind) {
        if kind == WindowKind::Control {
            self.control_cursor = None;
        }
        if let Some(index) = self.find(kind) {
            if kind==WindowKind::Control {
                let window=self.windows[index].as_mut().unwrap();
                window.calendar=None;
                window.scroll=0;
                self.control_layout(self.prefs.shell.compact);
            }
            self.restore_window(index);
            self.focus_index(index);
            invalidate();
            return;
        }
        self.create_window(kind);
    }

    fn explorer_mut(&mut self,index:usize)->&mut files::Files {
        self.other_files[index].as_deref_mut().unwrap_or(&mut self.files)
    }

    fn new_explorer(&mut self){
        if self.primary_files.is_none(){self.files.refresh();}
        self.create_window(WindowKind::Files);
    }

    fn create_window(&mut self,kind:WindowKind){
        let Some(slot)=self.windows.iter().position(Option::is_none) else {
            crate::notifications::post("Application","Window limit reached");
            return;
        };
        if kind==WindowKind::Files {
            if let Some(old)=self.primary_files.replace(slot){
                let mut next=alloc::boxed::Box::new(files::Files::new());
                next.restore_view(self.prefs.explorer);
                next.sidebar_enabled=self.prefs.shell.sidebar;
                next.refresh();
                mem::swap(&mut self.files,&mut next);
                self.other_files[old]=Some(next);
            }
        }
        let mut window = self.default_window(kind);
        #[cfg(feature = "native-run")]
        if kind == WindowKind::Browser && native_browser::bundled() { native_browser::open(); }
        window.enter(self.motion_duration());
        self.focus_light[slot] = Transition::OFF;
        self.windows[slot] = Some(window);
        if self.order_len < MAX_WINDOWS {
            self.order[self.order_len] = slot;
            self.order_len += 1;
        }
        self.focus_index(slot);
        invalidate();
    }

    fn depart(&mut self,index:usize,minimize:bool) {
        let Some(w)=self.windows[index] else{return};
        if self.motion_duration()==0 || !self.visible(w) {return;}
        let from=Rect::new(w.x+(w.w as i32/2)-32,w.y+(w.h as i32/2)-32,64,64);
        let panel=self.panel_layout();
        let to=if minimize {
            let r=panel.apps[w.kind.icon()];
            if r.w==0 {panel.start}else{r}
        }else{Rect::new(from.x+26,from.y+26,12,12)};
        self.departure=Some((from,to,w.kind.icon(),Transition::OFF));
    }
    fn close_window(&mut self, index: usize) {
        if self.fullscreen.is_some_and(|(i, _)| i == index) {
            self.leave_fullscreen();
        }
        let was_focused = self.top_visible() == Some(index);
        #[cfg(feature = "native-run")]
        if self.windows[index].is_some_and(|w| w.kind == WindowKind::Browser) && native_browser::bundled() {
            native_browser::close();
            self.browser_buttons = 0;
            self.browser_controls = browser_window::Controls::new();
        }
        if self.windows[index].is_some_and(|w| w.kind == WindowKind::Files)
            && !self.explorer_mut(index).request_close(true) {
            self.restore_window(index);
            self.focus_index(index);
            invalidate();
            return;
        }
        if self.windows[index].is_some_and(|w| w.kind == WindowKind::Settings) {
            self.confirm_defaults = false;
        }
        self.depart(index,false);
        self.windows[index] = None;
        self.other_files[index]=None;
        if self.primary_files==Some(index){
            self.primary_files=self.order[..self.order_len].iter().rev().copied().find(|&i| self.other_files[i].is_some());
            if let Some(i)=self.primary_files{self.files=*self.other_files[i].take().unwrap();}
        }
        if let Some(position) = self.order[..self.order_len]
            .iter()
            .position(|&entry| entry == index)
        {
            for offset in position..self.order_len.saturating_sub(1) {
                self.order[offset] = self.order[offset + 1];
            }
            self.order_len = self.order_len.saturating_sub(1);
        }
        if self.dragging.map(|drag| drag.window) == Some(index) {
            self.dragging = None;
        }
        if self.resizing.map(|resize| resize.window) == Some(index) {
            self.resizing = None;
        }
        if was_focused { self.focus_next_visible(); }
        invalidate();
    }

    fn default_window(&self, kind: WindowKind) -> Window {
        let cascade = (self.order_len as i32 % 4) * 26;
        let saved=self.geometry[kind as usize].or(self.prefs.placement.windows[kind as usize]);
        let area=if saved.is_some() {self.work_area()} else {self.shell_work()};
        let screen=self.shell_output();
        let available_h = area.h;
        let (w, h) = match kind {
            WindowKind::Browser => (
                964.min(screen.w.saturating_sub(24)),
                (600 + TITLEBAR_H + 4).min(available_h.saturating_sub(16)),
            ),
            WindowKind::Terminal => (
                760usize.min(screen.w.saturating_sub(120)).max(360),
                500usize.min(available_h.saturating_sub(96)).max(260),
            ),
            WindowKind::Monitor => (
                560usize.min(screen.w.saturating_sub(100)).max(380),
                460usize.min(available_h.saturating_sub(60)).max(300),
            ),
            WindowKind::Files | WindowKind::Settings => (
                772usize.min(area.w.saturating_sub(56)).max(380),
                580usize.min(available_h.saturating_sub(20)).max(320),
            ),
            WindowKind::Control => (
                446usize.min(area.w.saturating_sub(24)),
                (if self.prefs.shell.compact {254usize}else{522}).min(available_h.saturating_sub(20)),
            ),
            WindowKind::About => (
                480usize.min(screen.w.saturating_sub(100)).max(340),
                360usize.min(available_h.saturating_sub(80)).max(280),
            ),
        };
        let (x, y) = match kind {
            WindowKind::Terminal => (
                screen.x + ((screen.w.saturating_sub(w)) / 2) as i32 - 36,
                58,
            ),
            _ => (
                screen.x + ((screen.w.saturating_sub(w)) / 2) as i32 + cascade,
                ((available_h.saturating_sub(h)) / 2) as i32 + cascade,
            ),
        };
        let (x,y,w,h)=if let Some(r)=saved {
            (r.x,r.y-area.y,r.w.min(area.w.saturating_sub(16)),r.h.min(area.h.saturating_sub(16)))
        } else {(x,y,w,h)};
        let rule = self.prefs.details.rules[kind as usize];
        Window {
            calendar:None,
            compact:self.prefs.shell.compact,
            pinned: rule == 3,
            space: self.space,
            column: self.next_column(),
            percent: 54,
            tile: None,
            floating: rule >= 2 || (rule == 0 && self.prefs.style.layout == 2 && matches!(kind, WindowKind::Control | WindowKind::About)),
            kind,
            x: x.clamp(area.x+8,(area.right()-w as i32).max(area.x+8)),
            y: (area.y+y).max(area.y+8).min((area.bottom()-h as i32).max(area.y+8)),
            w:w.min(area.w.saturating_sub(8)),
            h:h.min(area.h.saturating_sub(8)),
            minimized: false,
            maximized: false,
            restore: (x, y, w, h),
            motion: None,
            scroll: 0,
            shortcut_help: false,
        }
    }

    fn handle_move(&mut self, x: i32, y: i32) {
        if let Some(resize) = self.resizing {
            let Some(mut window) = self.windows[resize.window] else {
                self.resizing = None;
                return;
            };
            if window.tile.is_some() {
                let delta = x - resize.start_x;
                let width = (resize.start_w as i32 + delta).max(0) as usize;
                self.column_width(
                    resize.window,
                    width * 100 / self.width.saturating_sub(2 * self.margin).max(1),
                );
                invalidate();
                return;
            }
            let max_w = (self.work_area().right() - window.x).max(320) as usize;
            let max_h = (self.work_area().bottom() - window.y).max(220) as usize;
            window.w =
                (resize.start_w as i32 + (x - resize.start_x)).clamp(320, max_w as i32) as usize;
            window.h =
                (resize.start_h as i32 + (y - resize.start_y)).clamp(220, max_h as i32) as usize;
            self.windows[resize.window] = Some(window);
            invalidate();
            return;
        }

        let Some(mut drag) = self.dragging else {
            return;
        };
        let Some(mut window) = self.windows[drag.window] else {
            self.dragging = None;
            return;
        };
        if !drag.moved {
            if (x-window.x-drag.offset_x).abs().max((y-window.y-drag.offset_y).abs())<4 {return;}
            drag.moved=true;
            if window.maximized {
                window.settle();
                drag.offset_x=drag.offset_x*window.restore.2 as i32/window.w.max(1) as i32;
                (window.x,window.y,window.w,window.h)=window.restore;
                window.maximized=false;
            }
            self.dragging=Some(drag);
        }
        let new_x = x - drag.offset_x;
        let new_y = y - drag.offset_y;
        let min_x = 96 - window.w as i32;
        let max_x = self.width as i32 - 96;
        let area=self.work_area();
        let max_y = area.bottom() - TITLEBAR_H as i32;
        window.x = new_x.clamp(min_x, max_x);
        window.y = new_y.clamp(area.y, max_y);
        self.windows[drag.window] = Some(window);
        invalidate();
    }

    fn browser_pointer(&mut self, _event: mouse::MouseEvent) -> bool {
        #[cfg(feature = "native-run")]
        if native_browser::bundled() && self.dragging.is_none() && self.resizing.is_none() {
            if let Some(i) = self.find(WindowKind::Browser) {
                return self.native_browser_pointer(i, self.windows[i].unwrap(), _event);
            }
        }
        false
    }

    fn handle_click(&mut self, x: i32, y: i32) -> Action {
        self.dragging = None;
        self.resizing = None;
        let hit = self.hit_test(x, y);

        if start_menu::is_open() {
            match hit {
                Hit::Category(n)=>{start_menu::filter(n);invalidate();return Action::None;}
                Hit::Session(index) => return self.session_action(index),
                Hit::MenuApp(app) => {
                    start_menu::select_app(app);
                    start_menu::close();
                    invalidate();
                    return self.launch(app);
                }
                Hit::MenuInside => return Action::None,
                Hit::StartButton => {
                    start_menu::close();
                    invalidate();
                    return Action::None;
                }
                _ => {
                    start_menu::close();
                    invalidate();
                }
            }
        }

        if let Some(i) = self.window_at(x, y) {
            // A control can belong to a partially covered window. Give it
            // keyboard focus too, as long as the click is in the work area.
            if !matches!(hit, Hit::Close(_)) && !self.dock().panel.contains(x,y) {
                self.focus_index(i);
            }
        }
        match hit {
            Hit::StartButton => self.toggle_menu(),
            Hit::TaskbarApp(icon) => return self.activate_item(icon as u8),
            Hit::Titlebar(index) => {
                self.focus_index(index);
                if let Some(window)=self.windows[index].filter(|w|w.kind==WindowKind::Terminal) {
                    if terminal_add(&window).is_some_and(|r|r.contains(x,y)){
                        return Action::Tab(crate::task::TabAction::New);
                    }
                }
                if self.windows[index].is_some_and(|w|w.tile.is_some()){return Action::None}
                if let Some(w) = &mut self.windows[index] {
                    if !w.maximized { w.motion = None; } // Drag from the displayed position.
                }
                if let Some(window) = self.windows[index] {
                    if self.fullscreen.is_none() {
                        self.dragging = Some(Drag {
                            window: index,
                            moved:false,
                            origin:if window.maximized {window.restore}else{(window.x,window.y,window.w,window.h)},
                            offset_x: x - window.x,
                            offset_y: y - window.y,
                        });
                    }
                }
                invalidate();
            }
            Hit::Minimize(index) => self.dock_minimize(index),
            Hit::Maximize(index) => {
                if self.windows[index].is_some_and(|w| w.tile.is_some()) {
                    self.column_width(index, 100);
                    invalidate();
                    return Action::None;
                }
                if let Some(mut window) = self.windows[index] {
                    let current = window.bounds();
                    window.settle();
                    if window.maximized {
                        let (rx, ry, rw, rh) = window.restore;
                        window.x = rx;
                        window.y = ry;
                        window.w = rw;
                        window.h = rh;
                        window.maximized = false;
                    } else {
                        window.restore = (window.x, window.y, window.w, window.h);
                        let area=self.work_on_output(window.x + (window.w / 2) as i32);
                        window.x = area.x+8;
                        window.y = area.y+8;
                        window.w = area.w.saturating_sub(16);
                        window.h = area.h.saturating_sub(16);
                        window.maximized = true;
                    }
                    let target = window.bounds();
                    window.set_bounds(current);
                    window.animate_to(target,self.motion_duration());
                    self.windows[index] = Some(window);
                }
                self.dragging = None;
                invalidate();
            }
            Hit::Close(index) => self.close_window(index),
            Hit::Resize(index) => {
                self.focus_index(index);
                if let Some(w) = &mut self.windows[index] { w.motion = None; }
                if let Some(window) = self.windows[index] {
                    self.resizing = Some(Resize {
                        window: index,
                        start_x: x,
                        start_y: y,
                        start_w: window.w,
                        start_h: window.h,
                    });
                }
                invalidate();
            }
            Hit::ShortcutHelp(index) => {
                self.focus_index(index);
                if self.windows[index].is_some_and(|w| w.kind == WindowKind::Settings) {
                    self.search_scope(true);
                } else if let Some(w) = &mut self.windows[index] {
                    w.shortcut_help = !w.shortcut_help;
                }
                invalidate();
            }
            Hit::Body(index) => {
                self.focus_index(index);
                if let Some(w) = self.windows[index] {
                    if w.kind==WindowKind::Terminal {
                        if let Some((r,tab,selected))=terminal_tabs(&w).find(|(r,..)|r.contains(x,y)) {
                            return Action::Tab(if selected && x>=r.right()-24 {
                                crate::task::TabAction::Close
                            }else{crate::task::TabAction::Select(tab)});
                        }
                    }
                    if w.shortcut_help {
                        self.windows[index].as_mut().unwrap().shortcut_help = false;
                        invalidate();
                        return Action::None;
                    }
                    if w.kind == WindowKind::Files {
                        self.files.click(&w,x,y);
                        #[cfg(feature = "native-run")]
                        self.open_selected_document();
                        self.save_explorer_view();
                    }
                    let content_y = y + w.offset(self.settings_page);
                    if w.kind==WindowKind::Settings && self.settings_page==Page::Network {
                        if let Some(i)=settings::network_click(&settings::content(&w),x,content_y){
                            return Action::Network(i);
                        }
                    }
                    if w.kind==WindowKind::Settings && self.settings_page==Page::Dock {
                        if let Some(i)=(0..dock::SECTIONS.len()).find(|&i|dock::section_button(&settings::content(&w),i).contains(x,content_y)){
                            self.edit_dock(i);
                            return Action::None;
                        }
                    }
                    #[cfg(feature="installed-system")]
                    if w.kind==WindowKind::Settings && self.settings_page==Page::Updater {
                        for (i,(_,op)) in settings::update_actions().iter().enumerate() {
                            if settings::update_button(&settings::content(&w),i).contains(x,content_y) {
                                if *op=="repository" && crate::setup::session_owner() {
                                    if let Some(url)=crate::updater::REPOSITORY {
                                        self.open_window(WindowKind::Browser);
                                        native_browser::input(native_browser::event::NAVIGATE,0,0,0,url);
                                        invalidate();
                                        return Action::None;
                                    }
                                }
                                crate::updater::run(op);
                            }
                        }
                    }
                    if w.kind == WindowKind::Settings && self.settings_page == Page::Devices
                        && settings::ble_button(&settings::content(&w)).contains(x, content_y) {
                        let _ = crate::xhci::bluetooth::scan();
                    }
                    if w.kind == WindowKind::Monitor && monitor::pause_button(&w).contains(x, content_y) {
                        self.monitor.toggle_pause();
                    }
                    if w.kind == WindowKind::Settings && self.settings_page == Page::About
                        && settings::copy_button(&settings::content(&w)).contains(x, content_y) {
                        crate::clipboard::set(concat!(env!("VORYAEL_RELEASE_ASCII"), "\nKernel: ",
                            env!("CARGO_PKG_VERSION"), "\nArchitecture: x86_64"));
                        crate::notifications::post("Settings", "System information copied");
                        self.copied_until = timer::ticks() + 200;
                    }
                    if w.kind == WindowKind::Control { return self.control_click(&w, x, y + w.offset(self.settings_page)); }
                }
                invalidate();
            }
            Hit::SettingsPage(page) => {
                self.settings_page = page;
                if let Some(i) = self.find(WindowKind::Settings) {
                    self.windows[i].as_mut().unwrap().scroll = 0;
                }
                self.confirm_defaults = false;
                self.display_input_active = false;
                invalidate();
            }
            Hit::SampleInterval => {
                self.cycle_interval();
            }
            Hit::EditStyle => self.edit(),
            Hit::Defaults => {
                self.confirm_defaults = !self.confirm_defaults;
                invalidate();
            }
            Hit::ConfirmDefaults => self.restore_defaults(),
            Hit::Motion(index) => self.change_motion(index),
            Hit::Swatch(swatch) => {
                self.prefs.style.automatic = false;
                self.prefs.appearance.custom[0]=None;
                self.prefs.accent = swatch as u8;
                self.update_accent();
                self.save_preferences();
                invalidate();
            }
            Hit::Wallpaper => {
                self.prefs.wallpaper = self.prefs.wallpaper.next();
                fill_wallpaper(&mut self.wallpaper, self.width, self.height, self.prefs.wallpaper);
                self.update_accent();
                self.save_preferences();
                invalidate();
            }
            Hit::DisplayPreset(index) => {
                let (width, height, _) = DISPLAY_PRESETS[index.min(DISPLAY_PRESETS.len() - 1)];
                self.display_input_active = false;
                invalidate();
                return Action::DisplayMode(width, height);
            }
            Hit::DisplayCustom => {
                self.display_input_active = true;
                self.set_display_status("Type WIDTHxHEIGHT, then press Enter");
                invalidate();
            }
            Hit::DisplayApply => {
                match parse_dimensions(&self.display_input[..self.display_input_len]) {
                    Some((width, height)) => match display::validate(width, height) {
                        Ok(()) => {
                            self.display_input_active = false;
                            invalidate();
                            return Action::DisplayMode(width, height);
                        }
                        Err(message) => {
                            self.set_display_status(message);
                            invalidate();
                        }
                    },
                    None => {
                        self.set_display_status("Type WIDTHxHEIGHT, for example 1920x1080");
                        invalidate();
                    }
                }
            }
            Hit::DisplayRefresh => {
                self.set_display_status("Refresh rate is controlled by the host display");
                invalidate();
            }
            Hit::MenuApp(app) => {
                // Only reachable when the menu was already closed above.
                invalidate();
                return self.launch(app);
            }
            Hit::Category(_)=>{},
            Hit::Control => self.open_window(WindowKind::Control),
            Hit::Calendar => {
                self.open_window(WindowKind::Control);
                self.calendar(Some(0));
            }
            Hit::Session(_) | Hit::MenuInside | Hit::Taskbar | Hit::Desktop | Hit::InactiveOutput => {}
        }
        Action::None
    }

    fn focus_next_visible(&mut self) {
        if let Some(index) = self.top_visible() {
            self.focus_index(index);
        }
    }

    fn window_at(&self, x: i32, y: i32) -> Option<usize> {
        if let Some((i,_))=self.fullscreen {
            return self.windows[i]?.bounds().contains(x, y).then_some(i);
        }
        self.stacking()[..self.order_len].iter().rev().copied().find(|&i| {
            self.windows[i].is_some_and(|w| self.visible(w) && self.window_contains(&w,x,y))
        })
    }

    fn launch(&mut self, app: usize) -> Action {
        start_menu::launched(app);
        match app {
            #[cfg(feature="installed-system")]
            0 => return Action::Foreground("terminal"),
            #[cfg(not(feature="installed-system"))]
            0 => self.open_window(WindowKind::Terminal),
            1 => self.open_window(WindowKind::Monitor),
            2 => self.open_window(WindowKind::Settings),
            3 => self.open_window(WindowKind::About),
            4 => return Action::Disks,
            5 => self.open_window(WindowKind::Browser),
            6 => {
                if self.find(WindowKind::Files).is_none() { self.files.refresh(); }
                self.open_window(WindowKind::Files);
            }
            #[cfg(feature="installed-system")]
            7=>return Action::Foreground("code untitled.txt"),
            #[cfg(feature="installed-system")]
            8=>{
                self.files.choose_photo();
                self.open_window(WindowKind::Files);
            }
            _ => {}
        }
        invalidate();
        Action::None
    }

    fn hit_test(&self, x: i32, y: i32) -> Hit {
        if start_menu::is_open() {
            let menu = self.menu_layout();
            if y < menu.clip_bottom && menu.panel.contains(x, y) {
                for i in 0..start_menu::GROUPS.len(){
                    if menu.category(i).contains(x,y){return Hit::Category(i);}
                }
                for (index, rect) in menu.session.iter().enumerate() {
                    if rect.contains(x, y) { return Hit::Session(index); }
                }
                for entry in menu.visible.clone() {
                    if menu.tiles[entry].contains(x, y) {
                        return Hit::MenuApp(menu.apps[entry]);
                    }
                }
                return Hit::MenuInside;
            }
        }

        let taskbar = self.dock();
        if taskbar.start.contains(x, y) {
            return Hit::StartButton;
        }
        for (index, rect) in taskbar.apps.iter().enumerate() {
            if rect.contains(x, y) {
                return Hit::TaskbarApp(index);
            }
        }
        if taskbar.panel.contains(x, y) {
            let tray=taskbar.tray;
            if tray.contains(x,y) {
                let clock=if self.prefs.details.edge>=2 {y<tray.y+36}else{x>=tray.right()-108};
                return if clock && self.clock.is_some(){Hit::Calendar}else{Hit::Control};
            }
            return Hit::Taskbar;
        }
        if self.fullscreen.is_some(){return self.window_at(x,y).map_or(Hit::InactiveOutput,Hit::Body);}

        for &index in self.stacking()[..self.order_len].iter().rev() {
            let Some(window) = self.windows[index] else {
                continue;
            };
            if !self.visible(window) || !self.window_contains(&window, x, y) {
                continue;
            }
            let [minimize, maximize, close] = control_rects(&window);
            if close.contains(x, y) {
                return Hit::Close(index);
            }
            if maximize.contains(x, y) {
                return Hit::Maximize(index);
            }
            if minimize.contains(x, y) {
                return Hit::Minimize(index);
            }
            if y < window.y + TITLEBAR_H as i32 {
                if help_button(&window).is_some_and(|r| r.contains(x, y)) {
                    return Hit::ShortcutHelp(index);
                }
                return Hit::Titlebar(index);
            }
            if !window.maximized
                && x >= window.x + window.w as i32 - 18
                && y >= window.y + window.h as i32 - 18
            {
                return Hit::Resize(index);
            }
            if window.kind == WindowKind::Settings {
                let y = y + window.offset(self.settings_page);
                if let Some(page) = settings::page_at(&window, x, y) {
                    return Hit::SettingsPage(page);
                }
                let content = settings::content(&window);
                match self.settings_page {
                    Page::Appearance => {
                        let [first, confirm] = defaults_buttons(&content);
                        if first.contains(x,y) { return Hit::Defaults; }
                        if self.confirm_defaults {
                            return if confirm.contains(x,y) { Hit::ConfirmDefaults } else { Hit::Body(index) };
                        }
                        if style_button(&content).contains(x, y) {
                            return Hit::EditStyle;
                        }
                        if let Some(i) = motion_buttons(&content).iter().position(|r| r.contains(x, y)) {
                            return Hit::Motion(i);
                        }
                        if wallpaper_button(&content).contains(x,y) { return Hit::Wallpaper; }
                        if let Some(swatch) = settings_swatch_at(&content, x, y) {
                            return Hit::Swatch(swatch);
                        }
                    }
                    Page::Display => {
                        if display::available() {
                            if let Some(control) = display_control_at(&content, x, y) { return control; }
                        }
                    }
                    Page::System if settings::interval_button(&content).contains(x,y) => return Hit::SampleInterval,
                    _ => {}
                }
            }
            return Hit::Body(index);
        }

        Hit::Desktop
    }

    // -- drawing ------------------------------------------------------------

    fn draw_windows(&self, frame: &mut [u32], mouse_x: i32, mouse_y: i32) {
        let active = self.focused_client();
        let stacking=self.stacking();
        for (z,&index) in stacking[..self.order_len].iter().enumerate() {
            let Some(window) = self.windows[index] else {
                continue;
            };
            if self.fullscreen.is_some_and(|(i, _)| i != index)
                || !self.visible(window)
                || window.x >= self.width as i32
                || window.bounds().right() <= 0
            {
                continue;
            }
            let clip=self.output_clip(window);
            if window.bounds().intersection(clip).is_none() {continue;}
            // Skip only fully covered inactive clients, including the entire
            // shadow. Glass and rounded edges can still sample the backdrop.
            if active!=Some(index) && stacking[z+1..self.order_len].iter().any(|&upper|{
                let Some(front)=self.windows[upper] else {return false;};
                if !self.visible(front) || front.kind==WindowKind::Control || self.output_clip(front)!=clip {return false;}
                let inset=i32::from(self.prefs.details.corners)+1;
                front.x+inset<=window.x-14 && front.y+inset<=window.y-8
                    && front.bounds().right()-inset>=window.bounds().right()+14
                    && front.bounds().bottom()-inset>=window.bounds().bottom()+20
            }){continue;}
            // A scrolled column can cross the seam of an extended desktop.
            // Preserve only the spill strip, including the shadow footprint.
            let spill=if clip.w!=self.width {
                let other=if clip.x==0 {Rect::new(clip.right(),0,self.width-clip.w,self.height)}
                    else {Rect::new(0,0,clip.x as usize,self.height)};
                Rect::new(window.x-14,window.y-8,window.w+28,window.h+28).intersection(other)
            } else {None};
            let mut saved=Vec::new();
            if let Some(r)=spill {
                if saved.try_reserve_exact(r.w*r.h).is_err(){continue;}
                for y in r.y..r.bottom() {
                    let start=y as usize*self.width+r.x as usize;
                    saved.extend_from_slice(&frame[start..start+r.w]);
                }
            }
            let radius=if self.fullscreen.is_some(){0}else{self.prefs.details.corners as usize};
            let bounds=window.bounds();
            if !window.maximized && self.fullscreen.is_none() && self.shadows() {
                soft_shadow(frame,self.width,self.height,window.x,window.y,window.w,window.h);
            }
            let under=voryael_ui::paint::Corners::save(frame,self.width,bounds,radius);
            self.draw_window(frame, index, &window, active == Some(index), mouse_x, mouse_y);
            let focus=self.focus_light[index].value();
            let rim=blend(self.colors.line,self.accent,focus/2);
            under.finish(frame,self.width,if self.fullscreen.is_some(){0}else{self.prefs.details.border as usize},rim);
            if let Some(r)=spill {
                for (y,src) in (r.y..r.bottom()).zip(saved.chunks_exact(r.w)) {
                    let start=y as usize*self.width+r.x as usize;
                    frame[start..start+r.w].copy_from_slice(src);
                }
            }
        }
    }

    fn draw_window(
        &self,
        frame: &mut [u32],
        index: usize,
        window: &Window,
        active: bool,
        mouse_x: i32,
        mouse_y: i32,
    ) {
        let (stride, height) = (self.width, self.height);
        let x = window.x;
        let y = window.y;
        let w = window.w;
        let h = window.h;
        if w < 80 || h < 80 {
            return;
        }

        let light = self.focus_light[index].value();
        let border = self.colors.line;
        let radius=self.prefs.details.corners as usize;
        if window.kind == WindowKind::Control {
            self.glass(frame, window.bounds(), radius, self.colors.bg);
        } else {
            rounded_rect(frame, stride, height, x, y, w, h, radius, border);
            let title_bg = blend(self.colors.bg, self.colors.panel, light);
            rounded_rect(frame, stride, height, x + 1, y + 1, w - 2, h - 2, radius.saturating_sub(1), title_bg);
            rounded_rect(
                frame, stride, height, x + 1, y + TITLEBAR_H as i32,
                w - 2, h - TITLEBAR_H - 1, radius.saturating_sub(1), self.colors.bg,
            );
            fill(frame, stride, height, x + 1, y + TITLEBAR_H as i32, w - 2, radius, self.colors.bg);
            fill(frame, stride, height, x + 1, y + TITLEBAR_H as i32 - 1, w - 2, 1, border);
        }
        // App icon and title.
        let icon_x = x + 12;
        let icon_y = y + (TITLEBAR_H as i32 - 22) / 2;
        self.app_icon(frame, stride, height, icon_x, icon_y, 22, window.kind.icon());
        let title_color = if active { self.colors.fg } else { self.colors.muted };
        let help = help_button(window);
        draw_text(
            frame,
            stride,
            height,
            x + 42,
            y + (TITLEBAR_H as i32 - GLYPH_HEIGHT as i32) / 2,
            help.as_ref().map_or(x + w as i32 - 160, |r| r.x - 4),
            if window.pinned {
                match window.kind {
                    WindowKind::Terminal=>"Terminal  /  Pinned",
                    WindowKind::Files=>"Explorer  /  Pinned",
                    WindowKind::Settings=>"Settings  /  Pinned",
                    WindowKind::Monitor=>"Monitor  /  Pinned",
                    WindowKind::About=>"About  /  Pinned",
                    WindowKind::Browser=>"Browser  /  Pinned",
                    WindowKind::Control=>"Control Center  /  Pinned",
                }
            } else if window.kind == WindowKind::Monitor && self.monitor.paused { "Paused - Voryael Monitor" } else { window.kind.title() },
            title_color,
        );

        // Window controls with rounded hover pills.
        if window.kind==WindowKind::Terminal {
            if let Some(r)=terminal_add(window){
                draw_button(frame,stride,height,&r,"+",false,r.contains(mouse_x,mouse_y),self.colors);
            }
        }
        if let Some(r) = help {
            let label = if window.kind == WindowKind::Settings { "Search" } else { "Help" };
            draw_button(frame, stride, height, &r, label, window.shortcut_help,
                r.contains(mouse_x, mouse_y), self.colors);
        }
        let controls = control_rects(window);
        for (control, glyph) in controls.iter().zip(["min", "max", "close"].iter()) {
            let hovered = control.contains(mouse_x, mouse_y);
            if hovered {
                let background = if mouse::buttons() & mouse::BUTTON_LEFT != 0 {
                    self.colors.selected
                } else if *glyph == "close" {
                    CLOSE_HOVER
                } else {
                    self.colors.hover
                };
                rounded_rect(
                    frame,
                    stride,
                    height,
                    control.x + 5,
                    control.y + 5,
                    control.w.saturating_sub(10),
                    control.h.saturating_sub(10),
                    7,
                    background,
                );
            }
            let center_x = control.x + control.w as i32 / 2;
            let center_y = control.y + control.h as i32 / 2;
            let color = if *glyph == "close" && hovered {
                0x00FF_FFFF
            } else {
                self.colors.muted
            };
            match *glyph {
                "min" => fill(frame, stride, height, center_x - 6, center_y, 12, 2, color),
                "max" => {
                    fill(frame, stride, height, center_x - 5, center_y - 5, 10, 1, color);
                    fill(frame, stride, height, center_x - 5, center_y + 5, 10, 1, color);
                    fill(frame, stride, height, center_x - 5, center_y - 5, 1, 11, color);
                    fill(frame, stride, height, center_x + 4, center_y - 5, 1, 11, color);
                }
                _ => {
                    draw_line(
                        frame,
                        stride,
                        height,
                        center_x - 5,
                        center_y - 5,
                        center_x + 5,
                        center_y + 5,
                        color,
                    );
                    draw_line(
                        frame,
                        stride,
                        height,
                        center_x + 5,
                        center_y - 5,
                        center_x - 5,
                        center_y + 5,
                        color,
                    );
                }
            }
        }

        if window.shortcut_help {
            let rows = if window.kind == WindowKind::Files {
                ["Ctrl+L: folder path   Ctrl+F: find", "Space: mark   Ctrl+A: mark files", "Ctrl+Shift+A: clear marks", "Ctrl+C/X/V: copy / cut / paste", "F2: rename   F5: refresh"]
            } else {
                ["S: change sort column", "D: reverse sort direction", "Space: pause / resume", "R: reset graphs and resume", "Ctrl+F: find   Esc: clear filter"]
            };
            let top = y + TITLEBAR_H as i32 + 8;
            self.card(frame, x + 8, top, w - 16, 164, "Keyboard shortcuts");
            for (i, line) in rows.iter().chain(["Esc: back   Shift+F1: Launchpad"].iter()).enumerate() {
                draw_text(frame, stride, height, x + 22, top + 38 + 20 * i as i32, x + w as i32 - 16, line, self.colors.fg);
            }
            return;
        }
        match window.kind {
            WindowKind::Files => self.other_files[index].as_deref().unwrap_or(&self.files).draw(frame,stride,height,window,self.colors),
            WindowKind::Browser => {
                #[cfg(feature = "native-run")]
                if native_browser::bundled() {
                    self.browser_controls.draw(frame, stride, height, window, self.colors);
                    return;
                }
                draw_text(frame, stride, height, x + 16, y + 60, x + w as i32 - 8,
                    "Browser is available on the graphical Live ISO.", self.colors.fg);
            }
            WindowKind::Terminal => self.draw_terminal(frame, window, active),
            WindowKind::Monitor | WindowKind::Settings | WindowKind::About | WindowKind::Control => {
                let top = (y + TITLEBAR_H as i32).clamp(0,height as i32);
                let bottom = (y + h as i32 - 2).clamp(top,height as i32);
                let body = &mut frame[top as usize*stride..bottom as usize*stride];
                let max = window.max_scroll(self.settings_page);
                let offset = window.scroll.min(max);
                let local = Window { y: y-top-offset as i32, ..*window };
                match window.kind {
                    WindowKind::Control => self.draw_control(body, &local, mouse_x, mouse_y - top),
                    WindowKind::Monitor => self.draw_monitor(body,&local),
                    WindowKind::Settings => self.draw_settings(body,&local,mouse_x,mouse_y-top),
                    _ => self.draw_about(body,&local),
                }
                if max > 0 {
                    let track = h - TITLEBAR_H - 16;
                    let thumb = (track*track/(track+max)).max(16);
                    let pos = offset * (track-thumb) / max;
                    rounded_rect(frame,stride,height,x+w as i32-8,y+(TITLEBAR_H+8+pos) as i32,
                                 3,thumb,1,self.colors.muted);
                }
            }
        }

        // Resize grip in the bottom-right corner.
        if !window.maximized {
            let right = x + w as i32 - 3;
            let bottom = y + h as i32 - 3;
            for step in 0..3 {
                let offset = 3 + step * 4;
                draw_line(
                    frame,
                    stride,
                    height,
                    right - offset,
                    bottom,
                    right,
                    bottom - offset,
                    0x005A_6068,
                );
            }
        }
    }

    fn draw_terminal(&self, frame: &mut [u32], window: &Window, active: bool) {
        let (stride, height) = (self.width, self.height);

        let a=self.prefs.appearance;
        let (paper,ink)=match a.console {
            1=>(0x090d14,0xd4e3fc),
            2=>(0x18130e,0xffcf81),
            3=>(0x091812,0x93f6cd),
            _=>(self.colors.well,self.colors.fg),
        };
        let panel_x = window.x + 12;
        let mut tab_height=0;
        for (r,tab,selected) in terminal_tabs(window) {
            tab_height=32;
            let label=if r.w<94 {alloc::format!("{}",tab+1)}else{alloc::format!("Shell {}",tab+1)};
            rounded_rect(frame,stride,height,r.x,r.y,r.w,r.h,7,if selected{self.colors.selected}else{self.colors.tile});
            draw_text(frame,stride,height,r.x+10,r.y+4,r.right()-20,&label,if selected{self.accent}else{self.colors.muted});
            if selected {draw_text(frame,stride,height,r.right()-18,r.y+4,r.right()-2,"x",self.colors.fg);}
        }
        let panel_y = window.y + (TITLEBAR_H+tab_height) as i32 + 10;
        let panel_w = window.w.saturating_sub(24);
        let panel_h = window.h.saturating_sub(TITLEBAR_H + 22+tab_height);
        if panel_w < 40 || panel_h < 40 {
            return;
        }
        rounded_rect(
            frame, stride, height, panel_x, panel_y, panel_w, panel_h, 9, self.colors.line,
        );
        rounded_rect(
            frame,
            stride,
            height,
            panel_x + 1,
            panel_y + 1,
            panel_w - 2,
            panel_h - 2,
            8,
            paper,
        );
        if a.transparency!=0 && !safe_mode() && !a.contrast && self.prefs.preset!=Preset::Economy {
            // Sample public wallpaper only, never another client's text.
            let r=Rect::new(panel_x+1,panel_y+1,panel_w-2,panel_h-2);
            if let Some(c)=r.intersection(Rect::new(0,0,stride,height)){
                for y in c.y..c.bottom(){
                    for x in c.x..c.right(){
                        let i=y as usize*stride+x as usize;
                        if frame[i]==paper {frame[i]=blend(paper,self.wallpaper[i],a.transparency*13);}
                    }
                }
            }
        }

        let left = panel_x + 10;
        let top = panel_y + 8;
        let right = panel_x + panel_w as i32 - 10;
        let bottom = panel_y + panel_h as i32 - 8;
        if right <= left || bottom <= top {
            return;
        }

        let columns = (((right - left) as usize) / COL_PITCH).clamp(1, 100);
        let rows = (((bottom - top) as usize) / ROW_PITCH).clamp(1, 40);
        fb::set_console_size(columns, rows);

        let clip_w = (right - left) as usize;
        let clip_h = (bottom - top) as usize;
        fb::draw_console_into(frame, stride, height, left, top, clip_w, clip_h, ink);

        if active && fb::scroll_offset() == 0 && self.editor.is_none()
            && self.search.is_none() && self.confirm_action.is_none() && !start_menu::is_open()
        {
            let (column, row) = fb::console_cursor();
            if column < columns && row < rows {
                let caret_x = left + (column * COL_PITCH) as i32;
                let caret_y = top + (row * ROW_PITCH) as i32;
                if caret_x + 2 <= right && caret_y + GLYPH_HEIGHT as i32 <= bottom {
                    let now = timer::ticks();
                    let r = Rect::new(caret_x, caret_y, 2, GLYPH_HEIGHT);
                    let exposed = self.output_clip(*window).intersection(r) == Some(r)
                        && !self.windows.iter().flatten().any(|w| w.pinned && self.visible(*w))
                        && self.caret_exposed(r);
                    self.caret.borrow_mut().capture(frame, stride, r, now, exposed);
                    if caret::Caret::<GLYPH_HEIGHT>::visible(now) {
                        fill(frame, stride, height, caret_x, caret_y, 2, GLYPH_HEIGHT, self.accent);
                    }
                }
            }
        }

        let offset = fb::scroll_offset();
        if offset > 0 {
            let label = "SCROLLBACK";
            let pill_w = label.len() * COL_PITCH + 20;
            let pill_x = right - pill_w as i32 - 10;
            let pill_y = bottom - 28;
            rounded_rect(
                frame,
                stride,
                height,
                pill_x,
                pill_y,
                pill_w,
                22,
                9,
                0x002A_3644,
            );
            draw_text(
                frame,
                stride,
                height,
                pill_x + 10,
                pill_y + 1,
                pill_x + pill_w as i32,
                label,
                self.accent,
            );
        }
    }

    /// Draw a rounded card surface with an accent section title.
    fn card(
        &self,
        frame: &mut [u32],
        x: i32,
        y: i32,
        w: usize,
        h: usize,
        title: &str,
    ) {
        let stride = self.width;
        let height = frame.len() / stride;
        rounded_rect(frame,stride,height,x,y,w,h,design::PANEL_RADIUS,self.colors.panel);
        draw_text(frame, stride, height, x + 14, y + 12, x + w as i32 - 14, title, self.accent);
    }

    fn draw_monitor(&self, frame: &mut [u32], window: &Window) {
        let stride = self.width;
        let height = frame.len() / stride;
        let x = window.x + 16;
        let top = window.y + TITLEBAR_H as i32 + 14;
        self.draw_accounting(frame, window, top);
        let y = top + 388;
        let card_w = window.w.saturating_sub(32);
        let max_x = x + card_w as i32 - 14;
        let label_x = x + 14;

        let (regions, usable) = limine::memory_summary();
        let heap_kib = crate::allocator::used() as u64 / 1024;
        let (mouse_x, mouse_y) = mouse::position();

        // System card.
        self.card(frame, x, y, card_w, 116, backend_label());
        let mut value = TextBuffer::new();
        value.push_dec(timer::ticks() / 100);
        value.push_str(" s");
        self.monitor_row(frame, label_x, y + 42, max_x, "Uptime", value.as_str());

        let mut value = TextBuffer::new();
        value.push_dec(timer::ticks());
        self.monitor_row(frame, label_x, y + 66, max_x, "Timer ticks", value.as_str());

        let boot = if limine::is_active() { "Limine native" } else { "PVH direct" };
        self.monitor_row(frame, label_x, y + 90, max_x, "Boot path", boot);

        // Memory card with a proportional usage bar.
        let memory_y = y + 126;
        self.card(frame, x, memory_y, card_w, 136, "Memory");
        let mut value = TextBuffer::new();
        value.push_dec(usable / (1024 * 1024));
        value.push_str(" MiB / ");
        value.push_dec(regions);
        value.push_str(" regions");
        self.monitor_row(frame, label_x, memory_y + 42, max_x, "Usable", value.as_str());

        let mut value = TextBuffer::new();
        value.push_dec(heap_kib);
        value.push_str(" KiB");
        self.monitor_row(frame, label_x, memory_y + 66, max_x, "Kernel heap", value.as_str());

        let bar_w = card_w.saturating_sub(28);
        let bar_y = memory_y + 94;
        rounded_rect(frame, stride, height, label_x, bar_y, bar_w, 8, 4, 0x0025_3140);
        let filled = (crate::allocator::used() * bar_w / crate::allocator::committed()).min(bar_w);
        if filled > 0 {
            rounded_rect(frame, stride, height, label_x, bar_y, filled, 8, 4, self.accent);
        }
        draw_text(
            frame,
            stride,
            height,
            label_x,
            bar_y + 14,
            max_x,
            &alloc::format!("Committed heap: {} MiB",crate::allocator::committed().div_ceil(1 << 20)),
            self.colors.muted,
        );

        // Display and input card.
        let input_y = memory_y + 146;
        self.card(frame, x, input_y, card_w, 116, "Display and input");

        let mut value = TextBuffer::new();
        value.push_dec(self.width as u64);
        value.push(b'x');
        value.push_dec(self.height as u64);
        value.push_str("x32");
        self.monitor_row(frame, label_x, input_y + 42, max_x, "Display", value.as_str());

        let mut value = TextBuffer::new();
        if mouse::present() {
            value.push_str(if mouse::usb_present() { "USB HID @ " } else { "PS/2 @ " });
            value.push_signed(mouse_x);
            value.push(b',');
            value.push_signed(mouse_y);
        } else {
            value.push_str("not detected");
        }
        self.monitor_row(frame, label_x, input_y + 66, max_x, "Mouse", value.as_str());
        self.monitor_row(
            frame,
            label_x,
            input_y + 90,
            max_x,
            "Keyboard",
            crate::keyboard::source(),
        );
    }

    fn monitor_row(
        &self,
        frame: &mut [u32],
        x: i32,
        y: i32,
        max_x: i32,
        label: &str,
        value: &str,
    ) {
        let height = frame.len() / self.width;
        let split = x + ((max_x-x)*2/5).min(230);
        draw_text(frame, self.width, height, x, y, split-8, label, self.colors.muted);
        draw_text(frame, self.width, height, split, y, max_x, value, self.colors.fg);
    }

    fn draw_appearance(&self, frame: &mut [u32], window: &Window, mouse_x: i32, mouse_y: i32) {
        let stride = self.width;
        let height = frame.len() / stride;
        let x = window.x + 16;
        let y = window.y + TITLEBAR_H as i32 + 14;
        let card_w = window.w.saturating_sub(32);
        let max_x = x + card_w as i32 - 14;
        let label_x = x + 14;

        let style = style_button(window);
        draw_button(
            frame,
            stride,
            height,
            &style,
            "Desktop & panel   /   Super+P",
            false,
            style.contains(mouse_x, mouse_y),
            self.colors,
        );
        // Appearance card.
        self.card(frame, x, y, card_w, 142, "Appearance");
        self.monitor_row(frame, label_x, y + 42, max_x, "Theme", design::SCHEMES[self.prefs.appearance.scheme as usize]);
        if card_w>=550 {
            let rx=max_x-140;
            rounded_rect(frame,stride,height,rx,y+12,140,68,9,self.colors.well);
            rounded_rect(frame,stride,height,rx+12,y+21,84,48,7,self.colors.tile);
            rounded_rect(frame,stride,height,rx+21,y+30,52,4,2,self.colors.fg);
            rounded_rect(frame,stride,height,rx+21,y+42,30,4,2,self.colors.muted);
            rounded_rect(frame,stride,height,rx+61,y+51,63,20,6,self.accent);
        }

        let accent_index = self.prefs.accent as usize;
        let mut accent = TextBuffer::new();
        accent.push_hex_rgb(self.accent);
        accent.push(b' ');
        accent.push_str(if self.prefs.appearance.contrast {
            "Contrast"
        } else if self.prefs.appearance.custom[0]==Some(self.accent) {
            "Custom"
        } else if self.prefs.style.automatic {
            "Wallpaper"
        } else {
            ACCENT_NAMES[accent_index]
        });
        self.monitor_row(frame, label_x, y + 66, max_x, "Accent", accent.as_str());

        let swatches = settings_swatches(window);
        let [first, confirm] = defaults_buttons(window);
        draw_button(frame, stride, height, &first,
            if self.confirm_defaults { "Cancel" } else { "Restore defaults" },
            false, first.contains(mouse_x,mouse_y), self.colors);
        if self.confirm_defaults {
            draw_text(frame,stride,height,label_x,first.y-28,max_x,"Reset appearance and motion?",self.colors.fg);
            draw_button(frame,stride,height,&confirm,"Restore",false,confirm.contains(mouse_x,mouse_y),self.colors);
        }
        self.card(frame, x, y + 154, card_w, 124, "Motion and performance");
        self.draw_motion_buttons(frame, motion_buttons(window), mouse_x, mouse_y);
        draw_text(frame,stride,height,label_x,y+242,max_x,
            if safe_mode() { "Safe graphics: effects off" } else { "P: cycle preset    M: reduce motion" }, self.colors.muted);
        let r = wallpaper_button(window);
        rounded_rect(frame,stride,height,r.x,r.y,r.w,r.h,5,self.colors.selected);
        draw_text_centered(frame,stride,height,r.x+r.w as i32/2,r.y+4,
            self.prefs.wallpaper.label(),self.colors.fg);
        for (index, swatch) in swatches.iter().enumerate() {
            let selected = !self.prefs.style.automatic && self.prefs.appearance.custom[0].is_none() && index==accent_index;
            let border = if selected { self.colors.fg } else { 0x004A_5B70 };
            rounded_rect(
                frame,
                stride,
                height,
                swatch.x - 2,
                swatch.y - 2,
                swatch.w + 4,
                swatch.h + 4,
                6,
                border,
            );
            rounded_rect(
                frame,
                stride,
                height,
                swatch.x,
                swatch.y,
                swatch.w,
                swatch.h,
                4,
                ACCENTS[index],
            );
            if swatch.contains(mouse_x, mouse_y) && !selected {
                rounded_rect(
                    frame,
                    stride,
                    height,
                    swatch.x - 3,
                    swatch.y - 3,
                    swatch.w + 6,
                    swatch.h + 6,
                    6,
                    self.colors.muted,
                );
                rounded_rect(
                    frame,
                    stride,
                    height,
                    swatch.x,
                    swatch.y,
                    swatch.w,
                    swatch.h,
                    4,
                    ACCENTS[index],
                );
            }
        }

    }

    fn draw_display(&self, frame: &mut [u32], window: &Window, mouse_x: i32, mouse_y: i32) {
        let stride = self.width;
        let height = frame.len() / stride;
        let x = window.x + 16;
        let card_w = window.w.saturating_sub(32);
        let max_x = x + card_w as i32 - 14;
        let label_x = x + 14;
        // Display card: live mode selection for adapters with a guest-side
        // Bochs VBE interface, plus an honest notice for everything else.
        let controls = display_controls(window);
        let display_y = controls.display_y;
        self.card(frame, x, display_y, card_w, DISPLAY_CARD_H, "Display");

        let mut resolution = TextBuffer::new();
        resolution.push_dec(self.width as u64);
        resolution.push(b'x');
        resolution.push_dec(self.height as u64);
        resolution.push_str("x32  ");
        resolution.push_str(display::backend_name());
        self.monitor_row(
            frame,
            label_x,
            display_y + 40,
            max_x,
            "Current",
            resolution.as_str(),
        );
        let rate = preferred_refresh_label();
        self.monitor_row(frame, label_x, display_y + 154, max_x, "Preferred rate", rate.as_str());
        if !display::available() {
            draw_text(frame, stride, height, label_x, display_y + 76, max_x,
                "Mode switching unavailable on this adapter", self.colors.muted);
            return;
        }

        draw_text(
            frame,
            stride,
            height,
            label_x,
            display_y + 64,
            max_x,
            "Resolution",
            self.colors.muted,
        );

        for (index, preset) in controls.presets.iter().enumerate() {
            let (width, height_px, label) = DISPLAY_PRESETS[index];
            let selected = self.width == width && self.height == height_px;
            draw_button(
                frame,
                stride,
                height,
                preset,
                label,
                selected,
                preset.contains(mouse_x, mouse_y),
                self.colors,
            );
        }

        draw_text(
            frame,
            stride,
            height,
            label_x,
            display_y + 124,
            max_x,
            "Custom",
            self.colors.muted,
        );

        let field_border = if self.display_input_active {
            self.accent
        } else {
            self.colors.line
        };
        rounded_rect(
            frame,
            stride,
            height,
            controls.custom.x,
            controls.custom.y,
            controls.custom.w,
            controls.custom.h,
            5,
            field_border,
        );
        rounded_rect(
            frame,
            stride,
            height,
            controls.custom.x + 1,
            controls.custom.y + 1,
            controls.custom.w.saturating_sub(2),
            controls.custom.h.saturating_sub(2),
            4,
            self.colors.well,
        );
        let input = core::str::from_utf8(&self.display_input[..self.display_input_len])
            .unwrap_or("");
        let (field_text, field_color) = if input.is_empty() && !self.display_input_active {
            ("1920x1080", self.colors.muted)
        } else {
            (input, self.colors.fg)
        };
        draw_text(
            frame,
            stride,
            height,
            controls.custom.x + 8,
            controls.custom.y + 3,
            controls.custom.x + controls.custom.w as i32 - 8,
            field_text,
            field_color,
        );
        draw_button(
            frame,
            stride,
            height,
            &controls.apply,
            "Apply",
            false,
            controls.apply.contains(mouse_x, mouse_y),
            self.colors,
        );

        if self.display_status_len > 0 {
            let status = core::str::from_utf8(&self.display_status[..self.display_status_len])
                .unwrap_or("");
            let color = if status.starts_with("Applied") {
                self.colors.good
            } else {
                self.colors.warn
            };
            draw_text(
                frame,
                stride,
                height,
                label_x,
                display_y + 180,
                max_x,
                status,
                color,
            );
        }

    }

    fn draw_input(&self, frame: &mut [u32], window: &Window) {
        let x = window.x + 16;
        let input_y = window.y + TITLEBAR_H as i32 + 14;
        let card_w = window.w.saturating_sub(32);
        let label_x = x + 14;
        let max_x = x + card_w as i32 - 14;
        self.card(frame, x, input_y, card_w, 116, "Input");
        self.monitor_row(
            frame,
            label_x,
            input_y + 42,
            max_x,
            "Mouse",
            if mouse::present() { mouse::source() } else { "not detected" },
        );
        self.monitor_row(
            frame,
            label_x,
            input_y + 66,
            max_x,
            "Keyboard",
            if crate::keyboard::present() {
                crate::keyboard::source()
            } else {
                "not detected"
            },
        );
        self.monitor_row(
            frame,
            label_x,
            input_y + 90,
            max_x,
            "USB input",
            if crate::usb::present() {
                if crate::usb::keyboard_present() {
                    "Keyboard + mouse"
                } else {
                    "Boot mouse"
                }
            } else {
                "No UHCI controller"
            },
        );
    }

    fn draw_about(&self, frame: &mut [u32], window: &Window) {
        let stride = self.width;
        let height = frame.len() / stride;
        let center = window.x + window.w as i32 / 2;
        let x = window.x + 24;
        let top = window.y + TITLEBAR_H as i32 + 12;
        let max_x = window.x + window.w as i32 - 24;

        // A compact identity card with a separate system details section.
        rounded_rect(frame,stride,height,x,top,window.w-48,124,14,self.colors.panel);
        logo::draw(frame,stride,height,center-29,top+2,58);
        let y = top + 78;
        draw_text_centered(frame,stride,height,center,y-19,"Voryael",self.colors.fg);
        draw_text_centered(frame,stride,height,center,y+10,concat!("v", env!("CARGO_PKG_VERSION"), " - ", env!("VORYAEL_CODENAME")),self.accent);
        draw_text_centered(
            frame,
            stride,
            height,
            center,
            y + 52,
            "SYSTEM DETAILS",
            self.colors.muted,
        );

        let mut boot = TextBuffer::new();
        boot.push_str(if limine::is_active() {
            "Limine native"
        } else {
            "PVH direct"
        });
        boot.push_str(" - ");
        boot.push_str(limine::mode_name(limine::boot_mode()));

        let mut memory = TextBuffer::new();
        let (_, usable) = limine::memory_summary();
        memory.push_dec(usable / (1024 * 1024));
        memory.push_str(" MiB usable");

        let rows = [
            ("Kernel", env!("CARGO_PKG_VERSION")),
            ("Codename", env!("VORYAEL_CODENAME")),
            ("Boot", boot.as_str()),
            ("Display", ""),
            ("Memory", memory.as_str()),
            ("Display driver", display::backend_name()),
            ("Pointer", mouse::source()),
            ("License", "MIT"),
        ];
        for (index, (label, value)) in rows.iter().enumerate() {
            let row_y = y + 82 + index as i32 * 24;
            draw_text(frame, stride, height, x, row_y, max_x, label, self.colors.muted);
            if *label == "Display" {
                let mut display = TextBuffer::new();
                display.push_dec(self.width as u64);
                display.push(b'x');
                display.push_dec(self.height as u64);
                draw_text(frame, stride, height, x + 150, row_y, max_x, display.as_str(), self.colors.fg);
            } else {
                draw_text(frame, stride, height, x + 150, row_y, max_x, value, self.colors.fg);
            }
        }
    }

    fn draw_start_menu(&self, frame: &mut [u32], mouse_x: i32, mouse_y: i32) {
        let stride = self.width;
        let menu = self.menu_layout();
        let height = menu.clip_bottom as usize;
        let frame = &mut frame[..height * stride];
        let panel = menu.panel;

        if self.shadows() {
            soft_shadow(frame, stride, height, panel.x, panel.y, panel.w, panel.h);
        }
        self.glass(frame, panel, 16, self.colors.panel);
        rounded_rect(
            frame,
            stride,
            height,
            panel.x + 8,
            panel.y + 8,
            panel.w - 16,
            43,
            10,
            self.colors.panel,
        );
        logo::draw(frame, stride, height, panel.x + 16, panel.y + 10, 36);
        let version = concat!("v", env!("CARGO_PKG_VERSION"));
        let version_right = panel.right() - 16;
        let version_x = version_right - ui_art::text_width(version);
        draw_text(
            frame,
            stride,
            height,
            panel.x + 56,
            panel.y + 18,
            version_x - 12,
            "Launchpad",
            self.colors.fg,
        );
        draw_text(
            frame,
            stride,
            height,
            version_x,
            panel.y + 20,
            version_right,
            version,
            self.colors.muted,
        );

        // Search field.
        let search = menu.search;
        rounded_rect(
            frame,
            stride,
            height,
            search.x,
            search.y,
            search.w,
            search.h,
            10, blend(self.colors.line,self.accent,58),
        );
        rounded_rect(frame,stride,height,search.x+1,search.y+1,search.w-2,search.h-2,9,self.colors.well);
        // Magnifier.
        let glass_x = search.x + 20;
        let glass_y = search.y + 15;
        for (dx, dy) in [
            (-4i32, -4i32),
            (-3, -5),
            (-2, -5),
            (-1, -5),
            (0, -5),
            (1, -5),
            (2, -5),
            (3, -5),
            (4, -4),
            (5, -3),
            (5, -2),
            (5, -1),
            (5, 0),
            (5, 1),
            (5, 2),
            (5, 3),
            (4, 4),
            (3, 5),
            (2, 5),
            (1, 5),
            (0, 5),
            (-1, 5),
            (-2, 5),
            (-3, 5),
            (-4, 4),
            (-5, 3),
            (-5, 2),
            (-5, 1),
            (-5, 0),
            (-5, -1),
            (-5, -2),
            (-5, -3),
        ] {
            put(
                frame,
                stride,
                height,
                glass_x + dx,
                glass_y + dy,
                self.colors.muted,
            );
        }
        draw_line(
            frame,
            stride,
            height,
            glass_x + 4,
            glass_y + 4,
            glass_x + 9,
            glass_y + 9,
            self.colors.muted,
        );

        let (search_bytes, search_len) = start_menu::search_text();
        if search_len == 0 {
            draw_text(
                frame,
                stride,
                height,
                search.x + 38,
                search.y + 12,
                search.right() - 10,
                "Search apps",
                self.colors.muted,
            );
        } else {
            let text = core::str::from_utf8(&search_bytes[..search_len]).unwrap_or("");
            draw_text(
                frame,
                stride,
                height,
                search.x + 38,
                search.y + 12,
                search.right() - 10,
                text,
                self.colors.fg,
            );
        }

        for (i,name) in start_menu::GROUPS.iter().enumerate(){
            let r=menu.category(i);
            let current=start_menu::group()==i;
            if current || r.contains(mouse_x,mouse_y) {
                rounded_rect(frame,stride,height,r.x,r.y,r.w,r.h,8,self.colors.hover);
            }
            draw_text_centered(frame,stride,height,r.x+r.w as i32/2,r.y+4,name,
                if current {self.accent} else {self.colors.muted});
        }

        if menu.count == 0 {
            draw_text(
                frame,
                stride,
                height,
                panel.x + 24,
                panel.y + 150,
                panel.right(),
                "No matching apps",
                self.colors.muted,
            );
        }

        let selected = if start_menu::session().is_none() { start_menu::selection() } else { usize::MAX };
        for entry in menu.visible.clone() {
            let rect = menu.tiles[entry];
            let app = menu.apps[entry];
            let hovered = rect.contains(mouse_x, mouse_y);
            let background = if entry == selected {
                self.colors.selected
            } else if hovered {
                self.colors.hover
            } else {
                self.colors.tile
            };
            if hovered || entry==selected {rounded_rect(
                frame,
                stride,
                height,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                8,
                background,
            );}
            let stacked = rect.h >= 70;
            let icon_x = if stacked { rect.x+(rect.w as i32-38)/2 } else { rect.x+14 };
            let size = if stacked { 38 } else { 32 };
            self.app_icon(frame,stride,height,icon_x,if stacked {rect.y+7} else {rect.y+(rect.h as i32-32)/2},size,app);
            if self.prefs.dock.pins.ids().contains(&(app as u8)){
                rounded_rect(frame,stride,height,rect.right()-18,rect.y+8,10,3,2,self.accent);
            }
            if entry == selected {
                rounded_rect(frame, stride, height, rect.x, rect.y+(rect.h as i32-20)/2, 3, 20, 1, self.accent);
            }
            let name=match app {1=>"Monitor",2=>"Settings",6=>"Explorer",_=>start_menu::APPS[app].0};
            draw_text(
                frame,
                stride,
                height,
                if stacked { rect.x+(rect.w as i32-ui_art::text_width(name))/2 } else { rect.x+54 },
                if stacked { rect.y+rect.h as i32-26 } else { rect.y+(rect.h as i32-20)/2 },
                rect.right() - 8,
                name,
                self.colors.fg,
            );
        }

        let footer_y = panel.y + panel.h as i32 - 58;
        fill(
            frame,
            stride,
            height,
            panel.x + 20,
            footer_y,
            panel.w - 40,
            1,
            self.colors.line,
        );
        for (i, label) in ["Log out", "Restart", "Shut down"].iter().enumerate() {
            let r = menu.session[i];
            let tint = [self.colors.good, self.accent, self.colors.warn][i];
            let hovered = r.contains(mouse_x, mouse_y) || start_menu::session() == Some(i);
            if start_menu::session() == Some(i) {
                rounded_rect(frame,stride,height,r.x-2,r.y-2,r.w+4,r.h+4,16,tint);
            }
            rounded_rect(frame, stride, height, r.x, r.y, r.w, r.h, 14,
                blend(self.colors.bg, tint, if hovered { 80 } else { 28 }));
            rounded_rect(frame, stride, height, r.x+10, r.y+14, 3, 12, 1, tint);
            draw_text_centered(frame, stride, height, r.x+r.w as i32/2+4, r.y+10, label, tint);
        }
    }
}

// ---------------------------------------------------------------------------
// Layout structures and hit testing
// ---------------------------------------------------------------------------

enum Hit {
    InactiveOutput,
    Calendar,
    Category(usize),
    EditStyle,
    Motion(usize),
    Defaults,
    ConfirmDefaults,
    Control,
    SettingsPage(Page),
    SampleInterval,
    Wallpaper,
    Session(usize),
    StartButton,
    TaskbarApp(usize),
    Taskbar,
    MenuApp(usize),
    MenuInside,
    Titlebar(usize),
    ShortcutHelp(usize),
    Minimize(usize),
    Maximize(usize),
    Close(usize),
    Resize(usize),
    Body(usize),
    Swatch(usize),
    DisplayPreset(usize),
    DisplayCustom,
    DisplayApply,
    DisplayRefresh,
    Desktop,
}

impl Wm {
    fn accent_seed(&self)->u32 {
        let seed = if self.prefs.style.automatic {
            voryael_ui::style::wallpaper_accent(&self.wallpaper[..self.width * self.height])
        } else {
            ACCENTS[self.prefs.accent as usize]
        };
        self.prefs.details.accent(seed)
    }
    fn update_accent(&mut self) {
        self.colors=self.prefs.appearance.colors(self.accent_seed());
        self.accent=self.colors.accent;
        ui_art::select(self.prefs.appearance.font);
        self.files.sidebar_enabled=self.prefs.shell.sidebar;
        for files in self.other_files.iter_mut().flatten(){files.sidebar_enabled=self.prefs.shell.sidebar;}
        self.control_layout(self.prefs.shell.compact);
    }
    fn work_area(&self)->Rect {self.status_layout().map_or_else(||self.panel_layout().work,|(_,_,work)|work)}
    fn fit_panel(&mut self) {
        let area=self.work_area();
        for i in 0..self.windows.len() {
            let Some(mut w) = self.windows[i].filter(|w| w.tile.is_none()) else {continue};
            w.settle();
            if w.maximized {
                let area = self.work_on_output(w.x + (w.w / 2) as i32);
                w.set_bounds(Rect::new(area.x+8,area.y+8,area.w-16,area.h-16));
            } else {
                w.w=w.w.min(area.w-16).max(320);
                w.h=w.h.min(area.h-16).max(220);
                w.x=w.x.clamp(area.x,area.right()-w.w as i32);
                w.y=w.y.clamp(area.y,area.bottom()-w.h as i32);
            }
            self.windows[i] = Some(w);
        }
    }

}

struct MenuLayout {
    clip_bottom: i32,
    grid: Rect,
    cols: usize,
    rows: usize,
    visible: core::ops::Range<usize>,
    session: [Rect; 3],
    panel: Rect,
    search: Rect,
    tiles: [Rect; start_menu::APP_COUNT],
    apps: [usize; start_menu::APP_COUNT],
    count: usize,
}

impl MenuLayout {
    fn category(&self,i:usize)->Rect {
        let width=(self.panel.w-40)/start_menu::GROUPS.len();
        Rect::new(self.panel.x+20+(width*i) as i32,self.panel.y+104,width-3,28)
    }
    fn columns(width:usize) -> usize { if width>=900 {3} else {2} }
    fn new(area:Rect, reveal: u8) -> Self {
        let width=area.w;
        let cols = Self::columns(width);
        let panel_w = (if cols==3 {548usize} else {470}).min(width.saturating_sub(24));
        let panel_h = 466usize.min(area.h.saturating_sub(24));
        let slack = width.saturating_sub(panel_w);
        let panel_x = area.x+(slack / 2) as i32;
        let clip_bottom = area.bottom();
        let travel = panel_h as i32 + 8;
        let panel_y = clip_bottom - travel * i32::from(reveal) / 255;
        let mut apps = [0usize; start_menu::APP_COUNT];
        let count = start_menu::visible(&mut apps);
        let mut tiles = [Rect::new(0, 0, 0, 0); start_menu::APP_COUNT];
        let gap = 6usize;
        let tile_w = panel_w.saturating_sub(40 + (cols-1)*gap) / cols;
        let grid_h = panel_h.saturating_sub(138 + 62);
        let rows = ((grid_h + gap) / (48 + gap)).clamp(1, start_menu::APP_COUNT.div_ceil(cols));
        let tile_h = 88.min(grid_h.saturating_sub((rows-1)*gap) / rows);
        let first_row = start_menu::first_row().min(count.div_ceil(cols).saturating_sub(rows));
        let visible = first_row * cols..count.min((first_row + rows) * cols);
        for entry in visible.clone() {
            let column = entry % cols;
            let row = entry / cols - first_row;
            tiles[entry] = Rect::new(
                panel_x + 20 + (column * (tile_w + gap)) as i32,
                panel_y + 138 + (row * (tile_h + gap)) as i32,
                tile_w,
                tile_h,
            );
        }
        MenuLayout {
            clip_bottom,
            grid: Rect::new(panel_x + 20, panel_y + 138, panel_w - 40, grid_h),
            cols, rows, visible,
            session: core::array::from_fn(|i| {
                let w = (panel_w-60)/3;
                Rect::new(panel_x+20+(i*(w+10)) as i32, panel_y+panel_h as i32-49, w, 40)
            }),
            panel: Rect::new(panel_x, panel_y, panel_w, panel_h),
            search: Rect::new(panel_x + 20, panel_y + 60, panel_w.saturating_sub(40), 40),
            tiles,
            apps,
            count,
        }
    }
}

impl Wm {
    fn window_contains(&self,window: &Window, x: i32, y: i32) -> bool {
        self.output_clip(*window).contains(x,y) &&
        voryael_ui::paint::coverage(window.bounds(), self.prefs.details.corners as usize, x, y) >= 128
    }
}

fn help_button(window: &Window) -> Option<Rect> {
    if window.kind == WindowKind::Settings && window.w >= 420 {
        return Some(Rect::new(control_rects(window)[0].x - 86, window.y + 6, 82, 28));
    }
    matches!(window.kind, WindowKind::Files | WindowKind::Monitor).then(|| {
        let [minimize, _, _] = control_rects(window);
        Rect::new(minimize.x - 54, window.y + 6, 50, 28)
    })
}

fn control_rects(window: &Window) -> [Rect; 3] {
    let close = Rect::new(
        window.x + window.w as i32 - 46,
        window.y,
        46,
        TITLEBAR_H,
    );
    let maximize = Rect::new(close.x - 46, window.y, 46, TITLEBAR_H);
    let minimize = Rect::new(maximize.x - 46, window.y, 46, TITLEBAR_H);
    [minimize, maximize, close]
}

fn style_button(w: &Window) -> Rect {
    Rect::new(w.x + 16, w.y + TITLEBAR_H as i32 + 304, w.w - 32, 32)
}

fn terminal_add(w:&Window)->Option<Rect>{
    (w.w>=390 && fb::tabs().1.count_ones() < fb::TAB_LIMIT as u32)
        .then(||Rect::new(w.bounds().right()-185,w.y+6,30,28))
}

fn terminal_tabs(w:&Window)->impl Iterator<Item=(Rect,usize,bool)> {
    let (active,open)=fb::tabs();
    let count=open.count_ones() as usize;
    let pitch=((w.w-20)/count.max(1)).min(132);
    let (x,y)=(w.x+12,w.y+TITLEBAR_H as i32+6);
    (0..fb::TAB_LIMIT).filter(move |&i|count>1 && open & (1<<i)!=0).enumerate()
        .map(move |(n,i)|(Rect::new(x+(pitch*n) as i32,y,pitch-4,28),i,i==active))
}

fn wallpaper_button(window: &Window) -> Rect {
    let gap=if window.w>=360 {22}else{10};
    Rect::new(window.x+204+gap,window.y+TITLEBAR_H as i32+107,if window.w>=360 {116}else{94},28)
}

fn motion_buttons(window: &Window) -> [Rect; 2] {
    let width = (window.w - 60 - design::GAP) / 2;
    core::array::from_fn(|i| Rect::new(window.x+30+(i*(width+design::GAP)) as i32,
        window.y+TITLEBAR_H as i32+212, width, 28))
}

fn defaults_buttons(window: &Window) -> [Rect; 2] {
    let x = window.x + 30;
    let y = window.y + TITLEBAR_H as i32 + 376;
    [Rect::new(x,y,150,28), Rect::new(x+158,y,88,28)]
}

/// Fit the active window to either half of the work area, or restore its
/// original bounds with Down. Share the maximize button's restore state.
pub fn snap_key(key: Key) -> bool {
    if !matches!(key, Key::Left | Key::Right | Key::Down) { return false; }
    let mut wm = WM.lock();
    let Some(i) = wm.top_visible() else { return false; };
    let mut w = wm.windows[i].unwrap();
    let current = w.bounds();
    if w.tile.is_some() || wm.fullscreen.is_some() {
        return true;
    }
    w.settle();
    if key == Key::Down {
        if !w.maximized { return false; }
        (w.x, w.y, w.w, w.h) = w.restore;
        w.maximized = false;
    } else {
        if !w.maximized { w.restore = (w.x, w.y, w.w, w.h); }
        let area=wm.work_on_output(w.x + (w.w / 2) as i32);
        let edge=if key==Key::Left {area.x} else {area.right()-1};
        w.set_bounds(voryael_ui::layout::snap(area,edge,area.y+(area.h/2) as i32).unwrap_or(area));
        w.maximized = true;
    }
    let target = w.bounds();
    w.set_bounds(current);
    w.animate_to(target,wm.motion_duration());
    wm.windows[i] = Some(w);
    wm.dragging = None;
    wm.resizing = None;
    invalidate();
    true
}

/// Navigate Settings pages; on System, Enter cycles Monitor's saved interval.
pub fn settings_navigation(event: KeyEvent) -> bool {
    let mut wm = WM.lock();
    if !wm.settings_focused() || wm.display_input_active { return false; }
    if wm.settings_page==Page::Dock && event.key==Key::Enter && !event.repeat {wm.edit_dock(0);return true;}
    if wm.confirm_defaults {
        match event.key {
            Key::Enter if !event.repeat => wm.restore_defaults(),
            Key::Escape => { wm.confirm_defaults = false; invalidate(); }
            _ => {}
        }
        return true;
    }
    match event.key {
        Key::Tab => wm.settings_page = wm.settings_page.adjacent(event.shift),
        Key::Enter if wm.settings_page == Page::System => wm.cycle_interval(),
        Key::Char(b'p' | b'P') if wm.settings_page == Page::Appearance && !event.repeat => wm.change_motion(0),
        Key::Char(b'm' | b'M') if wm.settings_page == Page::Appearance && !event.repeat => wm.change_motion(1),
        _ => return false,
    }
    invalidate();
    true
}

pub fn file_key(event: KeyEvent) -> bool {
    let mut wm=WM.lock();
    let Some(window) = wm.top_visible().and_then(|i| wm.windows[i]) else { return false; };
    if window.kind != WindowKind::Files { return false; }
    wm.files.key(event, &window);
    #[cfg(feature = "native-run")]
    wm.open_selected_document();
    wm.save_explorer_view();
    if wm.files.take_closed() {
        if let Some(i) = wm.find(WindowKind::Files) { wm.close_window(i); }
    }
    invalidate();
    true
}

fn settings_swatches(window: &Window) -> [Rect; 4] {
    let start_x = window.x + 30;
    let start_y = window.y + TITLEBAR_H as i32 + 14 + 96;
    let mut swatches = [Rect::new(0, 0, 0, 0); 4];
    for (index, swatch) in swatches.iter_mut().enumerate() {
        *swatch = Rect::new(start_x + index as i32 * 46, start_y, 36, 22);
    }
    swatches
}

fn settings_swatch_at(window: &Window, x: i32, y: i32) -> Option<usize> {
    settings_swatches(window)
        .iter()
        .position(|swatch| swatch.contains(x, y))
}

struct DisplayControls {
    display_y: i32,
    presets: [Rect; 4],
    custom: Rect,
    apply: Rect,
    refresh: Rect,
}

fn display_controls(window: &Window) -> DisplayControls {
    let x = window.x + 16;
    let y = window.y + TITLEBAR_H as i32 + 14;
    let card_w = window.w.saturating_sub(32);
    let label_x = x + 14;
    let max_x = x + card_w as i32 - 14;
    let display_y = y;

    let gap = 6usize;
    let available = (max_x - label_x).max(0) as usize;
    let button_w = available.saturating_sub(gap * 3) / 4;
    let mut presets = [Rect::new(0, 0, 0, 0); 4];
    for (index, preset) in presets.iter_mut().enumerate() {
        *preset = Rect::new(
            label_x + (index * (button_w + gap)) as i32,
            display_y + 84,
            button_w.max(30),
            26,
        );
    }

    let apply_w = 64usize;
    let apply_x = max_x - apply_w as i32;
    let field_x = label_x + 78;
    let field_w = (apply_x - 8 - field_x).max(40) as usize;
    let custom = Rect::new(field_x, display_y + 120, field_w, 24);
    let apply = Rect::new(apply_x, display_y + 120, apply_w, 24);
    let refresh = Rect::new(
        label_x,
        display_y + 154,
        (max_x - label_x).max(0) as usize,
        22,
    );

    DisplayControls {
        display_y,
        presets,
        custom,
        apply,
        refresh,
    }
}

fn display_control_at(window: &Window, x: i32, y: i32) -> Option<Hit> {
    let controls = display_controls(window);
    for (index, preset) in controls.presets.iter().enumerate() {
        if preset.contains(x, y) {
            return Some(Hit::DisplayPreset(index));
        }
    }
    if controls.custom.contains(x, y) {
        return Some(Hit::DisplayCustom);
    }
    if controls.apply.contains(x, y) {
        return Some(Hit::DisplayApply);
    }
    if controls.refresh.contains(x, y) {
        return Some(Hit::DisplayRefresh);
    }
    None
}

// ---------------------------------------------------------------------------
// Settings controls and wallpaper
// ---------------------------------------------------------------------------

fn draw_button(
    frame: &mut [u32],
    stride: usize,
    height: usize,
    rect: &Rect,
    label: &str,
    selected: bool,
    hovered: bool,
    palette: design::Colors,
) {
    let colors = palette.control(selected, hovered);
    let size = frame.len().min(stride.saturating_mul(height));
    voryael_ui::paint::panel(&mut frame[..size],stride,*rect,design::CONTROL_RADIUS,colors.rim,colors.surface);
    let text_width = ui_art::text_width(label);
    let text_x = rect.x + (rect.w as i32 - text_width) / 2;
    draw_text(
        frame,
        stride,
        height,
        text_x.max(rect.x + 6),
        rect.y + if rect.h>32 { (rect.h as i32-20)/2 } else {4},
        rect.x + rect.w as i32 - 4,
        label,
        colors.text,
    );
}

fn preferred_refresh_label() -> TextBuffer {
    let mut label = TextBuffer::new();
    if let Some(hz) = display::preferred_hz() {
        label.push_dec(u64::from(hz));
        label.push_str(" Hz");
    } else {
        label.push_str("Not reported");
    }
    label
}

/// Use the same artwork for first run, desktop and authentication.
pub(crate) fn fill_wallpaper(buffer: &mut [u32], width: usize, height: usize, artwork: Wallpaper) {
    if artwork.render(buffer, width, height).is_none() {
        // Never leave stale presentation pixels behind a credential prompt.
        buffer.fill(Theme::DARK.wallpaper_top);
        diagnostics::serial_puts("[wm] could not render built-in wallpaper\n");
    }
}

/// Fresh wallpaper and an independent credential panel. No window data is read.
#[cfg(feature = "installed-system")]
pub(crate) fn authentication_surface(title: &str, hint: &str, secret: bool,cancel:bool) -> (usize, usize) {
    let (w, h) = fb::dimensions();
    let (cx, cy) = (w as i32 / 2, h as i32 / 2);
    let pixels = w.saturating_mul(h);
    // The presentation buffer is empty while locked. Borrow its capacity
    // instead of allocating another full 4K framebuffer next to the scene.
    let mut frame = mem::take(&mut WM.lock().presented);
    frame.clear();
    if pixels > MAX_SURFACE_PIXELS || w < 400 || h < 340 || frame.try_reserve_exact(pixels).is_err() {
        fb::text(24, 28, title, FG);
        fb::text(24, 68, hint, MUTED);
        WM.lock().presented=frame;
        return (24, 120);
    }
    frame.resize(pixels, 0);
    // On lock take only appearance values. Never sample a desktop or app surface.
    let (wall,c)={let wm=WM.lock();(wm.prefs.wallpaper,wm.colors)};
    fill_wallpaper(&mut frame, w, h, wall);
    let card = Rect::new(cx - 196, cy - 160, 392, 320);
    voryael_ui::paint::panel(&mut frame, w, card, 24, c.line, c.bg);
    if c.light {rounded_rect(&mut frame,w,h,cx-174,cy-72,44,44,14,0x30274b);}
    logo::draw(&mut frame, w, h, cx - 174, cy - 72, 44);
    draw_text(&mut frame, w, h, cx-116, cy - 61,cx+178, title, c.fg);
    fill(&mut frame,w,h,cx-174,cy-20,348,1,c.line);
    draw_text(&mut frame, w, h, cx-172, cy - 9,cx+172, hint, c.accent);
    voryael_ui::paint::panel(
        &mut frame,
        w,
        Rect::new(cx - 178, cy + 18, 356, 42),
        10,
        c.accent,
        design::WELL,
    );
    draw_text_centered(
        &mut frame,
        w,
        h,
        cx,
        cy + 78,
        if cancel {
            "Esc   Cancel      Enter   Continue"
        }else if secret {
            "F2   Show / hide      Enter   Sign in"
        } else {
            "Enter   Continue"
        },
        c.muted,
    );
    draw_text_centered(&mut frame,w,h,cx,cy+116,env!("VORYAEL_RELEASE_ASCII"),c.muted);
    if net::mac()!=[0;6] && w>=650 {
        let label=net::label();
        rounded_rect(&mut frame,w,h,w as i32-206,18,188,34,16,c.bg);
        draw_text_centered(&mut frame,w,h,w as i32-112,25,label,c.muted);
    }
    fb::present(&frame);
    frame.clear();
    if WM.lock().initialized {WM.lock().presented=frame;}
    ((cx - 172) as usize, (cy + 28) as usize)
}

#[cfg(feature="installed-system")]
pub(crate) fn credential_clock(){
    let (w,h)=fb::dimensions();
    if w<400 || h<340 {return;}
    if let Some(t)=rtc::local(){
        let c=WM.lock().colors;
        let time=TextBuffer::time(t);
        let date=TextBuffer::date(t);
        let x=w/2-172;
        let y=h/2-134;
        fb::fill_rect(x,y,344,48,c.bg);
        fb::clock_text(x,y+4,time.as_str(),c.fg);
        fb::text(w/2+172-ui_art::text_width(date.as_str()) as usize,y+12,date.as_str(),c.muted);
    }
}

/// Render validated GPT extents and actual volume information on the
/// foreground inspection screen. No allocation of a fourth full-size surface.
#[cfg(any(feature="installed-system",feature="installer-media"))]
pub(crate) fn disk_surface(report:&str,sectors:usize,entries:&[(usize,usize)])->bool{
    let (w,h)=fb::dimensions();
    if w<540 || h<440 || sectors==0 {return false;}
    let mut wm=WM.lock();
    let n=w.saturating_mul(h);
    if !wm.initialized || wm.frame.len()<n || wm.wallpaper.len()<n {return false;}
    let mut frame=mem::take(&mut wm.frame);
    let f=&mut frame[..n];
    f.copy_from_slice(&wm.wallpaper[..n]);
    let width=(w-32).min(802);
    let left=((w-width)/2) as i32;
    let y=(h/2) as i32-204;
    let c=wm.colors;
    let x=left+24;
    let right=x+width as i32-48;
    let track=width-48;
    voryael_ui::paint::panel(f,w,Rect::new(left,y,width,408),20,c.line,c.bg);
    wm.app_icon(f,w,h,x,y+18,34,4);
    draw_text(f,w,h,x+46,y+24,right,&alloc::format!("Disks   /   {} MiB   /   Read only",sectors/2048),c.fg);
    rounded_rect(f,w,h,x,y+68,track,26,6,c.well);
    let pos=|s:usize|((s.min(sectors) as u128*track as u128)/sectors as u128) as usize;
    for (i,&(start,len)) in entries.iter().enumerate(){
        let l=pos(start);
        let r=pos(start.saturating_add(len));
        if r>l {rounded_rect(f,w,h,x+l as i32,y+68,r-l,26,4,ACCENTS[i%4]);}
    }
    let mut part=0;
    // Six GPT entries plus three lines each for the profile and system root.
    // Keep both volume identities visible when cache statistics are present.
    let rows = report.lines().count().clamp(1, 12);
    let spacing = (244 / rows).min(27) as i32;
    for (i,line) in report.lines().take(rows).enumerate(){
        let row=y+108+i as i32*spacing;
        if line.starts_with("GPT ") {
            rounded_rect(f,w,h,x,row+4,11,11,4,ACCENTS[part%4]);
            part+=1;
        }
        draw_text(f,w,h,x+22,row,right,line,c.fg);
    }
    if let Ok(sb)=crate::fs::volume(|v|v.space()){
        let used=sb.total_blocks.saturating_sub(sb.free_blocks);
        let label=alloc::format!("Profile   {} / {} KiB used",used*sb.block_size/1024,sb.total_blocks*sb.block_size/1024);
        draw_text(f,w,h,x,y+360,right-142,&label,c.accent);
    }
    draw_text(f,w,h,right-138,y+360,right,"Enter   Return",c.muted);
    fb::present(f);
    wm.frame=frame;
    wm.presented.clear();
    true
}
