use super::*;

pub(super) fn backend_label() -> &'static str {
    if display::gpu::blitting() {
        "CPU scene  /  VirGL blit"
    } else if display::gpu::active() {
        "CPU composition  /  VirtIO scanout"
    } else {
        "CPU composition  /  framebuffer"
    }
}
impl Wm {
    /// Bounds, reveal band and remaining work area for the optional second panel.
    pub(super) fn status_layout(&self) -> Option<(Rect, Rect, Rect)> {
        let p = self.prefs.shell;
        let mut edge = p.edge.checked_sub(1)?;
        if self.prefs.placement.dock && edge == self.prefs.details.edge {
            edge ^= 1;
        }
        let mut area = self.panel_layout().work;
        let vertical = edge >= 2;
        let span = if vertical { area } else { area.intersection(self.shell_output())? };
        let far = matches!(edge, 0 | 3);
        let (length, cross) = if vertical {
            (area.h, area.w)
        } else {
            (span.w, area.h)
        };
        let t = p.thickness as usize;
        let inset = if p.attached { 0 } else { 8 };
        let reserve = t + inset * 2;
        if cross < reserve + if vertical { 340 } else { 240 } || length < 240 {
            return None;
        }
        let len = if p.attached {
            length
        } else {
            (length - 16).min(if vertical { 360 } else { 540 })
        };
        let axis = |u: usize, v: usize, a, b| {
            if vertical {
                Rect::new(area.x + v as i32, area.y + u as i32, b, a)
            } else {
                Rect::new(span.x + u as i32, area.y + v as i32, a, b)
            }
        };
        let bounds = axis(
            (length - len) / 2,
            if far { cross - t - inset } else { inset },
            len,
            t,
        );
        let trigger = axis(0, if far { cross - reserve } else { 0 }, length, reserve);
        if p.hide == 0 {
            if vertical {
                area.w -= reserve;
                if !far {
                    area.x += reserve as i32;
                }
            } else {
                area.h -= reserve;
                if !far {
                    area.y += reserve as i32;
                }
            }
        }
        Some((bounds, trigger, area))
    }
    pub(super) fn status_visible(&self) -> Option<Rect> {
        let (r, trigger, _) = self.status_layout()?;
        let (x, y) = mouse::position();
        let hide = self.prefs.shell.hide;
        if self.fullscreen.is_some() {
            return None;
        }
        if hide != 0
            && self.editor.is_none()
            && !trigger.contains(x, y)
            && (hide == 1
                || self
                    .windows
                    .iter()
                    .flatten()
                    .any(|w| self.visible(*w) && w.bounds().intersection(r).is_some()))
        {
            return None;
        }
        Some(r)
    }
    fn module(&self, r: Rect, i: usize) -> Rect {
        self.plan().filter(|(request, _)| request.view.panel == r)
            .map_or_else(|| scene::module(r, i), |(_, plan)| plan.modules[i])
    }
    pub(super) fn draw_status(&self, f: &mut [u32]) {
        let Some(r) = self.status_visible() else {
            return;
        };
        self.glass(
            f,
            r,
            if self.prefs.shell.attached {
                0
            } else {
                self.prefs.style.radius as usize
            },
            self.colors.panel,
        );
        for (i, &id) in self.prefs.shell.modules.iter().enumerate() {
            let b = self.module(r, i);
            let (name, value) = match id {
                0 => (
                    "CPU 0",
                    self.monitor
                        .latest_cpu()
                        .map_or_else(|| "--".into(), |v| alloc::format!("{v}%")),
                ),
                1 => (
                    "Heap",
                    alloc::format!("{}M", crate::allocator::used() >> 20),
                ),
                2 => (if net::wireless() {"Wi-Fi"} else {"LAN"}, if net::our_ip()!=[0;4] { "Up" } else { "Off" }.into()),
                _ => (
                    if self.prefs.shell.dnd {
                        "DND"
                    } else {
                        "Alerts"
                    },
                    alloc::format!("{}", crate::notifications::count()),
                ),
            };
            if b.h > b.w {
                let cx = b.x + b.w as i32 / 2;
                let cy = b.y + b.h as i32 / 2;
                draw_text_centered(
                    f,
                    self.width,
                    self.height,
                    cx,
                    cy - 20,
                    ["C", "M", "N", "!"][id as usize],
                    self.accent,
                );
                let value = value.trim_end_matches(['M', '%']);
                draw_text_centered(f, self.width, self.height, cx, cy, value, self.colors.fg);
            } else {
                let label = alloc::format!("{name}  {value}");
                let label = if ui_art::text_width(&label) > b.w as i32 - 6 {
                    name
                } else {
                    &label
                };
                draw_text_centered(
                    f,
                    self.width,
                    self.height,
                    b.x + b.w as i32 / 2,
                    b.y + (b.h as i32 - 20) / 2,
                    label,
                    self.colors.fg,
                );
            }
        }
    }
    pub(super) fn switcher(&self) -> Option<Rect> {
        let p = self.dock().panel;
        if p.w == 0 || self.prefs.dock.spaces==0 {
            return None;
        }
        let w = (self.empty + 1) * 32 + 12;
        if self.prefs.details.edge >= 2 {
            let y = if p.y >= w as i32 + 18 {
                p.y - w as i32 - 10
            } else if p.bottom() + 18 + w as i32 <= self.height as i32 {
                p.bottom() + 10
            } else {
                return None;
            };
            return Some(Rect::new(p.x + (p.w as i32 - 48) / 2, y, 48, w));
        }
        let screen = self.dock_output();
        let x = if p.x >= screen.x + w as i32 + 18 {
            p.x - w as i32 - 10
        } else if p.right() + 18 + w as i32 <= screen.right() {
            p.right() + 10
        } else {
            return None;
        };
        Some(Rect::new(x, p.y + (p.h as i32 - 48) / 2, w, 48))
    }
    pub(super) fn space_button(&self, r: Rect, n: usize) -> Rect {
        if self.prefs.details.edge >= 2 {
            return Rect::new(r.x + 9, r.y + 6 + n as i32 * 32, 30, 32);
        }
        Rect::new(r.x + 6 + n as i32 * 32, r.y + 8, 30, 32)
    }
    fn widget(&self, index: usize) -> (u8, Rect) {
        let s = if index == 0 {
            let style = self.prefs.style;
            voryael_ui::style::Widget {
                kind: style.widget,
                x: style.x,
                y: style.y,
                size: self.prefs.details.widget_size,
            }
        } else {
            self.prefs.placement.extra[index - 1]
        };
        let size = s.size as usize;
        let (width, height) = (224 + 48 * size, 100 + 16 * size);
        let area = self.work_on_output(s.x as i32 + (width / 2) as i32);
        (
            s.kind,
            Rect::new(
                (s.x as i32).clamp(area.x, (area.right() - width as i32).max(area.x)),
                (s.y as i32).clamp(area.y, (area.bottom() - height as i32).max(area.y)),
                width,
                height,
            ),
        )
    }
    pub(super) fn draw_widget(&self, f: &mut [u32]) {
        for index in 0..3 {
            let (kind, r) = self.widget(index);
            self.draw_module(f, kind, r);
        }
    }
    fn draw_module(&self, f: &mut [u32], kind: u8, r: Rect) {
        if kind == 0 {
            return;
        }
        self.glass(f, r, 18, self.colors.panel);
        let (title, a, b) = if kind == 1 {
            let Some(t) = rtc::local() else { return };
            ("Time & date", TextBuffer::time(t), TextBuffer::date(t))
        } else if kind == 3 {
            let Some((free, total)) = self.monitor.volume_kib else {
                draw_text(
                    f,
                    self.width,
                    self.height,
                    r.x + 18,
                    r.y + 12,
                    r.right() - 10,
                    "Storage unavailable",
                    self.colors.muted,
                );
                return;
            };
            (
                crate::fs::account_label(),
                TextBuffer::formatted(format_args!("Used   {} KiB", total.saturating_sub(free))),
                TextBuffer::formatted(format_args!("Free   {} KiB", free)),
            )
        } else if kind == 4 {
            (
                "Network",
                TextBuffer::formatted(format_args!("{}", net::label())),
                TextBuffer::formatted(format_args!("{}  {}",net::driver(),core::net::Ipv4Addr::from(net::our_ip()))),
            )
        } else if kind == 5 {
            (
                "Workspaces",
                TextBuffer::formatted(format_args!("Active   {}", self.space_label(self.space))),
                TextBuffer::formatted(format_args!("{} windows   /   {} spaces", self.order_len, self.empty)),
            )
        } else {
            let cpu = self.monitor.latest_cpu().map_or_else(
                || TextBuffer::formatted(format_args!("CPU 0   sampling")),
                |v| TextBuffer::formatted(format_args!("CPU 0   {}%", v)),
            );
            (
                if self.monitor.paused {
                    "System   /   paused"
                } else {
                    "System"
                },
                cpu,
                TextBuffer::formatted(format_args!("Heap   {} KiB", crate::allocator::used() / 1024)),
            )
        };
        for (i, line) in [title, a.as_str(), b.as_str()].iter().enumerate() {
            draw_text(
                f,
                self.width,
                self.height,
                r.x + 18,
                r.y + 12 + i as i32 * ((r.h - 22) / 3) as i32,
                r.right() - 10,
                line,
                if i == 0 { self.accent } else { self.colors.fg },
            );
        }
    }
    pub(super) fn desktop_pointer(&mut self, e: mouse::MouseEvent) -> bool {
        if self.fullscreen.is_some() || start_menu::is_open() || self.context.is_some() {
            self.widget_drag = None;
            return false;
        }
        if self.dragging.is_some() || self.resizing.is_some() {
            return false;
        }
        if self.widget_drag.is_none()
            && e.kind == mouse::EVENT_BUTTON_DOWN
            && e.button == mouse::BUTTON_LEFT
        {
            if let Some(r) = self.status_visible().filter(|r| r.contains(e.x, e.y)) {
                if let Some(i) = (0..4).find(|&i| self.module(r, i).contains(e.x, e.y)) {
                    match self.prefs.shell.modules[i] {
                        0 | 1 => self.open_window(WindowKind::Monitor),
                        2 => {
                            self.settings_page = Page::Network;
                            self.open_window(WindowKind::Settings);
                        }
                        _ => self.open_history(),
                    }
                }
                return true;
            }
        }
        if let Some((index, dx, dy)) = self.widget_drag {
            if e.kind == mouse::EVENT_MOVE {
                let (x, y) = ((e.x - dx).max(0) as u16, (e.y - dy).max(0) as u16);
                if index == 0 {
                    self.prefs.style.x = x;
                    self.prefs.style.y = y;
                } else {
                    let widget = &mut self.prefs.placement.extra[index - 1];
                    widget.x = x;
                    widget.y = y;
                }
                invalidate();
            }
            if e.kind == mouse::EVENT_BUTTON_UP {
                self.widget_drag = None;
                self.save_preferences();
            }
            return true;
        }
        if let Some(r) = self.switcher().filter(|r| r.contains(e.x, e.y)) {
            if e.kind == mouse::EVENT_BUTTON_DOWN && e.button == mouse::BUTTON_LEFT {
                if let Some(n) =
                    (0..=self.empty).find(|&n| self.space_button(r, n).contains(e.x, e.y))
                {
                    self.select_space(n, None);
                }
            }
            if e.kind == mouse::EVENT_WHEEL {
                self.switch(e.scroll < 0, false);
            }
            return true;
        }
        if e.kind == mouse::EVENT_BUTTON_DOWN
            && e.button == mouse::BUTTON_LEFT
            && !self.dock().panel.contains(e.x, e.y)
            && self.window_at(e.x, e.y).is_none()
        {
            let Some((index, kind, r)) = (0..3).rev().find_map(|index| {
                let (kind, r) = self.widget(index);
                (kind != 0 && r.contains(e.x, e.y)).then_some((index, kind, r))
            }) else {
                return false;
            };
            if kind == 5 && e.x > r.right() - 48 {
                self.overview = Some(self.top_visible().unwrap_or(MAX_WINDOWS));
                invalidate();
                return true;
            }
            self.widget_drag = Some((index, e.x - r.x, e.y - r.y));
            return true;
        }
        false
    }
}
