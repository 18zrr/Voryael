//! Trusted Browser controls live outside the pixels supplied by web content.
use super::*;
use crate::native::desktop::{self, event};
use arrayvec::ArrayString;

const BAR: usize = 38;
const BUTTON: usize = 38;
const LIBRARY_BUTTON: usize = 92;
fn library_pitch(r: Rect) -> usize {
    (r.w / LIBRARY.len()).min(LIBRARY_BUTTON).max(1)
}
const LIBRARY: [(&str, u32); 4] = [
    ("Bookmark", event::BOOKMARK),
    ("Saved", event::BOOKMARKS),
    ("History", event::HISTORY),
    ("Download", event::DOWNLOAD),
];
const ACTIONS: [(&str, u32); 6] = [
    ("<", event::BACK),
    (">", event::FORWARD),
    ("R", event::RELOAD),
    ("+", event::NEW_TAB),
    ("Tab", event::NEXT_TAB),
    ("x", event::CLOSE_TAB),
];

pub(super) fn viewport(w: &Window) -> Rect {
    Rect::new(
        w.x + 2,
        w.y + (TITLEBAR_H + 2 * BAR) as i32,
        w.w.saturating_sub(4).max(1),
        w.h.saturating_sub(TITLEBAR_H + 2 * BAR + 2).max(1),
    )
}

#[derive(Default)]
pub(super) struct Controls {
    address: Option<ArrayString<2048>>,
    selected: bool,
}

impl Controls {
    pub(super) const fn new() -> Self {
        Self {
            address: None,
            selected: false,
        }
    }

    fn edit(&mut self) {
        // Enter address mode even under heap pressure: typed URLs must
        // never fall through to the page's keyboard handler.
        let mut address = ArrayString::new();
        desktop::chrome(|url, _, _, _, _| address.push_str(url));
        self.address = Some(address);
        self.selected = true;
        invalidate();
    }

    pub(super) fn draw(
        &self,
        frame: &mut [u32],
        stride: usize,
        height: usize,
        w: &Window,
        palette: design::Colors,
    ) {
        let r = viewport(w);
        let top = r.y - (2 * BAR) as i32 + 3;
        for (i, (label, _)) in ACTIONS.iter().enumerate() {
            let x = r.x + (i * BUTTON) as i32;
            let b = Rect::new(x + 2, top, BUTTON - 3, BAR - 7);
            let (mx, my) = mouse::position();
            let hover = b.contains(mx, my);
            rounded_rect(
                frame,
                stride,
                height,
                b.x,
                top,
                b.w,
                b.h,
                7,
                if hover { palette.hover } else { palette.panel },
            );
            draw_text_centered(
                frame,
                stride,
                height,
                x + BUTTON as i32 / 2,
                top + 6,
                label,
                if hover { palette.accent } else { palette.fg },
            );
        }
        let x = r.x + (ACTIONS.len() * BUTTON) as i32;
        let address = Rect::new(
            x,
            top,
            r.w.saturating_sub(ACTIONS.len() * BUTTON + 5),
            BAR - 7,
        );
        voryael_ui::paint::panel(
            frame,
            stride,
            address,
            8,
            if self.address.is_some() {
                palette.accent
            } else {
                palette.line
            },
            palette.well,
        );
        let pitch = library_pitch(r);
        for (i, (name, _)) in LIBRARY.iter().enumerate() {
            let left = r.x + (pitch * i) as i32;
            let label = if ui_art::text_width(name) + 8 > pitch as i32 {
                ["Save", "Saved", "History", "Get"][i]
            } else {
                name
            };
            draw_text_centered(
                frame,
                stride,
                height,
                left + pitch as i32 / 2,
                top + BAR as i32 + 6,
                label,
                palette.fg,
            );
        }
        desktop::draw(frame, stride, r);
        desktop::chrome(|url, tab, count, status, error| {
            draw_text(
                frame,
                stride,
                height,
                r.x + (pitch * LIBRARY.len()) as i32 + 5,
                top + BAR as i32 + 8,
                r.right() - 3,
                status,
                palette.muted,
            );
            let prefix = TextBuffer::formatted(format_args!("{tab}/{count}   "));
            let (before, mut shown, after) = match self.address.as_deref() {
                Some(input) => ("", input, "|"),
                None => (prefix.as_str(), url, ""),
            };
            // While editing a long URL keep the caret in view. Otherwise
            // retain the leading origin instead of showing the URL tail.
            if self.address.is_some() && !self.selected {
                let mut room = address.w.saturating_sub(16) as i32 - ui_art::text_width(after);
                let mut start = shown.len();
                for (i, c) in shown.char_indices().rev() {
                    room -= ui_art::text_width(&shown[i..i + c.len_utf8()]);
                    if room < 0 {
                        break;
                    }
                    start = i;
                }
                shown = &shown[start..];
            }
            let color = if self.selected {
                palette.good
            } else {
                palette.fg
            };
            let mut left = x + 8;
            for part in [before, shown, after] {
                draw_text(
                    frame,
                    stride,
                    height,
                    left,
                    top + 6,
                    address.right() - 6,
                    part,
                    color,
                );
                left += ui_art::text_width(part);
            }
            if let Some(reason) = error {
                rounded_rect(
                    frame,
                    stride,
                    height,
                    r.x + 4,
                    r.y + 10,
                    r.w.saturating_sub(8),
                    32,
                    6,
                    palette.bg,
                );
                draw_text(
                    frame,
                    stride,
                    height,
                    r.x + 10,
                    r.y + 16,
                    r.right(),
                    reason,
                    palette.warn,
                );
            }
        });
    }

    pub(super) fn key(&mut self, e: KeyEvent) {
        if e.alt && matches!(e.key, Key::Left | Key::Right) {
            if e.pressed && !e.repeat {
                let kind = if e.key == Key::Left {
                    event::BACK
                } else {
                    event::FORWARD
                };
                if desktop::input(kind, 0, 0, 0, "") {
                    self.address = None;
                    self.selected = false;
                }
            }
            return;
        }
        if e.ctrl {
            let action = match e.key {
                Key::Char(b'l' | b'L') => {
                    if e.pressed {
                        self.edit();
                    }
                    return;
                }
                Key::Char(b't' | b'T') => Some(event::NEW_TAB),
                Key::Char(b'w' | b'W') => Some(event::CLOSE_TAB),
                Key::Char(b'r' | b'R') => Some(event::RELOAD),
                Key::Char(b'd' | b'D') => Some(event::BOOKMARK),
                Key::Char(b'b' | b'B') => Some(event::BOOKMARKS),
                Key::Char(b'h' | b'H') => Some(event::HISTORY),
                Key::Char(b's' | b'S') => Some(event::DOWNLOAD),
                Key::Tab => Some(event::NEXT_TAB),
                _ => None,
            };
            if let Some(kind) = action {
                if e.pressed && !e.repeat {
                    if desktop::input(kind, 0, 0, 0, "") {
                        self.address = None;
                        self.selected = false;
                    }
                }
                return;
            }
        }
        if let Some(input) = self.address.as_mut() {
            if !e.pressed {
                return;
            }
            match e.key {
                Key::Enter => {
                    if !desktop::input(event::NAVIGATE, 0, 0, 0, input) {
                        return;
                    }
                    self.address = None;
                }
                Key::Escape => self.address = None,
                Key::Char(b'a' | b'A') if e.ctrl => {
                    self.selected = true;
                    return;
                }
                Key::Char(b'v' | b'V') if e.ctrl => {
                    if self.selected {
                        input.clear();
                    }
                    crate::clipboard::read(|text| {
                        for byte in text.bytes().filter(|b| (32..=126).contains(b)) {
                            if input.try_push(byte as char).is_err() {
                                break;
                            }
                        }
                    });
                }
                Key::Backspace => {
                    if self.selected {
                        input.clear();
                    } else {
                        input.pop();
                    }
                }
                Key::Char(byte @ 32..=126) if !e.ctrl && !e.alt => {
                    if self.selected {
                        input.clear();
                    }
                    if input.len() < 2048 {
                        input.push(byte as char);
                    }
                }
                _ => return,
            }
            self.selected = false;
            invalidate();
            return;
        }
        let ch;
        let key = match e.key {
            Key::Char(c) if c.is_ascii() => {
                ch = [c];
                core::str::from_utf8(&ch).unwrap()
            }
            Key::Enter => "Enter",
            Key::Backspace => "Backspace",
            Key::Tab => "Tab",
            Key::Escape => "Escape",
            Key::Left => "ArrowLeft",
            Key::Right => "ArrowRight",
            Key::Up => "ArrowUp",
            Key::Down => "ArrowDown",
            Key::Home => "Home",
            Key::End => "End",
            Key::PageUp => "PageUp",
            Key::PageDown => "PageDown",
            Key::Delete => "Delete",
            _ => return,
        };
        let mods = u32::from(e.shift) | u32::from(e.ctrl) << 1 | u32::from(e.alt) << 2;
        desktop::input(
            event::KEY,
            u32::from(e.pressed),
            mods,
            u32::from(e.repeat),
            key,
        );
    }
}

impl Wm {
    pub(super) fn open_selected_document(&mut self) {
        if let Some(path) = self.files.browser_document.take() {
            self.open_window(WindowKind::Browser);
            if let Err(message) = desktop::open_document(&path) {
                crate::notifications::post("Browser", message);
            }
        }
    }

    pub(super) fn native_browser_pointer(
        &mut self,
        i: usize,
        w: Window,
        e: mouse::MouseEvent,
    ) -> bool {
        if self.browser_buttons == 0
            && (start_menu::is_open()
                || !matches!(self.hit_test(e.x, e.y), Hit::Body(index) if index == i))
        {
            return false;
        }
        let r = viewport(&w);
        if e.kind == mouse::EVENT_BUTTON_DOWN {
            self.focus_index(i);
        }
        if e.y < r.y && self.browser_buttons == 0 {
            if e.kind == mouse::EVENT_BUTTON_DOWN && e.button == mouse::BUTTON_LEFT {
                let offset = (e.x - r.x).max(0) as usize;
                let second_row = e.y >= r.y - BAR as i32;
                let action = if second_row {
                    LIBRARY.get(offset / library_pitch(r))
                } else {
                    ACTIONS.get(offset / BUTTON)
                };
                if let Some((_, action)) = action {
                    if desktop::input(*action, 0, 0, 0, "") {
                        self.browser_controls.address = None;
                        self.browser_controls.selected = false;
                    }
                } else if !second_row {
                    self.browser_controls.edit();
                }
                invalidate();
            }
            return true;
        }
        let x = ((e.x - r.x).clamp(0, r.w as i32 - 1) as usize * r.w.min(1280) / r.w) as u32;
        let y = ((e.y - r.y).clamp(0, r.h as i32 - 1) as usize * r.h.min(800) / r.h) as u32;
        let button = match e.button {
            mouse::BUTTON_LEFT => 1,
            mouse::BUTTON_MIDDLE => 2,
            mouse::BUTTON_RIGHT => 3,
            _ => 0,
        };
        if matches!(e.button, mouse::BUTTON_BACK | mouse::BUTTON_FORWARD)
            && matches!(e.kind, mouse::EVENT_BUTTON_DOWN | mouse::EVENT_BUTTON_UP)
        {
            if e.kind == mouse::EVENT_BUTTON_DOWN {
                let kind = if e.button == mouse::BUTTON_BACK {
                    event::BACK
                } else {
                    event::FORWARD
                };
                desktop::input(kind, 0, 0, 0, "");
            }
            return true;
        }
        match e.kind {
            mouse::EVENT_BUTTON_DOWN => {
                self.browser_controls.address = None;
                self.browser_controls.selected = false;
                self.browser_buttons |= e.button;
                desktop::input(event::POINTER_DOWN, x, y, button, "");
            }
            mouse::EVENT_BUTTON_UP => {
                self.browser_buttons &= !e.button;
                desktop::input(event::POINTER_UP, x, y, button, "");
            }
            mouse::EVENT_MOVE => {
                desktop::input(event::POINTER_MOVE, x, y, 0, "");
            }
            mouse::EVENT_PAN | mouse::EVENT_WHEEL => {
                let direction = match (e.kind == mouse::EVENT_PAN, e.scroll > 0) {
                    (false, true) => 4,
                    (false, false) => 5,
                    (true, false) => 6,
                    (true, true) => 7,
                };
                for _ in 0..e.scroll.unsigned_abs().min(8) {
                    desktop::input(event::SCROLL, x, y, direction, "");
                }
            }
            _ => return false,
        }
        true
    }
}
