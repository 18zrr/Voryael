//! Paint from the same clipped cell layout used for dispatch.
use super::input::{Command, ROW};
use super::*;
use voryael_ui::paint::{coverage, Optics};
static MARKS: &[u8; CAP * 96 * 96] = include_bytes!("../../dock_icons.alpha");

/// One scale per application. Coverage occupies the high byte so an icon
/// never caches wallpaper or client pixels when it moves between windows.
pub(super) struct Icon {
    key: Option<(usize, u32, u32)>,
    rgba: Vec<u32>,
}
impl Icon {
    pub(super) const fn new() -> Self {
        Self {
            key: None,
            rgba: Vec::new(),
        }
    }
}

/// Bounded, cursor-free pre-dock scene. Invalidated by every client change.
pub(in crate::wm) struct Underlay {
    rect: Rect,
    pixels: Vec<u32>,
}
impl Underlay {
    pub(super) const fn new() -> Self {
        Self {
            rect: ZERO,
            pixels: Vec::new(),
        }
    }
    pub(super) fn clear(&mut self) {
        self.rect = ZERO;
        self.pixels.fill(0);
    }
    fn save(&mut self, f: &[u32], stride: usize, r: Rect) {
        self.rect = ZERO;
        if r.w == 0
            || r.w * r.h > 480_000
            || self
                .pixels
                .try_reserve_exact((r.w * r.h).saturating_sub(self.pixels.len()))
                .is_err()
        {
            return;
        }
        self.pixels.resize(self.pixels.len().max(r.w * r.h), 0);
        for (row, y) in self.pixels.chunks_exact_mut(r.w).zip(r.y..r.bottom()) {
            let i = y as usize * stride + r.x as usize;
            row.copy_from_slice(&f[i..i + r.w]);
        }
        self.rect = r;
    }
    fn restore(&self, f: &mut [u32], stride: usize, r: Rect) -> bool {
        if r.w == 0 || self.rect != r {
            return false;
        }
        for (row, y) in self.pixels.chunks_exact(r.w).zip(r.y..r.bottom()) {
            let i = y as usize * stride + r.x as usize;
            f[i..i + r.w].copy_from_slice(row);
        }
        true
    }
}

fn name(id: u8) -> &'static str {
    start_menu::APPS[id as usize]
        .0
        .split(" - ")
        .next()
        .unwrap_or("")
}
impl Wm {
    /// The strip includes the largest animated popups. For a settled dock
    /// without one, reserve the panel, shadow, tooltip and space buttons.
    pub(in crate::wm) fn caret_exposed(&self, r: Rect) -> bool {
        let strip = self.dock_strip();
        if strip.w == 0 || self.motion_pending || self.bar.pending { return false; }
        if strip.intersection(r).is_none() { return true; }
        let p = self.bar.layout.panel;
        self.bar.preview.value() == 0 && self.bar.hover.is_none()
            && self.switcher().is_none_or(|s| s.intersection(r).is_none())
            && Rect::new(p.x - 64, p.y - 64, p.w + 128, p.h + 128).intersection(r).is_none()
    }

    /// A later dock animation must not restore the previous blink phase.
    pub(in crate::wm) fn invalidate_underlay(&self, damage: Rect) {
        let mut cache = self.bar.under.borrow_mut();
        if cache.rect.intersection(damage).is_some() { cache.rect = ZERO; }
    }

    fn dock_strip(&self) -> Rect {
        let p = self.bar.rest;
        let r = p.panel;
        if r.w == 0
            || self.editor.is_some()
            || self.search.is_some()
            || self.confirm_action.is_some()
            || self.context.is_some()
            || self.overview.is_some()
            || self.overview_light.value() != 0
            || self.menu_reveal.value() != 0
            || self.departure.is_some()
            || self.dragging.is_some()
            || self.resizing.is_some()
            || self.bar.busy()
            || self.bar.dismissing.is_some()
            || self.bar.resize.value() != 255
            || self.banner_until != 0
            || self.prefs.shell.edge != 0
            || self.fullscreen.is_some()
            || !self.prefs.placement.dock
            || LOGGED_OUT.load(Ordering::Acquire)
        {
            return ZERO;
        }
        if self.modal_surface() {
            return ZERO;
        }
        // Include zoom, switcher, tooltip, window picker and the whole shadow.
        let side = 148 + ((self.empty + 1) * 32 + 36) as i32;
        let head = if p.edge >= 2 {
            342
        } else {
            200.max(
                144 + 36
                    * self
                        .bar
                        .groups
                        .iter()
                        .map(|g| g.windows.count_ones() as i32)
                        .max()
                        .unwrap_or(0),
            )
        };
        let candidate = if p.edge < 2 {
            Rect::new(
                r.x - side,
                r.y - head,
                r.w + 2 * side as usize,
                r.h + 2 * head as usize,
            )
        } else {
            Rect::new(
                r.x - head,
                r.y - side,
                r.w + 2 * head as usize,
                r.h + 2 * side as usize,
            )
        };
        candidate
            .intersection(Rect::new(0, 0, self.width, self.height))
            .unwrap_or(ZERO)
    }
    pub(in crate::wm) fn remember_dock(&self, f: &[u32]) {
        let r = self.dock_strip();
        if self.motion_pending || self.bar.pending && self.bar.slide.value() != 255 {
            self.bar.under.borrow_mut().rect = ZERO;
        } else {
            self.bar.under.borrow_mut().save(f, self.width, r);
        }
    }
    pub(in crate::wm) fn redraw_dock(&self, f: &mut [u32], x: i32, y: i32) -> Option<Rect> {
        let p = self.bar.rest;
        let strip = self.dock_strip();
        // A window under a moving pointer can have its own hover feedback.
        if self.last_pointer != (x, y)
            && ![self.last_pointer, (x, y)]
                .iter()
                .all(|&(a, b)| p.panel.contains(a, b))
        {
            return None;
        }
        if !self.bar.under.borrow().restore(f, self.width, strip) {
            return None;
        }
        self.draw_taskbar(f, x, y);
        Some(strip)
    }
    fn draw_capsule(&self, f: &mut [u32], r: Rect) {
        let c = self.prefs.dock;
        let radius = self.prefs.style.radius as usize;
        let tint = self.bar.tint;
        let simple =
            safe_mode() || self.prefs.appearance.contrast || self.prefs.preset == Preset::Economy;
        if !simple && self.shadows() && c.shadow != 0 {
            soft_shadow(f, self.width, self.height, r.x, r.y, r.w, r.h);
        }
        let (level, bend, light, alpha) = match c.finish {
            1 => (0, 0, 0, 255),
            2 => (2, 0, 0, 176),
            3 => (3, 2, 2, 135),
            4 => (
                c.blur,
                c.bend,
                c.liquid,
                (u16::from(c.opacity) * 255 / 10) as u8,
            ),
            _ => {
                let a = self.prefs.appearance.refraction;
                let g = self.prefs.style.glass;
                (
                    g,
                    a,
                    a,
                    if g == 0 {
                        255
                    } else {
                        215 - g * 13 + self.prefs.details.opacity * 10
                    },
                )
            }
        };
        let quality = if self.bar.pending {
            self.bar.quality
        } else {
            0
        };
        if simple || c.finish == 1 || c.finish == 0 && level == 0 || quality >= 2 {
            if c.border != 0 || self.prefs.appearance.contrast {
                voryael_ui::paint::panel(f, self.width, r, radius, self.colors.line, tint);
            } else {
                voryael_ui::paint::rounded(f, self.width, r, radius, tint);
            }
            return;
        }
        let full = quality == 0;
        self.bar.cache.borrow_mut().filtered(
            f,
            self.width,
            r,
            radius,
            tint,
            level,
            0,
            full,
            if full { bend } else { 0 },
            Some(Optics {
                alpha,
                intensity: if full { light } else { 0 },
                reflection: c.reflection != 0,
                rim: c.border != 0,
            }),
        );
    }
    // Resample high-resolution coverage, rather than enlarging the 32px
    // launcher bitmap. Endpoints are precomputed so the inner loop is integer.
    fn dock_icon(&self, f: &mut [u32], r: Rect, id: usize) {
        if r.w < 3 {
            return;
        }
        if self.prefs.dock.material_icons == 0
            || self.prefs.details.icons == 2 && id < 7 && !self.icons.is_empty()
            || safe_mode()
        {
            self.app_icon(f, self.width, self.height, r.x, r.y, r.w, id);
            return;
        }
        let Some(area) = r.intersection(Rect::new(0, 0, self.width, self.height)) else {
            return;
        };
        let tint = if self.prefs.details.icons == 1 {
            self.accent
        } else {
            start_menu::APPS[id].1
        };
        let top = blend(tint, 0xffffff, 40);
        let bottom = blend(
            tint,
            self.colors.bg,
            if self.colors.light { 24 } else { 45 },
        );
        let ink = if ((tint >> 16 & 255) * 3 + (tint >> 8 & 255) * 6 + (tint & 255)) > 1230 {
            0x161628
        } else {
            0xffffff
        };
        let mut icons = self.bar.icons.borrow_mut();
        let icon = &mut icons[id];
        let key = (r.w, top, bottom);
        let len = r.w * r.h;
        if icon
            .rgba
            .try_reserve_exact(len.saturating_sub(icon.rgba.len()))
            .is_err()
        {
            self.app_icon(f, self.width, self.height, r.x, r.y, r.w, id);
            return;
        }
        if icon.key != Some(key) {
            icon.rgba.resize(len, 0);
            let scale = |offset: usize| (offset * 95 * 256 / (r.w - 1)).min(95 * 256 - 1);
            let mask = &MARKS[id * 9216..][..9216];
            let corner = r.w * 3 / 10;
            for y in r.y..r.bottom() {
                let sy = scale((y - r.y) as usize);
                let base = blend(top, bottom, (sy / 96) as u8);
                for x in r.x..r.right() {
                    let sx = scale((x - r.x) as usize);
                    let i = (sy >> 8) * 96 + (sx >> 8);
                    let lerp = |a: usize, b: usize, t: usize| a * (256 - (t & 255)) + b * (t & 255);
                    let sample = |j| lerp(mask[j] as usize, mask[j + 1] as usize, sx);
                    let opacity = (lerp(sample(i), sample(i + 96), sy) >> 16) as u8;
                    icon.rgba[(y - r.y) as usize * r.w + (x - r.x) as usize] =
                        blend(base, ink, opacity) | (coverage(r, corner, x, y) as u32) << 24;
                }
            }
            icon.key = Some(key);
        }
        for y in area.y..area.bottom() {
            let begin = y as usize * self.width + area.x as usize;
            let src = (y - r.y) as usize * r.w + (area.x - r.x) as usize;
            for (dst, &color) in f[begin..begin + area.w].iter_mut().zip(&icon.rgba[src..]) {
                *dst = blend(*dst, color & 0xffffff, (color >> 24) as u8);
            }
        }
    }
    fn draw_item(&self, f: &mut [u32], id: usize) {
        let b = &self.bar;
        let p = b.layout;
        let cell = p.apps[id];
        let size = cell.w.saturating_sub(p.start.w.saturating_sub(p.size));
        if size < 3 {
            return;
        }
        let g = b.groups[id];
        let lift = 2;
        let mut r = Rect::new(
            cell.x + ((cell.w - size) / 2) as i32,
            cell.y + ((cell.h - size) / 2) as i32,
            size,
            size,
        );
        match p.edge {
            0 => r.y -= lift,
            1 => r.y += lift,
            2 => r.x += lift,
            _ => r.x -= lift,
        }
        if b.keyboard == Some(id as u8) {
            voryael_ui::paint::rounded(
                f,
                self.width,
                Rect::new(r.x - 3, r.y - 3, size + 6, size + 6),
                size / 3,
                self.colors.fg,
            );
        }
        self.dock_icon(f, r, id);
        let focus = b.focus[id].value();
        let run = b.running[id].value() as usize;
        if run > 0 {
            let len = match self.prefs.dock.indicator {
                1 => 5,
                2 => 24,
                _ => 8 + focus as usize * 12 / 255,
            };
            let n = if g.windows.count_ones() > 1 { 2 } else { 1 };
            let len = (len * run / 255).max(2).min(size / n);
            let len = if n > 1 { len.min(9) } else { len };
            let width = len * n + 4 * (n - 1);
            let inactive = if g.windows != 0 && g.minimized == g.windows {
                blend(self.colors.muted, self.colors.panel, 94)
            } else {
                self.colors.muted
            };
            let color = blend(inactive, self.accent, focus);
            let strong = self.prefs.dock.indicator == 2;
            let h = if strong { 5 } else { 3 };
            for j in 0..n {
                let off = (j * (len + 4)) as i32 - width as i32 / 2;
                let (mut x, mut y, w, h) = if p.edge < 2 {
                    (
                        r.x + size as i32 / 2 + off,
                        if p.edge == 0 {
                            cell.bottom() - 5
                        } else {
                            cell.y + 1
                        },
                        len,
                        h,
                    )
                } else {
                    (
                        if p.edge == 3 {
                            cell.right() - 5
                        } else {
                            cell.x + 1
                        },
                        r.y + size as i32 / 2 + off,
                        h,
                        len,
                    )
                };
                match p.edge {
                    0 => y += b.rise[id],
                    1 => y -= b.rise[id],
                    2 => x -= b.rise[id],
                    _ => x += b.rise[id],
                }
                rounded_rect(
                    f,
                    self.width,
                    self.height,
                    x - 1,
                    y - 1,
                    w + 2,
                    h + 2,
                    3,
                    self.colors.bg,
                );
                rounded_rect(f, self.width, self.height, x, y, w, h, 2, color);
            }
        }
        if g.badges != 0 && size >= 20 {
            let bx = if p.edge == 3 { r.x + 3 } else { r.right() - 3 };
            let by = if p.edge == 1 { r.bottom() - 3 } else { r.y + 3 };
            rounded_rect(
                f,
                self.width,
                self.height,
                bx - 10,
                by - 10,
                20,
                20,
                10,
                self.colors.bg,
            );
            rounded_rect(
                f,
                self.width,
                self.height,
                bx - 9,
                by - 9,
                18,
                18,
                9,
                self.accent,
            );
            let digits = b"012345678";
            let n = g.badges as usize;
            draw_text_centered(
                f,
                self.width,
                self.height,
                bx,
                by - 10,
                core::str::from_utf8(&digits[n..=n]).unwrap(),
                self.colors.bg,
            );
        }
    }
    pub(in crate::wm) fn draw_taskbar(&self, f: &mut [u32], mx: i32, my: i32) {
        let b = &self.bar;
        let layout = b.layout;
        if layout.panel.w == 0 {
            return;
        }
        self.draw_capsule(f, layout.panel);
        if let Some(r) = self.switcher() {
            self.glass(f, r, 18, self.colors.panel);
            for n in 0..=self.empty {
                let rect = self.space_button(r, n);
                let label = if n == self.empty {
                    "+"
                } else {
                    &"12345678"[n..=n]
                };
                draw_button(
                    f,
                    self.width,
                    self.height,
                    &rect,
                    label,
                    n == self.space,
                    rect.contains(mx, my),
                    self.colors,
                );
            }
        }
        let start = layout.start;
        let size = (layout.size + 4).min(start.w);
        let gap = ((start.w - size) / 2) as i32;
        let (x, y) = (start.x + gap, start.y + gap);
        if self.colors.light || self.start_light.value() != 0 {
            let tile = if self.colors.light {
                0x30274b
            } else {
                blend(b.tint, self.colors.hover, self.start_light.value())
            };
            rounded_rect(f, self.width, self.height, x, y, size, size, size / 3, tile);
        }
        logo::draw(f, self.width, self.height, x, y, size);
        let dragging = b.press.filter(|p| p.drag).map(|p| p.id);
        for &id in b.display.ids() {
            if Some(id) != dragging {
                self.draw_item(f, id as usize);
            }
        }
        if let Some(id) = dragging {
            self.draw_item(f, id as usize);
        }
        if layout.tray.w != 0 {
            self.draw_tray(f, layout.tray);
        }
        if let Some(menu) = b.popup.or(b.dismissing) {
            let r = b.popup_position().unwrap();
            self.fade_overlay(f, r, b.popup_fade.value(), |f| {
                self.glass(f, r, 15, self.colors.bg);
                for (i, command) in self.commands(menu.id).enumerate() {
                    let y = r.y + 6 + i as i32 * ROW;
                    let selected = i == menu.row;
                    if selected {
                        rounded_rect(
                            f,
                            self.width,
                            self.height,
                            r.x + 6,
                            y,
                            r.w - 12,
                            28,
                            8,
                            self.colors.selected,
                        );
                    }
                    let window;
                    let label = match command {
                        Command::Activate => match b.groups[menu.id as usize] {
                            g if g.windows == 0 => "Open",
                            g if g.windows.count_ones() > 1 => "Cycle windows",
                            g if g.active => "Minimize active",
                            _ => "Activate",
                        },
                        Command::New => "New Explorer window",
                        Command::Window(slot) => {
                            let w = self.windows[slot].unwrap();
                            window = alloc::format!(
                                "#{}   /   Space {}{}",
                                slot + 1,
                                self.space_label(w.space),
                                if w.minimized { "   Hidden" } else { "" }
                            );
                            &window
                        }
                        Command::Toggle(i) => {
                            if self.windows[i].unwrap().minimized {
                                "Restore"
                            } else {
                                "Minimize"
                            }
                        }
                        Command::Close(_) => "Close window",
                        Command::CloseAll => "Close all windows",
                        Command::Pin => {
                            if self.prefs.dock.pins.ids().contains(&menu.id) {
                                "Unpin from dock"
                            } else {
                                "Pin to dock"
                            }
                        }
                        Command::Settings => "Dock settings",
                    };
                    draw_text(
                        f,
                        self.width,
                        self.height,
                        r.x + 16,
                        y + 4,
                        r.right() - 10,
                        label,
                        if selected {
                            self.accent
                        } else {
                            self.colors.fg
                        },
                    );
                }
            });
        } else if b.preview.value() > 0 {
            if let Some(id) = b.hover.or(b.leaving) {
                self.fade_overlay(f, b.hint, b.preview.value(), |f| self.draw_hint(f, id));
            }
        } else if !start_menu::is_open() && !self.modal_surface() && b.press.is_none() {
            let label = if start.contains(mx, my) {
                Some(("Launchpad", start))
            } else if layout.tray.contains(mx, my) {
                Some((
                    if mx < layout.tray.right() - 108 {
                        "Controls"
                    } else {
                        "Calendar"
                    },
                    layout.tray,
                ))
            } else {
                None
            };
            if let Some((label, r)) = label {
                let cx = r.x + r.w as i32 / 2;
                let y = if layout.edge == 0 {
                    layout.panel.y - 34
                } else {
                    layout.panel.bottom() + 6
                };
                if layout.edge < 2 {
                    rounded_rect(
                        f,
                        self.width,
                        self.height,
                        cx - 56,
                        y,
                        112,
                        28,
                        10,
                        self.colors.panel,
                    );
                    draw_text_centered(
                        f,
                        self.width,
                        self.height,
                        cx,
                        y + 4,
                        label,
                        self.colors.fg,
                    );
                }
            }
        }
    }
    /// Blend the complete overlay (including text and live client output).
    /// Scratch holds only the pre-overlay background and is scrubbed on use.
    fn fade_overlay(&self, f: &mut [u32], r: Rect, alpha: u8, draw: impl FnOnce(&mut [u32])) {
        if alpha == 0 {
            return;
        }
        if alpha == 255 {
            return draw(f);
        }
        let Some(r) = r.intersection(Rect::new(0, 0, self.width, self.height)) else {
            return;
        };
        let mut saved = self.bar.fade_scratch.borrow_mut();
        if r.w * r.h > 110_000 || saved.try_reserve_exact(r.w * r.h).is_err() {
            return draw(f);
        }
        let range = |y: i32| {
            let i = self.width * y as usize + r.x as usize;
            i..i + r.w
        };
        for y in r.y..r.bottom() {
            saved.extend_from_slice(&f[range(y)]);
        }
        draw(f);
        for (src, y) in saved.chunks_exact(r.w).zip(r.y..r.bottom()) {
            for (&bg, dst) in src.iter().zip(&mut f[range(y)]) {
                *dst = blend(bg, *dst, alpha);
            }
        }
        saved.fill(0);
        saved.clear();
    }
    fn draw_tray(&self, f: &mut [u32], r: Rect) {
        let (w, h) = (self.width, self.height);
        let mut time = TextBuffer::new();
        if let Some(t) = self.clock {
            time.push_time(t.hour, t.minute)
        } else {
            time.push_str("--:--")
        }
        if self.bar.layout.edge >= 2 {
            let cx = r.x + r.w as i32 / 2;
            fill(f, w, h, r.x + 12, r.y, r.w - 24, 1, self.colors.line);
            let time = time.as_str();
            let short = ui_art::text_width(time) > r.w as i32 - 4;
            draw_text_centered(
                f,
                w,
                h,
                cx,
                r.y + if short { 2 } else { 12 },
                if short { &time[..5] } else { time },
                self.colors.fg,
            );
            if short && time.len() > 5 {
                draw_text_centered(f, w, h, cx, r.y + 20, &time[6..], self.colors.muted);
            }
            draw_text_centered(
                f,
                w,
                h,
                cx,
                r.y + 40,
                if net::our_ip()==[0;4] { "---" } else if net::wireless() {"WLAN"} else {"LAN"},
                self.colors.muted,
            );
            return;
        }
        let cy = r.y + r.h as i32 / 2;
        fill(f, w, h, r.x, cy - 14, 1, 28, self.colors.line);
        let color = if net::our_ip()!=[0;4] {
            self.colors.good
        } else {
            self.colors.muted
        };
        for (i, n) in [5, 8, 11, 14].into_iter().enumerate() {
            fill(
                f,
                w,
                h,
                r.x + 12 + i as i32 * 4,
                cy + 6 - n,
                3,
                n as usize,
                color,
            );
        }
        draw_text_centered(f, w, h, r.x + 80, cy - 21, time.as_str(), self.colors.fg);
        if let Some(t) = self.clock {
            draw_text_centered(f, w, h, r.x + 80, cy + 1, TextBuffer::date(t).as_str(), self.colors.muted);
        }
    }
    fn thumbnail(&self, id: u8) -> bool {
        #[cfg(feature = "native-run")]
        if id == 5
            && native_browser::bundled()
            && self
                .find(WindowKind::Browser)
                .and_then(|i| self.windows[i])
                .is_some_and(|w| self.visible(w))
        {
            return self.prefs.dock.previews != 0
                && !safe_mode()
                && self.prefs.preset != Preset::Economy;
        }
        let _ = id;
        false
    }
    pub(super) fn update_hint(&mut self) {
        let b = &self.bar;
        self.bar.hint = if let Some(id) = b.hover.or(b.leaving) {
            let n = if self.prefs.dock.previews != 0 {
                b.groups[id as usize].windows.count_ones() as usize
            } else {
                0
            };
            let mut r = self.popup_rect(
                id,
                if n == 0 {
                    ui_art::text_width(name(id)) as usize + 28
                } else {
                    236
                },
                if self.thumbnail(id) { 148 } else { 34 + n * 36 },
            );
            r.y += (255 - b.preview.value() as i32) * 4 / 255;
            r
        } else {
            ZERO
        };
    }
    pub(super) fn preview_target(&self, id: u8, _x: i32, y: i32) -> Option<usize> {
        let r = self.bar.hint;
        let n = if self.thumbnail(id) {
            0
        } else {
            (y - r.y - 30).div_euclid(36) as usize
        };
        (0..MAX_WINDOWS)
            .filter(|&i| self.bar.groups[id as usize].windows & (1 << i) != 0)
            .nth(n)
    }
    fn draw_hint(&self, f: &mut [u32], id: u8) {
        let r = self.bar.hint;
        self.glass(f, r, 12, self.colors.panel);
        draw_text_centered(
            f,
            self.width,
            self.height,
            r.x + r.w as i32 / 2,
            r.y + 6,
            name(id),
            self.colors.fg,
        );
        if self.prefs.dock.previews == 0 {
            return;
        }
        #[cfg(feature = "native-run")]
        if self.thumbnail(id) {
            // Read only the live committed browser surface. Never save a
            // thumbnail or crop the screen through another client's window.
            native_browser::draw(f, self.width, Rect::new(r.x + 8, r.y + 30, 220, 108));
            return;
        }
        let mut y = r.y + 30;
        for i in 0..MAX_WINDOWS {
            if self.bar.groups[id as usize].windows & (1 << i) == 0 {
                continue;
            }
            let Some(w) = self.windows[i] else { continue };
            let color = if w.minimized {
                self.colors.muted
            } else {
                self.accent
            };
            rounded_rect(
                f,
                self.width,
                self.height,
                r.x + 10,
                y,
                44,
                28,
                5,
                self.colors.well,
            );
            rounded_rect(
                f,
                self.width,
                self.height,
                r.x + 11 + w.x.max(0) * 40 / self.width as i32,
                y + 1 + w.y.max(0) * 24 / self.height as i32,
                (w.w * 40 / self.width).max(2),
                (w.h * 24 / self.height).max(2),
                3,
                color,
            );
            let label = alloc::format!(
                "#{}   Space {}  {}",
                i + 1,
                self.space_label(w.space),
                if w.minimized {
                    "Hidden"
                } else if self.top_visible() == Some(i) {
                    "Active"
                } else {
                    "Open"
                }
            );
            draw_text(
                f,
                self.width,
                self.height,
                r.x + 62,
                y + 4,
                r.right() - 6,
                &label,
                self.colors.fg,
            );
            y += 36;
        }
    }
}
