//! Page navigation and live information for the compositor's Settings window.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    System,
    Display,
    Appearance,
    Storage,
    Devices,
    Input,
    Network,
    About,
    #[cfg(feature="installed-system")]
    Updater,
}

pub(super) const PAGES: &[(Page, &str)] = &[
    (Page::System, "System"),
    (Page::Display, "Display"),
    (Page::Appearance, "Style"),
    (Page::Storage, "Storage"),
    (Page::Devices, "Devices"),
    (Page::Input, "Input"),
    (Page::Network, "Network"),
    (Page::About, "About"),
    #[cfg(feature="installed-system")]
    (Page::Updater, "Updater"),
];

impl Page {
    pub(super) fn adjacent(self, back: bool) -> Self {
        let i = PAGES
            .iter()
            .position(|(page, _)| *page == self)
            .unwrap_or(0);
        let step = if back { PAGES.len() - 1 } else { 1 };
        PAGES[(i + step) % PAGES.len()].0
    }
}

fn tab(window: &Window, i: usize) -> Rect {
    let y = window.y + TITLEBAR_H as i32 + 14;
    if window.w >= 560 {
        Rect::new(window.x + 10, y + i as i32 * 34, 112, 28)
    } else {
        let width = (window.w - 20) / 4;
        Rect::new(
            window.x + 10 + (i % 4 * width) as i32,
            y + (i / 4 * 34) as i32,
            width - 4,
            28,
        )
    }
}

pub(super) fn content(window: &Window) -> Window {
    if window.w >= 560 {
        Window {
            x: window.x + 128,
            w: window.w - 128,
            ..*window
        }
    } else {
        Window {
            y: window.y + (PAGES.len().div_ceil(4) * 34 + 4) as i32,
            ..*window
        }
    }
}

pub(super) fn page_at(window: &Window, x: i32, y: i32) -> Option<Page> {
    PAGES
        .iter()
        .enumerate()
        .find(|(i, _)| tab(window, *i).contains(x, y))
        .map(|(_, p)| p.0)
}

// Leave room for whichever extends farther: the last navigation tab or the
// selected page (including the status line below System and Appearance).
pub(super) fn content_height(window: &Window, page: Page) -> usize {
    let page_height = match page {
        Page::System => 270,
        Page::Appearance => 418,
        Page::Display => DISPLAY_CARD_H,
        Page::Storage => 162,
        Page::Devices => 238,
        Page::About => 180,
        Page::Input => 116,
        Page::Network => 264,
        #[cfg(feature="installed-system")]
        Page::Updater => 308,
    };
    let body_top = window.y + TITLEBAR_H as i32;
    let tabs_bottom = tab(window, PAGES.len() - 1).y + 28;
    let page_bottom = content(window).y + TITLEBAR_H as i32 + 14 + page_height as i32;
    (tabs_bottom.max(page_bottom) - body_top) as usize + 12
}

pub(super) fn interval_button(window: &Window) -> Rect {
    Rect::new(window.x + 30, window.y + TITLEBAR_H as i32 + 172, 230, 28)
}

pub(super) fn copy_button(window: &Window) -> Rect {
    Rect::new(window.x + 30, window.y + TITLEBAR_H as i32 + 148, 220, 28)
}

pub(super) fn ble_button(window: &Window) -> Rect {
    Rect::new(window.x + 30, window.y + TITLEBAR_H as i32 + 200, 202, 28)
}

#[cfg(feature = "installed-system")]
pub(super) fn update_button(w: &Window, i: usize) -> Rect {
    let width = (w.w - 66) / 2;
    let x = w.x + 30 + (i % 2 * (width + 6)) as i32;
    let y = w.y + TITLEBAR_H as i32 + 148 + (i / 2 * 34) as i32;
    Rect::new(x, y, width, 28)
}

#[cfg(feature = "installed-system")]
pub(super) fn update_actions() -> &'static [(&'static str, &'static str)] {
    if crate::updater::in_trial() {
        &[("Verify release", "release"), ("Approve boot", "approve"), ("Cancel trial", "reject")]
    } else {
        &[
            ("Profile bundle", "check"), ("USB bundle", "usb"),
            ("Apply staged set", "commit"), ("Cancel", "cancel"),
            ("Login checks", "auto"), ("Downloads bundle", "downloads"),
            ("Repository (HTTPS)", "repository"),
        ]
    }
}

impl Wm {
    pub(super) fn restore_defaults(&mut self) {
        self.confirm_defaults = false;
        self.prefs.accent = prefs::Prefs::DEFAULT.accent;
        self.prefs.wallpaper = prefs::Prefs::DEFAULT.wallpaper;
        self.prefs.reduced_motion = prefs::Prefs::DEFAULT.reduced_motion;
        self.prefs.preset = prefs::Prefs::DEFAULT.preset;
        self.accent = ACCENTS[self.prefs.accent as usize];
        fill_wallpaper(&mut self.wallpaper, self.width, self.height, self.prefs.wallpaper);
        self.save_preferences();
        invalidate();
    }
    pub(super) fn cycle_interval(&mut self) {
        self.prefs.sample_seconds = match self.prefs.sample_seconds {
            1 => 2,
            2 => 5,
            _ => 1,
        };
        self.save_preferences();
        invalidate();
    }

    pub(super) fn change_motion(&mut self, index: usize) {
        if index == 0 { self.prefs.preset = self.prefs.preset.next(); }
        else { self.prefs.reduced_motion = !self.prefs.reduced_motion; }
        self.save_preferences();
        invalidate();
    }

    pub(super) fn draw_motion_buttons(&self, frame: &mut [u32], rects: [Rect; 2], mx: i32, my: i32) {
        let height = frame.len() / self.width;
        let labels = [self.prefs.preset.label(),
            if self.prefs.reduced_motion { "Motion: reduced" } else { "Motion: standard" }];
        for (r, label) in rects.iter().zip(labels) {
            draw_button(frame,self.width,height,r,label,false,r.contains(mx,my),self.accent);
        }
    }
    pub(super) fn draw_settings(&self, f: &mut [u32], window: &Window, mx: i32, my: i32) {
        let height = f.len() / self.width;
        for (i, (page, name)) in PAGES.iter().enumerate() {
            let r = tab(window, i);
            draw_button(
                f,
                self.width,
                height,
                &r,
                name,
                *page == self.settings_page,
                r.contains(mx, my),
                self.accent,
            );
        }
        let w = content(window);
        let x = w.x + 16;
        let width = w.w - 32;
        let y = w.y + TITLEBAR_H as i32 + 14;
        let left = x + 14;
        let right = x + width as i32 - 14;
        match self.settings_page {
            #[cfg(feature = "installed-system")]
            Page::Updater => {
                self.card(f, x, y, width, 308, "Voryael Updater");
                let (state, notes) = crate::updater::summary();
                let mode = if crate::updater::in_trial() { "System boot review" } else { "Signed package sets" };
                draw_text(f, self.width, height, left, y + 40, right, &crate::updater::version(), FG);
                draw_text(f, self.width, height, left, y + 64, right, &state, FG);
                draw_text(f, self.width, height, left, y + 88, right, &notes, MUTED);
                draw_text(f, self.width, height, left, y + 112, right, mode, MUTED);
                for (i, (label, _)) in update_actions().iter().enumerate() {
                    let r = update_button(&w, i);
                    draw_button(f, self.width, height, &r, label, false, r.contains(mx,my), self.accent);
                }
            }
            Page::Appearance => self.draw_appearance(f, &w, mx, my),
            Page::Display => self.draw_display(f, &w, mx, my),
            Page::Input => self.draw_input(f, &w),
            Page::About => {
                self.card(f, x, y, width, 180, "About Voryael");
                draw_text(
                    f,
                    self.width,
                    height,
                    left,
                    y + 42,
                    right,
                    env!("VORYAEL_RELEASE_ASCII"),
                    FG,
                );
                self.monitor_row(f, left, y + 72, right, "Kernel", env!("CARGO_PKG_VERSION"));
                self.monitor_row(f, left, y + 102, right, "License", "MIT");
                let r = copy_button(&w);
                let label = if self.copied_until != 0 { "Copied" } else { "Copy system information" };
                draw_button(f, self.width, height, &r, label, false, r.contains(mx, my), self.accent);
            }
            Page::System => {
                self.card(f, x, y, width, 244, "System");
                self.monitor_row(f, left, y + 42, right, "Architecture", "x86_64");
                let mut mem = TextBuffer::new();
                mem.push_dec(limine::memory_summary().1 >> 20);
                mem.push_str(" MiB usable at boot");
                self.monitor_row(f, left, y + 68, right, "Memory map", mem.as_str());
                let mut uptime = TextBuffer::new();
                uptime.push_dec(timer::ticks() / 100);
                uptime.push_str(" seconds");
                self.monitor_row(f, left, y + 94, right, "Uptime", uptime.as_str());
                self.monitor_row(
                    f,
                    left,
                    y + 120,
                    right,
                    "Boot",
                    if limine::is_active() { "Limine" } else { "PVH" },
                );
                let r = interval_button(&w);
                let mut cadence = TextBuffer::new();
                cadence.push_str("Monitor interval: ");
                cadence.push_dec(self.prefs.sample_seconds as u64);
                cadence.push_str(" s");
                draw_button(
                    f,
                    self.width,
                    height,
                    &r,
                    cadence.as_str(),
                    false,
                    r.contains(mx, my),
                    self.accent,
                );
                let cpu = core::arch::x86_64::__cpuid(0);
                let mut vendor = [0; 12];
                vendor[..4].copy_from_slice(&cpu.ebx.to_le_bytes());
                vendor[4..8].copy_from_slice(&cpu.edx.to_le_bytes());
                vendor[8..].copy_from_slice(&cpu.ecx.to_le_bytes());
                self.monitor_row(
                    f,
                    left,
                    y + 202,
                    right,
                    "CPU vendor",
                    core::str::from_utf8(&vendor).unwrap_or("Unknown"),
                );
            }
            Page::Storage => {
                self.card(f, x, y, width, 162, "Storage");
                self.monitor_row(
                    f,
                    left,
                    y + 42,
                    right,
                    if crate::block::selected_nvme() {"Selected NVMe namespace"} else {"ATA primary"},
                    if crate::block::present() {
                        "Detected"
                    } else {
                        "Not detected"
                    },
                );
                let storage = crate::fs::volume(|fs| {
                    let sb = fs.superblock();
                    Ok((
                        sb.total_blocks * sb.block_size,
                        sb.free_blocks * sb.block_size,
                    ))
                });
                if let Ok((total, free)) = storage {
                    for (i, (label, bytes)) in
                        [("Volume", total), ("Used", total - free), ("Free", free)]
                            .iter()
                            .enumerate()
                    {
                        let mut value = TextBuffer::new();
                        value.push_dec((*bytes / 1024) as u64);
                        value.push_str(" KiB");
                        self.monitor_row(
                            f,
                            left,
                            y + 68 + i as i32 * 26,
                            right,
                            label,
                            value.as_str(),
                        );
                    }
                } else {
                    self.monitor_row(f, left, y + 68, right, "Voryael FS", "Not mounted");
                }
            }
            Page::Devices => {
                self.card(f, x, y, width, 238, "Devices");
                self.monitor_row(f, left, y + 42, right, "Display", display::backend_name());
                self.monitor_row(f, left, y + 68, right, "Pointer", mouse::source());
                self.monitor_row(f, left, y + 94, right, "GPU counters", "Unavailable");
                let (state, reports, can_scan) = crate::xhci::bluetooth::status();
                self.monitor_row(f, left, y + 120, right, "Bluetooth", state);
                let mut count = TextBuffer::new();
                count.push_dec(reports.into());
                self.monitor_row(f, left, y + 146, right, "LE reports", count.as_str());
                if can_scan {
                    let r = ble_button(&w);
                    draw_button(f, self.width, height, &r, "Passive scan (5 s)", false, r.contains(mx,my), self.accent);
                }
            }
            Page::Network => {
                self.card(f, x, y, width, 264, "Network & Internet");
                let wifi = crate::wifi::snapshot();
                self.monitor_row(f, left, y + 172, right, "Wi-Fi PCI", wifi.adapter);
                self.monitor_row(f, left, y + 198, right, "AX211 files", wifi.ax211_files);
                self.monitor_row(f, left, y + 224, right, "Radio", "No active Wi-Fi driver");
                let mac = e1000::mac();
                if mac == [0; 6] {
                    self.monitor_row(f, left, y + 42, right, "Interface", "No e1000 detected");
                } else {
                    self.monitor_row(
                        f,
                        left,
                        y + 42,
                        right,
                        "e1000 link",
                        if e1000::link_up() { "Up" } else { "Down" },
                    );
                    for (offset, label, address) in [
                        (68, "IPv4", Some(crate::net::our_ip())),
                        (120, "Gateway", Some(crate::net::gateway())),
                        (146, "DNS", crate::net::primary_dns()),
                    ] {
                        let mut ip = TextBuffer::new();
                        if let Some(address) = address.filter(|ip| *ip != [0; 4]) {
                            for (i, octet) in address.iter().enumerate() {
                                if i != 0 { ip.push(b'.'); }
                                ip.push_dec(u64::from(*octet));
                            }
                        } else {
                            ip.push_str("Not configured");
                        }
                        self.monitor_row(f, left, y + offset, right, label, ip.as_str());
                    }
                    let mut addr = TextBuffer::new();
                    for (i, byte) in mac.iter().enumerate() {
                        if i != 0 {
                            addr.push(b':');
                        }
                        let hex = b"0123456789abcdef";
                        addr.push(hex[(byte >> 4) as usize]);
                        addr.push(hex[(byte & 15) as usize]);
                    }
                    self.monitor_row(f, left, y + 94, right, "MAC", addr.as_str());
                }
            }
        }
        if matches!(self.settings_page, Page::System | Page::Appearance) {
            let status =
                core::str::from_utf8(&self.display_status[..self.display_status_len]).unwrap_or("");
            draw_text(f, self.width, height, left, y + 250, right, status, MUTED);
        }
    }
}
