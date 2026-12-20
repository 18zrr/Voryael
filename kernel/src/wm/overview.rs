//! Workspace switcher. Only geometry and public app identity enter previews.
use super::*;

impl Wm {
    pub(super) fn overview_key(&mut self, e: KeyEvent) -> bool {
        if self.overview.is_none() {
            if !e.super_key
                || e.key
                    != [Key::Tab, Key::Char(b'o'), Key::Char(b'g')]
                        [self.prefs.style.shortcut as usize]
                || self.search.is_some()
                || start_menu::is_open()
                || self.context.is_some()
            {
                return false;
            }
            self.overview = Some(self.top_visible().unwrap_or(MAX_WINDOWS));
            self.dragging = None;
            self.resizing = None;
        } else {
            let i = self.overview.unwrap();
            match e.key {
                Key::Escape => self.overview = None,
                Key::Enter => {
                    self.overview = None;
                    if i < MAX_WINDOWS && self.windows[i].is_some() {
                        self.restore_window(i);
                        self.focus_index(i);
                    }
                }
                Key::Delete if i < MAX_WINDOWS => {
                    self.overview = None;
                    self.close_window(i);
                }
                Key::PageDown | Key::PageUp => {
                    let n = if e.key == Key::PageDown {
                        (self.space + 1) % (self.empty + 1)
                    } else {
                        (self.space + self.empty) % (self.empty + 1)
                    };
                    self.select_space(
                        n,
                        if e.shift && i < MAX_WINDOWS {
                            Some(i)
                        } else {
                            None
                        },
                    );
                    self.overview = Some(self.top_visible().unwrap_or(MAX_WINDOWS));
                }
                Key::Tab | Key::Left | Key::Right | Key::Up | Key::Down => {
                    let reverse = matches!(e.key, Key::Up | Key::Left) || e.shift;
                    for k in 1..=MAX_WINDOWS {
                        let j = (i + if reverse { MAX_WINDOWS - k } else { k }) % MAX_WINDOWS;
                        if self.windows[j].is_some() {
                            self.overview = Some(j);
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
        self.pickup = None;
        invalidate();
        true
    }
    fn space_strip(&self, n: usize) -> Rect {
        let screen = self.shell_output();
        let pitch = (screen.w.saturating_sub(24) / (self.empty + 1)).min(100);
        let x = (screen.w - pitch * (self.empty + 1)) / 2 + n * pitch;
        Rect::new(screen.x + x as i32 + 2, 52, pitch.saturating_sub(4), 38)
    }
    fn preview(&self, i: usize) -> Rect {
        let cols = self.order_len.clamp(1, 3);
        let rows = self.order_len.div_ceil(cols).max(1);
        let j = self.windows[..i].iter().flatten().count();
        let screen = self.shell_output();
        let dx = (screen.w.saturating_sub(20) / cols).min(348);
        let dy = (self.height.saturating_sub(168) / rows).min(224);
        let zoom = usize::from(255 - self.overview_light.value()) / 16;
        let x = (screen.w - cols * dx) / 2 + j % cols * dx;
        let y = 104 + (self.height.saturating_sub(168 + rows * dy)) / 2 + j / cols * dy;
        Rect::new(
            screen.x + (x + 6 + zoom) as i32,
            (y + 6 + zoom) as i32,
            dx.saturating_sub(12 + 2 * zoom),
            dy.saturating_sub(12 + 2 * zoom),
        )
    }
    pub(super) fn overview_hover(&self, (x, y): (i32, i32)) -> (Option<usize>, Option<usize>) {
        let space = (0..=self.empty).find(|&n| self.space_strip(n).contains(x, y));
        let slot =
            (0..MAX_WINDOWS).find(|&i| self.windows[i].is_some() && self.preview(i).contains(x, y));
        (space, slot)
    }

    pub(super) fn overview_pointer(&mut self, e: mouse::MouseEvent) -> bool {
        if self.overview.is_none() {
            return false;
        }
        let (space, slot) = self.overview_hover((e.x, e.y));
        if e.button == mouse::BUTTON_LEFT {
            if e.kind == mouse::EVENT_BUTTON_DOWN {
                self.pickup = slot;
                if let Some(i) = slot {
                    self.overview = Some(i);
                } else if let Some(n) = space {
                    self.select_space(n, None);
                    self.overview = None;
                }
                invalidate();
            }
            if e.kind == mouse::EVENT_BUTTON_UP {
                if let Some(i) = self.pickup.take() {
                    if let Some(n) = space {
                        self.select_space(n, Some(i));
                        self.overview = None;
                    } else if slot == Some(i) {
                        self.restore_window(i);
                        self.focus_index(i);
                        self.overview = None;
                    }
                    invalidate();
                }
            }
        }
        true
    }
    pub(super) fn draw_overview(&self, f: &mut [u32]) {
        let (w, h) = (self.width, self.height);
        let (hover_space, hover_slot) = self.overview_hover(mouse::position());
        let alpha = self.overview_light.value();
        let tint = if self.colors.light {
            alpha.saturating_sub(36)
        } else {
            alpha / 2
        };
        for (p, &bg) in f.iter_mut().zip(&self.wallpaper) {
            *p = blend(bg, self.colors.bg, tint);
        }
        let screen = self.shell_output();
        let center = screen.x + (screen.w / 2) as i32;
        draw_text_centered(f, w, h, center, 20, "Workspaces", self.colors.fg);
        for n in 0..=self.empty {
            let r = self.space_strip(n);
            let label = self.space_label(n);
            draw_button(
                f,
                w,
                h,
                &r,
                &label,
                n == self.space,
                hover_space == Some(n),
                self.colors,
            );
        }
        for (i, slot) in self.windows.iter().enumerate() {
            let Some(win) = slot else { continue };
            let r = self.preview(i);
            let selected = self.overview == Some(i);
            voryael_ui::paint::panel(
                f,
                w,
                r,
                18,
                if selected {
                    self.accent
                } else {
                    self.colors.line
                },
                if selected {
                    self.colors.selected
                } else if hover_slot == Some(i) {
                    self.colors.hover
                } else {
                    self.colors.bg
                },
            );
            if r.h < 70 {
                continue;
            }
            // A scaled wallpaper and window outline show position without
            // copying terminal, file or browser pixels.
            let map = Rect::new(r.x + 12, r.y + 10, r.w.saturating_sub(24), r.h - 52);
            // Share the horizontal sample indices across all rows.
            let mut columns = [0usize; 348];
            for (x, column) in columns[..map.w].iter_mut().enumerate() {
                *column = x * w / map.w;
            }
            for y in 0..map.h {
                let src = (y * h / map.h) * w;
                let dst = (map.y as usize + y) * w + map.x as usize;
                for (p, x) in f[dst..dst + map.w].iter_mut().zip(&columns) {
                    *p = self.wallpaper[src + x];
                }
            }
            let b = win.bounds();
            let mini = Rect::new(
                map.x + (b.x * map.w as i32 / w as i32),
                map.y + b.y * map.h as i32 / h as i32,
                b.w * map.w / w,
                b.h * map.h / h,
            );
            let visible = mini.intersection(map);
            if let Some(m) = visible {
                voryael_ui::paint::panel(f, w, m, 6, self.accent, self.colors.panel);
                if m.w > 24 && m.h > 24 {
                    rounded_rect(f, w, h, m.x + 5, m.y + 5, m.w - 10, 4, 2, self.colors.line);
                }
            }
            // Keep scrolled-out columns identifiable, with direction relative
            // to the current viewport. No client surfaces are retained.
            let bounds = visible.filter(|m| m.w >= 44 && m.h >= 44).unwrap_or(map);
            let size = bounds.w.min(bounds.h).saturating_sub(20).min(48);
            if size >= 16 {
                let cx = bounds.x + bounds.w as i32 / 2;
                let cy = bounds.y + bounds.h as i32 / 2;
                self.app_icon(
                    f,
                    w,
                    h,
                    cx - size as i32 / 2,
                    cy - size as i32 / 2,
                    size,
                    win.kind.icon(),
                );
                if visible.is_none() && map.w >= 130 {
                    let left = mini.right() <= map.x;
                    let x = if left { map.x + 8 } else { map.right() - 36 };
                    rounded_rect(f, w, h, x, cy - 14, 28, 28, 14, self.colors.bg);
                    draw_text_centered(
                        f,
                        w,
                        h,
                        x + 14,
                        cy - 10,
                        if left { "<" } else { ">" },
                        self.accent,
                    );
                }
            }
            if size < 16 {
                self.app_icon(f, w, h, r.x + 12, r.bottom() - 34, 24, win.kind.icon());
            }
            let label = alloc::format!(
                "{}   /   {}{}",
                win.space + 1,
                win.kind.title(),
                if win.minimized { "   -" } else { "" }
            );
            draw_text(
                f,
                w,
                h,
                r.x + if size < 16 { 44 } else { 14 },
                r.bottom() - 32,
                r.right() - 8,
                &label,
                self.colors.fg,
            );
        }
        draw_text_centered(
            f,
            w,
            h,
            center,
            h as i32 - 42,
            "Enter  Focus      Delete  Close      Drag to workspace      Esc  Back",
            self.colors.muted,
        );
    }
}
