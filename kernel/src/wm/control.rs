//! Control Center and ephemeral, session-local banners.
use super::*;
use crate::notifications;

const ACTIONS: [&str; 18] = [
    "Network",
    "Expand",
    "Do not disturb",
    "Layout",
    "Appearance",
    "Settings",
    "Display",
    "Input",
    "Quality",
    "Motion",
    "Search",
    "Monitor",
    "Log out",
    "Restart",
    "Shut down",
    "Devices",
    "Dismiss latest",
    "Clear history",
];
const HISTORY: i32 = 390;

pub(super) fn content_height(compact: bool) -> usize {
    if compact {
        210
    } else {
        HISTORY as usize + notifications::count().max(1) * 46 + 10
    }
}

fn count(w: &Window) -> usize {
    if w.compact {
        8
    } else {
        ACTIONS.len()
    }
}
fn calendar_button(w: &Window, index: usize) -> Rect {
    let width = (w.w - 52) / 4;
    Rect::new(
        w.x + 14 + (index * (width + 8)) as i32,
        w.y + TITLEBAR_H as i32 + 12,
        width,
        32,
    )
}

fn calendar_link(w: &Window) -> Rect {
    Rect::new(
        w.bounds().right() - 119,
        w.y + TITLEBAR_H as i32 + 325,
        100,
        26,
    )
}
fn button(w: &Window, i: usize) -> Rect {
    if i >= ACTIONS.len() {
        return Rect::new(
            w.x + 18,
            w.y + TITLEBAR_H as i32 + HISTORY + 46 * (i - ACTIONS.len()) as i32,
            w.w - 36,
            44,
        );
    }
    let width = (w.w - 44) / 2;
    let y = match i / 2 {
        0 => 10,
        n @ 1..=5 => 54 + (n - 1) * 39,
        n @ 6..=7 => 258 + (n - 6) * 36,
        _ => 352,
    };
    Rect::new(
        w.x + 18 + (i % 2 * (width + 8)) as i32,
        w.y + (TITLEBAR_H + y) as i32,
        width,
        if i < 12 { 34 } else { 30 },
    )
}

impl Wm {
    pub(super) fn calendar(&mut self, offset: Option<i16>) {
        let Some(id) = self.find(WindowKind::Control) else {
            return;
        };
        self.control_layout(offset.is_none() && self.prefs.shell.compact);
        let w = self.windows[id].as_mut().unwrap();
        w.calendar = offset.map(|n| n.clamp(-1200, 1200));
        w.scroll = 0;
        self.control_cursor = None;
        invalidate();
    }

    fn draw_calendar(&self, f: &mut [u32], w: &Window, offset: i16, mx: i32, my: i32) {
        let h = f.len() / self.width;
        for (i, label) in ["<", "Today", ">", "Back"].into_iter().enumerate() {
            let r = calendar_button(w, i);
            draw_button(
                f,
                self.width,
                h,
                &r,
                label,
                false,
                r.contains(mx, my),
                self.colors,
            );
        }
        let top = w.y + TITLEBAR_H as i32;
        let center = w.x + (w.w / 2) as i32;
        let Some(t) = self.clock else {
            draw_text_centered(
                f,
                self.width,
                h,
                center,
                top + 60,
                "Clock unavailable",
                self.colors.muted,
            );
            return;
        };
        let months = i32::from(t.year) * 12 + i32::from(t.month) - 1 + i32::from(offset);
        let year = (months / 12) as u16;
        let month = (months % 12 + 1) as u8;
        let name = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ][month as usize - 1];
        draw_text_centered(
            f,
            self.width,
            h,
            center,
            top + 57,
            &alloc::format!("{name}  {year}"),
            self.colors.fg,
        );
        // Gregorian day zero (0001-01-01) was a Monday.
        let y = usize::from(year) - 1;
        let first = (365 * y + y / 4 - y / 100
            + y / 400
            + (1..month)
                .map(|m| usize::from(rtc::month_days(year, m)))
                .sum::<usize>())
            % 7;
        let pitch = (w.w as i32 - 28) / 7;
        let col = |i: usize| center + (i as i32 - 3) * pitch;
        for (i, label) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
            .into_iter()
            .enumerate()
        {
            draw_text_centered(f, self.width, h, col(i), top + 91, label, self.colors.muted);
        }
        for day in 1..=rtc::month_days(year, month) {
            let i = first + usize::from(day) - 1;
            let (x, y) = (col(i % 7), top + 126 + (i / 7) as i32 * 34);
            let today = offset == 0 && day == t.day;
            if today {
                rounded_rect(f, self.width, h, x - 16, y - 6, 32, 32, 16, self.accent);
            }
            draw_text_centered(
                f,
                self.width,
                h,
                x,
                y,
                &alloc::format!("{day}"),
                if today {
                    self.colors.bg
                } else {
                    self.colors.fg
                },
            );
        }
    }

    pub(super) fn control_layout(&mut self, compact: bool) {
        let Some(id) = self.find(WindowKind::Control) else {
            return;
        };
        let area = self.work_area();
        let duration = self.motion_duration();
        let w = self.windows[id].as_mut().unwrap();
        if compact == w.compact {
            return;
        }
        self.control_cursor = None;
        w.compact = compact;
        w.scroll = 0;
        if w.tile.is_none() && !w.maximized && self.fullscreen.is_none() {
            let h = (if compact { 254usize } else { 522 }).min(area.h.saturating_sub(20));
            let y = w.y.min(area.bottom() - h as i32 - 8);
            w.animate_to(Rect::new(w.x, y, w.w, h), duration);
        }
    }

    /// Opening a notification must reveal history even with compact controls.
    /// This is temporary; don't replace the user's preferred layout.
    pub(super) fn open_history(&mut self) {
        self.open_window(WindowKind::Control);
        self.control_layout(false);
        if let Some(id) = self.find(WindowKind::Control) {
            let w = self.windows[id].as_mut().unwrap();
            w.settle();
            w.scroll = (TITLEBAR_H + HISTORY as usize + 54).saturating_sub(w.h);
            self.control_cursor = (notifications::count() != 0).then_some(ACTIONS.len());
        }
        self.banner_until = 0;
    }

    fn notice_action(&mut self, row: usize, dismiss: bool) {
        let Some(n) = notifications::grouped()
            .get(row)
            .copied()
            .filter(|n| n.id != 0)
        else {
            return;
        };
        if dismiss {
            notifications::dismiss(n.id);
            self.control_cursor = None;
        } else {
            // Only dispatch known, local destinations. Never interpret text
            // supplied by applications as a path or a command.
            match n.source {
                "Screenshot" | "Explorer" | "Editor" => {
                    if self.find(WindowKind::Files).is_none() {
                        self.files.refresh();
                    }
                    self.open_window(WindowKind::Files);
                }
                "Settings" | "Storage" => {
                    self.settings_page = if n.source == "Storage" {
                        Page::Storage
                    } else {
                        Page::System
                    };
                    self.confirm_defaults = false;
                    self.display_input_active = false;
                    self.open_window(WindowKind::Settings);
                }
                "Browser" => self.open_window(WindowKind::Browser),
                _ => {}
            }
        }
        invalidate();
    }

    pub(super) fn control_key(&mut self, e: KeyEvent) -> Option<Action> {
        if e.alt
            || e.super_key
            || e.ctrl
            || self.search.is_some()
            || self.context.is_some()
            || start_menu::is_open()
        {
            return None;
        }
        let i = self.top_visible()?;
        let w = self.windows[i]?;
        if w.kind != WindowKind::Control {
            return None;
        }
        if let Some(offset) = w.calendar {
            match e.key {
                Key::Escape | Key::Char(b'c') => self.calendar(None),
                Key::Left => self.calendar(Some(offset - 1)),
                Key::Right => self.calendar(Some(offset + 1)),
                Key::Home => self.calendar(Some(0)),
                _ => return None,
            }
            return Some(Action::None);
        }
        if e.key == Key::Char(b'c') && !e.repeat {
            self.calendar(Some(0));
            return Some(Action::None);
        }
        let n = count(&w) + if w.compact { 0 } else { notifications::count() };
        self.control_cursor = self.control_cursor.filter(|&v| v < n);
        match e.key {
            Key::Escape => self.close_window(i),
            Key::Tab | Key::Left | Key::Right | Key::Up | Key::Down => {
                let delta = match e.key {
                    Key::Up => n - 2,
                    Key::Down => 2,
                    Key::Left => n - 1,
                    Key::Tab if e.shift => n - 1,
                    _ => 1,
                };
                let next = self.control_cursor.map_or(0, |v| {
                    if v >= ACTIONS.len() && matches!(e.key, Key::Up | Key::Down) {
                        (v + if e.key == Key::Up { n - 1 } else { 1 }) % n
                    } else {
                        (v + delta) % n
                    }
                });
                self.control_cursor = Some(next);
                self.windows[i].as_mut()?.scroll =
                    (button(&w, next).bottom() - w.bounds().bottom() + 12).max(0) as usize;
            }
            Key::Enter if !e.repeat => {
                let r = button(&w, self.control_cursor?);
                return Some(self.control_click(&w, r.x + 1, r.y + 1));
            }
            Key::Delete if !e.repeat => {
                self.notice_action(self.control_cursor?.checked_sub(ACTIONS.len())?, true);
            }
            _ => return None,
        }
        invalidate();
        Some(Action::None)
    }

    pub(super) fn control_click(&mut self, w: &Window, x: i32, y: i32) -> Action {
        if let Some(offset) = w.calendar {
            if let Some(i) = (0..4).find(|&n| calendar_button(w, n).contains(x, y)) {
                self.calendar([Some(offset - 1), Some(0), Some(offset + 1), None][i]);
            }
            return Action::None;
        }
        if !w.compact {
            if calendar_link(w).contains(x, y) {
                self.calendar(Some(0));
                return Action::None;
            }
            if let Some(row) = (0..notifications::count())
                .find(|&row| button(w, ACTIONS.len() + row).contains(x, y))
            {
                self.notice_action(row, x >= w.bounds().right() - 50);
                return Action::None;
            }
        }
        let Some(i) = (0..count(w)).find(|&i| button(w, i).contains(x, y)) else {
            return Action::None;
        };
        match i {
            0 | 5 | 6 | 7 | 15 => {
                self.settings_page = match i {
                    0 => Page::Network,
                    6 => Page::Display,
                    7 => Page::Input,
                    15 => Page::Devices,
                    _ => Page::System,
                };
                self.display_input_active = false;
                self.confirm_defaults = false;
                self.open_window(WindowKind::Settings);
            }
            1 => {
                self.prefs.shell.compact = !w.compact;
                self.control_layout(!w.compact);
                self.save_preferences();
            }
            2 => {
                self.prefs.shell.dnd = !self.prefs.shell.dnd;
                self.banner_until = 0;
                self.save_preferences();
            }
            3 => {
                self.tiling = !self.tiling;
                self.retile();
            }
            4 => self.edit(),
            8 | 9 => self.change_motion(i - 8),
            10 => self.open_search(),
            11 => self.open_window(WindowKind::Monitor),
            12..=14 => return self.session_action(i - 12),
            16 => notifications::dismiss(notifications::latest().id),
            17 => self.confirm_action = Some(palette::Confirmation::ClearHistory),
            _ => {}
        }
        invalidate();
        Action::None
    }

    pub(super) fn draw_control(&self, f: &mut [u32], w: &Window, mx: i32, my: i32) {
        if let Some(offset) = w.calendar {
            return self.draw_calendar(f, w, offset, mx, my);
        }
        let h = f.len() / self.width;
        let left = w.x + 18;
        let top = w.y + TITLEBAR_H as i32;
        let right = w.x + w.w as i32 - 18;
        for (i, &label) in ACTIONS[..count(w)].iter().enumerate() {
            let r = button(w, i);
            let label = match i {
                0 => net::label(),
                1 if !w.compact => "Compact",
                2 if self.prefs.shell.dnd => "DND enabled",
                8 => self.prefs.preset.label(),
                _ => label,
            };
            let on = (i == 2 && self.prefs.shell.dnd)
                || (i == 3 && self.tiling)
                || (i == 9 && self.prefs.reduced_motion);
            let selected = self.control_cursor == Some(i);
            let hovered = r.contains(mx, my);
            if selected || hovered || on || matches!(i, 2 | 3 | 8 | 9) {
                let c = self.colors.control(selected, hovered);
                let surface = if on { self.colors.selected } else { c.surface };
                voryael_ui::paint::panel(
                    f,
                    self.width,
                    r,
                    9,
                    if selected { self.accent } else { surface },
                    surface,
                );
            }
            let switch = matches!(i, 2 | 3 | 9);
            let label = match i {
                2 if r.w < 180 => "DND",
                3 => "Tiling",
                9 if r.w < 180 => "Reduce",
                9 => "Reduce motion",
                _ => label,
            };
            if switch {
                voryael_ui::paint::toggle(f, self.width, r.right() - 43, r.y + 8, on, self.colors);
            }
            draw_text(
                f,
                self.width,
                h,
                r.x + 10,
                r.y + (r.h as i32 - 20) / 2,
                r.right() - if switch { 46 } else { 5 },
                label,
                if i == 14 {
                    self.colors.warn
                } else if i == 1 || on {
                    self.accent
                } else {
                    self.colors.fg
                },
            );
        }
        if w.compact {
            return;
        }
        fill(
            f,
            self.width,
            h,
            left,
            top + 250,
            w.w - 36,
            1,
            self.colors.line,
        );
        draw_text(
            f,
            self.width,
            h,
            left,
            top + 329,
            right,
            "Notifications",
            self.accent,
        );
        let link = calendar_link(w);
        draw_button(
            f,
            self.width,
            h,
            &link,
            "Calendar",
            false,
            link.contains(mx, my),
            self.colors,
        );
        let history = notifications::grouped();
        if history[0].source.is_empty() {
            draw_text(
                f,
                self.width,
                h,
                left,
                top + HISTORY,
                right,
                "No notifications this session",
                self.colors.muted,
            );
        }
        for (i, n) in history
            .iter()
            .take_while(|n| !n.source.is_empty())
            .enumerate()
        {
            let row = top + HISTORY + i as i32 * 46;
            let rect = button(w, ACTIONS.len() + i);
            if self.control_cursor == Some(ACTIONS.len() + i) || rect.contains(mx, my) {
                voryael_ui::paint::panel(f, self.width, rect, 7, self.accent, self.colors.selected);
            }
            draw_text(
                f,
                self.width,
                h,
                right - 19,
                row + 10,
                right,
                "x",
                self.colors.muted,
            );
            if matches!(
                n.source,
                "Explorer" | "Editor" | "Screenshot" | "Browser" | "Settings" | "Storage"
            ) {
                draw_text(
                    f,
                    self.width,
                    h,
                    right - 82,
                    row + 2,
                    right - 28,
                    "Open",
                    self.accent,
                );
            }
            let age = (timer::ticks() / 100).saturating_sub(n.second);
            let label = if i > 0 && history[i - 1].source == n.source {
                alloc::format!("   +  {age}s ago")
            } else {
                alloc::format!("{}   /   {age}s ago", n.source)
            };
            draw_text(
                f,
                self.width,
                h,
                left + 6,
                row + 2,
                right - 85,
                &label,
                self.colors.muted,
            );
            draw_text(
                f,
                self.width,
                h,
                left + 6,
                row + 21,
                right - 32,
                n.text(),
                self.colors.fg,
            );
        }
    }

    pub(super) fn banner_tick(&mut self, now: u64) {
        let n = notifications::latest();
        if n.id > self.banner_id {
            self.banner_id = n.id;
            self.banner_start = n.created;
            let muted = notifications::SOURCES
                .iter()
                .position(|&s| s == n.source)
                .is_some_and(|i| self.prefs.shell.muted & (1 << i) != 0);
            self.banner_until = if muted || self.prefs.shell.dnd {
                0
            } else {
                n.created + 450
            };
            invalidate();
        }
        if self.banner_until != 0 && (now >= self.banner_until || n.id != self.banner_id) {
            self.banner_until = 0;
            invalidate();
        } else if self.banner_until != 0
            && now.saturating_sub(self.banner_start) < self.motion_duration()
        {
            invalidate();
        }
    }

    fn banner(&self) -> Option<Rect> {
        if self.banner_until == 0
            || self.fullscreen.is_some()
            || self.overview.is_some()
            || self.search.is_some()
            || self.editor.is_some()
            || self.context.is_some()
            || self.confirm_action.is_some()
            || start_menu::is_open()
            || self
                .top_visible()
                .is_some_and(|i| self.windows[i].unwrap().kind == WindowKind::Control)
        {
            return None;
        }
        let area = self.shell_work();
        let width = 380.min(area.w.saturating_sub(24));
        let d = self.motion_duration();
        let shift =
            12 * d.saturating_sub(timer::ticks().saturating_sub(self.banner_start)) / d.max(1);
        Some(Rect::new(
            area.right() - width as i32 - 12,
            area.y + 14 - shift as i32,
            width,
            68,
        ))
    }
    pub(super) fn draw_banner(&self, f: &mut [u32]) {
        let Some(r) = self.banner() else { return };
        let n = notifications::latest();
        self.glass(f, r, 14, self.colors.panel);
        draw_text(
            f,
            self.width,
            self.height,
            r.x + 16,
            r.y + 10,
            r.right() - 40,
            n.source,
            self.accent,
        );
        draw_text(
            f,
            self.width,
            self.height,
            r.right() - 25,
            r.y + 10,
            r.right() - 6,
            "x",
            self.colors.muted,
        );
        draw_text(
            f,
            self.width,
            self.height,
            r.x + 16,
            r.y + 35,
            r.right() - 12,
            n.text(),
            self.colors.fg,
        );
    }
    pub(super) fn banner_click(&mut self, e: mouse::MouseEvent) -> bool {
        if e.kind != mouse::EVENT_BUTTON_DOWN || e.button != mouse::BUTTON_LEFT {
            return false;
        }
        let Some(r) = self.banner().filter(|r| r.contains(e.x, e.y)) else {
            return false;
        };
        self.banner_until = 0;
        if e.x < r.right() - 36 {
            self.open_history();
        }
        invalidate();
        true
    }
}
