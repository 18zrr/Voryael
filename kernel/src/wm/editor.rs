//! Modal preview transaction. The original preferences remain available until Apply.
use super::*;
use voryael_ui::style::Style;
const PROFILES: [&str; 6] = [
    "Custom",
    "Signature",
    "Glass",
    "Tiling",
    "Minimal",
    "Performance",
];
const ITEMS: usize = 16;
const PAGES: [&str; 9] = [
    "Appearance",
    "Panel & motion",
    "Window rules",
    "Shortcuts",
    "Themes & icons",
    "Colors & effects",
    "Panels & alerts",
    "Widgets",
    "Custom colors",
];
const ROLES: [&str; 7] = [
    "Accent",
    "Background",
    "Panel",
    "Text",
    "Muted",
    "Border",
    "Inset",
];
const MODULES: [&str; 4] = ["CPU", "Heap", "Network", "Alerts"];
use crate::notifications::SOURCES;
const CLIENTS: [&str; 7] = [
    "Explorer",
    "Browser",
    "Terminal",
    "Monitor",
    "Settings",
    "About",
    "Control Center",
];
pub(super) const CHORDS: [&str; 16] = [
    "Search",
    "Control Center",
    "Overview",
    "Edit desktop",
    "Terminal",
    "Settings",
    "Explorer",
    "Browser",
    "Next space",
    "Previous space",
    "Toggle tiling",
    "Float",
    "Fullscreen",
    "Wider",
    "Narrower",
    "Center",
];
const WIDGETS: [&str; 6] = ["Off", "Clock", "System", "Storage", "Network", "Workspace"];
pub(super) struct Editor {
    pub(super) dock: bool,
    page: usize,
    windows: [Option<Window>; MAX_WINDOWS],
    pending: Option<usize>,
    status: &'static str,
    pin: usize,
    drag: Option<usize>,
    hex: [u8; 6],
    digits: usize,
    slot: usize,
    original: prefs::Prefs,
    saved_style: Style,
    cursor: usize,
    deadline: u64,
}
impl Wm {
    pub(super) fn edit(&mut self) {
        if self.editor.is_some() {
            return;
        }
        self.leave_fullscreen();
        self.dragging = None;
        self.resizing = None;
        self.widget_drag = None;
        let mut original = self.prefs;
        original.style.gap = self.tile_gap as u8;
        original.style.margin = self.margin as u8;
        if !self.tiling {
            original.style.layout = 0;
        } else if original.style.layout == 0 {
            original.style.layout = 1;
        }
        let saved_style = self.prefs.style;
        self.prefs.style = original.style;
        self.editor = Some(Editor {
            dock:false,
            page: 0,
            pending: None,
            status: "",
            pin: 0,
            drag: None,
            hex: [0; 6],
            digits: 0,
            slot: 0,
            windows: self.windows,
            saved_style,
            original,
            cursor: 0,
            deadline: timer::ticks() + 6000,
        });
        invalidate();
    }
    pub(super) fn edit_dock(&mut self,section:usize){
        self.edit();
        if let Some(editor)=&mut self.editor{editor.dock=true;editor.page=section;}
    }
    fn edit_pages(&self)->&'static [&'static str]{
        if self.editor.as_ref().is_some_and(|e|e.dock){&dock::SECTIONS}else{&PAGES}
    }
    fn editor_rect(&self) -> Rect {
        // Keep the live panel preview visible unless reserving both edges
        // would squeeze the eight rows below their minimum hit size.
        let area = self.shell_work();
        let area = if area.h >= 370 && area.w >= 540 {
            area
        } else {
            self.shell_output()
        };
        let w = area.w.saturating_sub(24).min(760);
        let h = area.h.saturating_sub(16).min(492);
        Rect::new(
            area.x + ((area.w - w) / 2) as i32,
            area.y + ((area.h - h) / 2) as i32,
            w,
            h,
        )
    }
    fn editor_rail(&self) -> usize {
        let r = self.editor_rect();
        if r.w >= 700 && r.h >= 420 {
            174
        } else {
            0
        }
    }
    fn editor_tab(&self, i: usize) -> Rect {
        let r = self.editor_rect();
        Rect::new(
            r.x + 12,
            r.y + 48 + i as i32 * 36,
            self.editor_rail().saturating_sub(20),
            32,
        )
    }
    fn editor_item(&self, i: usize) -> Rect {
        let r = self.editor_rect();
        let rail = self.editor_rail();
        let pitch = r.h.saturating_sub(90) / 8;
        let width = (r.w - rail - 24) / 2;
        Rect::new(
            r.x + 12 + rail as i32 + ((i % 2) * width) as i32,
            r.y + 48 + ((i / 2) * pitch) as i32,
            width - 5,
            pitch.saturating_sub(5),
        )
    }
    pub(super) fn draw_editor(&self, f: &mut [u32], x: i32, y: i32) {
        let Some(editor) = &self.editor else { return };
        let r = self.editor_rect();
        self.glass(f, r, 20, self.colors.bg);
        if self.editor_rail() != 0 {
            for (i, label) in self.edit_pages().iter().enumerate() {
                let t = self.editor_tab(i);
                if editor.page == i || t.contains(x, y) {
                    rounded_rect(
                        f,
                        self.width,
                        self.height,
                        t.x,
                        t.y,
                        t.w,
                        t.h,
                        8,
                        self.colors.selected,
                    );
                }
                draw_text(
                    f,
                    self.width,
                    self.height,
                    t.x + 9,
                    t.y + 6,
                    t.right() - 3,
                    label,
                    if editor.page == i {
                        self.accent
                    } else {
                        self.colors.muted
                    },
                );
            }
            fill(
                f,
                self.width,
                self.height,
                r.x + 174,
                r.y + 48,
                1,
                r.h - 96,
                self.colors.line,
            );
            if r.h >= 466 {
                for (i, color) in [
                    self.colors.well,
                    self.colors.tile,
                    self.accent,
                    self.colors.fg,
                ]
                .iter()
                .enumerate()
                {
                    rounded_rect(
                        f,
                        self.width,
                        self.height,
                        r.x + 22 + 32 * i as i32,
                        r.bottom() - 82,
                        26,
                        26,
                        13,
                        *color,
                    );
                }
            }
        }
        draw_text(
            f,
            self.width,
            self.height,
            r.x + 18,
            r.y + 14,
            r.right() - 10,
            if self.editor_rail() != 0 {
                if editor.dock {"Dock"}else{"Desktop style"}
            } else {
                self.edit_pages()[editor.page]
            },
            self.colors.fg,
        );
        for (i, label) in ["<  PgUp", "PgDn  >"].iter().enumerate() {
            let b = self.editor_nav(i);
            draw_button(
                f,
                self.width,
                self.height,
                &b,
                label,
                false,
                b.contains(x, y),
                self.colors,
            );
        }
        let s = self.prefs.style;
        let d = self.prefs.details;
        let a = self.prefs.appearance;
        let shell = self.prefs.shell;
        let mut labels = [
            alloc::format!("Profile   {}", PROFILES[s.profile as usize]),
            alloc::format!(
                "Layout   {}",
                ["Floating", "Tiling", "Hybrid"][s.layout as usize]
            ),
            alloc::format!(
                "Glass   {}",
                ["Off", "Subtle", "Balanced", "Strong"][s.glass as usize]
            ),
            alloc::format!(
                "Accent   {}",
                if s.automatic {
                    "Wallpaper"
                } else {
                    ACCENT_NAMES[self.prefs.accent as usize]
                }
            ),
            alloc::format!("Panel   {}", ["Center", "Start", "End"][s.align as usize]),
            alloc::format!("Panel inset   {}", s.inset),
            alloc::format!("Corner radius   {}", s.radius),
            alloc::format!("Widget   {}", WIDGETS[s.widget as usize]),
            alloc::format!("Column gap   {}", s.gap),
            alloc::format!("Outer margin   {}", s.margin),
            alloc::format!("Quality   {}", self.prefs.preset.label()),
            alloc::format!(
                "Motion   {}",
                if self.prefs.reduced_motion {
                    "Reduced"
                } else {
                    "Standard"
                }
            ),
            alloc::format!(
                "Overview   Super+{}",
                ["Tab", "O", "G"][s.shortcut as usize]
            ),
            "Defaults".into(),
            "Cancel".into(),
            "Apply".into(),
        ];
        if editor.dock {self.dock_labels(editor.page,&mut labels);}else {match editor.page {
            1 => {
                use alloc::format;
                let items = [
                    format!(
                        "Edge   {}",
                        ["Bottom", "Top", "Left", "Right"][d.edge as usize]
                    ),
                    format!("Thickness   {} px", d.thickness),
                    format!("Extra length   {} px", d.length * 64),
                    format!("Hide   {}", ["Never", "Auto", "Overlap"][d.hide as usize]),
                    format!("Glass opacity   +{}", d.opacity * 10),
                    format!("Widget size   {}", d.widget_size + 1),
                    format!("Window radius   {}", d.corners),
                    format!("Border   {} px", d.border),
                    format!(
                        "Stiffness   {}",
                        if d.stiffness == 0 {
                            "Auto".into()
                        } else {
                            format!("{}", d.stiffness)
                        }
                    ),
                    format!("Damping   {}", d.damping),
                    format!("Saturation   {}%", d.saturation),
                    format!("Brightness   {}%", d.brightness),
                    format!("Shadows   {}", if d.shadows { "On" } else { "Off" }),
                    format!("Widget   {}", WIDGETS[s.widget as usize]),
                ];
                labels[..14].clone_from_slice(&items);
            }
            2 => {
                for (j, client) in CLIENTS.iter().enumerate() {
                    labels[j] = alloc::format!(
                        "{}   /   {}",
                        client,
                        ["Auto", "Tile", "Float", "Pin"][d.rules[j] as usize]
                    );
                }
                labels[7] = "Reset rules".into();
                for j in 0..5 {
                    labels[j + 8] = alloc::format!(
                        "Pin {}   {}",
                        j + 1,
                        self.prefs.dock.pins.ids().get(j).and_then(|&id|start_menu::APPS.get(id as usize)).map_or("-",|a|a.0)
                    );
                }
                labels[13] = alloc::format!("Move pin {} right", editor.pin + 1);
            }
            3 => {
                for (j, label) in labels.iter_mut().enumerate() {
                    let k = d.shortcuts[j];
                    *label = alloc::format!(
                        "{}   /   {}",
                        CHORDS[j],
                        if editor.pending == Some(j) {
                            "Type key".into()
                        } else if k == 0 {
                            "-".into()
                        } else {
                            alloc::format!("Super+{}", k.to_ascii_uppercase() as char)
                        }
                    );
                }
            }
            4 => {
                for j in 0..4 {
                    labels[j * 2] = alloc::format!("Preview theme {}", j + 1);
                    labels[j * 2 + 1] = alloc::format!("Save new theme {}", j + 1);
                }
                labels[8] = "Import share.vtheme".into();
                labels[9] = "Export share.vtheme".into();
                labels[10] = alloc::format!("Delete slot   {}", editor.slot + 1);
                labels[11] = "Delete   /   press twice".into();
                labels[12] = alloc::format!(
                    "Icons   {}",
                    ["Original", "Symbolic", "Custom"][d.icons as usize]
                );
                labels[13] = "Reload desktop.vicons".into();
            }
            5 => {
                use alloc::format;
                let items = [
                    format!("Palette   {}", design::SCHEMES[a.scheme as usize]),
                    format!("Surface tint   {}", a.wash),
                    format!("Contrast   {}", if a.contrast { "High" } else { "Normal" }),
                    format!("Text   {}", ["Regular", "Compact", "Bold"][a.font as usize]),
                    format!(
                        "Finish   {}",
                        if s.glass == 0 {
                            "Solid"
                        } else if a.refraction != 0 {
                            "Liquid Glass"
                        } else if d.opacity != 0 {
                            "Custom"
                        } else {
                            "Frosted Glass"
                        }
                    ),
                    format!("Refraction   {}", a.refraction),
                    format!(
                        "Motion   {}",
                        ["Balanced", "Smooth", "Fast", "Disabled", "Custom"][a.motion as usize]
                    ),
                    format!("Duration   {} ms", a.ticks as u16 * 10),
                    format!(
                        "Easing   {}",
                        ["Ease out", "Linear", "Smooth"][a.curve as usize]
                    ),
                    format!("Lift   {}", a.intensity),
                    format!(
                        "Terminal   {}",
                        ["Theme", "Ink", "Amber", "Mint"][a.console as usize]
                    ),
                    format!("See through   {}%", a.transparency * 5),
                    format!("Icon gap   {} px", a.spacing * 2 + 6),
                    format!(
                        "Sidebar   {}",
                        if shell.sidebar { "Auto" } else { "Hidden" }
                    ),
                ];
                labels[..14].clone_from_slice(&items);
            }
            6 => {
                use alloc::format;
                labels[0] = format!(
                    "Status bar   {}",
                    ["Off", "Bottom", "Top", "Left", "Right"][shell.edge as usize]
                );
                labels[1] = format!(
                    "Style   {}",
                    if shell.attached {
                        "Attached"
                    } else {
                        "Floating"
                    }
                );
                labels[2] = format!("Height   {} px", shell.thickness);
                labels[3] = format!(
                    "Hide   {}",
                    ["Never", "Auto", "Overlap"][shell.hide as usize]
                );
                for j in 0..4 {
                    labels[j + 4] =
                        format!("Move {}   {}", j + 1, MODULES[shell.modules[j] as usize]);
                }
                labels[8] = format!("Do not disturb   {}", if shell.dnd { "On" } else { "Off" });
                labels[9] = format!(
                    "Controls   {}",
                    if shell.compact { "Compact" } else { "Expanded" }
                );
                labels[10] = format!("Source   {}", SOURCES[editor.slot]);
                labels[11] = format!(
                    "Banners   {}",
                    if shell.muted & (1 << editor.slot) == 0 {
                        "On"
                    } else {
                        "Off"
                    }
                );
                labels[12] = "Reset status bar".into();
                labels[13] = "Reset alerts".into();
            }
            7 => {
                use alloc::format;
                let p = self.prefs.placement;
                labels[0] = format!("Dock   {}", if p.dock { "On" } else { "Off" });
                labels[1] = format!("Save geometry   {}", if p.remember { "On" } else { "Off" });
                labels[2] = format!("Widget 1   {}", WIDGETS[s.widget as usize]);
                labels[3] = format!("Size   {}", d.widget_size + 1);
                for (n, w) in p.extra.iter().enumerate() {
                    labels[4 + n * 2] = format!("Widget {}   {}", n + 2, WIDGETS[w.kind as usize]);
                    labels[5 + n * 2] = format!("Size   {}", w.size + 1);
                }
                for n in 0..3 {
                    labels[8 + n * 2] = format!("Place {} left", n + 1);
                    labels[9 + n * 2] = format!("Place {} right", n + 1);
                }
            }
            8 => {
                let c = self.colors;
                let colors = [c.accent, c.bg, c.panel, c.fg, c.muted, c.line, c.well];
                for (j, role) in ROLES.iter().enumerate() {
                    let value = if editor.pending == Some(j * 2) {
                        alloc::format!(
                            "#{}|",
                            core::str::from_utf8(&editor.hex[..editor.digits]).unwrap_or("")
                        )
                    } else {
                        alloc::format!("#{:06X}", colors[j])
                    };
                    labels[j * 2] = alloc::format!("{role}   {value}");
                    labels[j * 2 + 1] = alloc::format!("Reset   {role}");
                }
            }
            _ => {}
        }
        }
        for (i, label) in labels.iter().enumerate() {
            if label.is_empty(){continue;}
            let b = self.editor_item(i);
            let selected = i == editor.cursor || editor.drag == Some(i);
            let hover = b.contains(x, y);
            if i >= 14 && (editor.dock || editor.page != 3) {
                if i == 15 {
                    rounded_rect(
                        f,
                        self.width,
                        self.height,
                        b.x,
                        b.y,
                        b.w,
                        b.h,
                        8,
                        if hover {
                            blend(self.accent, self.colors.fg, 42)
                        } else {
                            self.accent
                        },
                    );
                    draw_text_centered(
                        f,
                        self.width,
                        self.height,
                        b.x + b.w as i32 / 2,
                        b.y + (b.h as i32 - 20) / 2,
                        label,
                        self.colors.bg,
                    );
                    if selected {
                        fill(
                            f,
                            self.width,
                            self.height,
                            b.x + 12,
                            b.y + 6,
                            3,
                            b.h.saturating_sub(12),
                            self.colors.bg,
                        );
                    }
                } else {
                    draw_button(
                        f,
                        self.width,
                        self.height,
                        &b,
                        label,
                        selected,
                        hover,
                        self.colors,
                    );
                }
                continue;
            }
            if selected || hover {
                let c = self.colors.control(selected, hover);
                voryael_ui::paint::panel(f, self.width, b, 8, c.rim, c.surface);
            } else {
                fill(
                    f,
                    self.width,
                    self.height,
                    b.x + 10,
                    b.bottom(),
                    b.w - 20,
                    1,
                    self.colors.line,
                );
            }
            let (key, value) = label.split_once("   ").unwrap_or((label, ""));
            let value = value.trim_start_matches("/   ");
            if matches!(value, "On" | "Off")
                && !key.starts_with("Widget")
                && key != "Status bar"
                && key != "Glass"
            {
                voryael_ui::paint::toggle(
                    f,
                    self.width,
                    b.right() - 46,
                    b.y + (b.h as i32 - 18) / 2,
                    value == "On",
                    self.colors,
                );
                draw_text(
                    f,
                    self.width,
                    self.height,
                    b.x + 10,
                    b.y + (b.h as i32 - 20) / 2,
                    b.right() - 50,
                    key,
                    self.colors.fg,
                );
                continue;
            }
            let right = b.right() - 10;
            let vx = right - ui_art::text_width(value);
            let y = b.y + (b.h as i32 - 20) / 2;
            if vx < b.x + 18 + ui_art::text_width(key) {
                draw_text(
                    f,
                    self.width,
                    self.height,
                    b.x + 7,
                    y,
                    right,
                    label,
                    self.colors.fg,
                );
            } else {
                draw_text(
                    f,
                    self.width,
                    self.height,
                    b.x + 10,
                    y,
                    vx,
                    key,
                    self.colors.fg,
                );
                draw_text(f, self.width, self.height, vx, y, right, value, self.accent);
            }
        }
        let left = editor.deadline.saturating_sub(timer::ticks()).div_ceil(100);
        draw_text(
            f,
            self.width,
            self.height,
            r.x + 18,
            r.bottom() - 32,
            r.right() - 10,
            &alloc::format!(
                "{}  /  {}s",
                if !editor.status.is_empty() {
                    editor.status
                } else if editor.dock {
                    "Live preview   /   PgUp & PgDn: sections   /   Esc: undo"
                } else if editor.page == 3 {
                    "Enter: bind   Backspace: clear   PgDn: themes"
                } else if editor.page == 6 {
                    "Drag modules to swap or press Enter to move"
                } else if editor.page == 2 {
                    "Drag pin labels to swap their positions"
                } else if editor.page == 7 {
                    "Drag widgets on the desktop after Apply"
                } else if editor.page == 8 {
                    "Choose a color and type six hex digits"
                } else {
                    backend_label()
                },
                left
            ),
            self.colors.muted,
        );
    }
    fn editor_nav(&self, i: usize) -> Rect {
        let r = self.editor_rect();
        Rect::new(r.right() - 190 + i as i32 * 88, r.y + 10, 82, 28)
    }
    fn editor_page(&mut self, forward: bool) {
        let count=self.edit_pages().len();
        let Some(e) = &mut self.editor else { return };
        e.page = (e.page + if forward { 1 } else { count - 1 }) % count;
        e.cursor = 0;
        e.slot = 0;
        e.drag = None;
        e.status = "";
        e.pending = None;
        e.deadline = timer::ticks() + 6000;
        invalidate();
    }
    pub(super) fn cancel_edit(&mut self) {
        let Some(editor) = self.editor.take() else {
            return;
        };
        self.windows = editor.windows;
        self.prefs = editor.original;
        self.tiling = self.prefs.style.layout != 0;
        self.tile_gap = self.prefs.style.gap.into();
        self.margin = self.prefs.style.margin.into();
        self.prefs.style = editor.saved_style;
        self.update_accent();
        invalidate();
    }

    fn edit_action(&mut self, i: usize) {
        let Some(e) = &mut self.editor else { return };
        e.deadline = timer::ticks() + 6000;
        e.cursor = i;
        let page = e.page;
        if e.dock {
            match i {
                14=>self.cancel_edit(),
                15=>{self.editor=None; self.save_preferences();},
                _=>{self.prefs.change_dock(page,i);self.fit_panel();}
            }
            invalidate();
            return;
        }
        if page == 3 {
            e.pending = Some(i);
            e.status = "Super + letter   /   Backspace clears";
            invalidate();
            return;
        }
        let confirm = e.pending.take() == Some(i);
        e.status = "";
        let s = &mut self.prefs.style;
        if (page == 0 && (1..=11).contains(&i)) || (page == 1 && i < 14) {
            s.profile = 0;
        }
        let layout = s.layout;
        if page == 1 && i < 14 {
            let d = &mut self.prefs.details;
            match i {
                0 => d.edge = (d.edge + 1) % 4,
                1 => d.thickness = if d.thickness>80{56}else{d.thickness+8},
                2 => d.length = (d.length + 1) % 4,
                3 => {self.prefs.dock.smart=0;d.hide = (d.hide + 1) % 3;},
                4 => d.opacity = (d.opacity + 1) % 5,
                5 => d.widget_size = (d.widget_size + 1) % 4,
                6 => d.corners = (d.corners + 4) % 32,
                7 => d.border = d.border % 4 + 1,
                8 => {
                    d.stiffness = match d.stiffness {
                        0 => 8,
                        21.. => 0,
                        n => n + 4,
                    }
                }
                9 => d.damping = 45 + (d.damping - 45 + 5) % 41,
                10 => {
                    d.saturation = if d.saturation > 120 {
                        40
                    } else {
                        d.saturation + 20
                    }
                }
                11 => {
                    d.brightness = if d.brightness > 110 {
                        80
                    } else {
                        d.brightness + 10
                    }
                }
                12 => d.shadows = !d.shadows,
                _ => s.widget = (s.widget + 1) % 6,
            }
        } else if page == 2 && i < 14 {
            let d = &mut self.prefs.details;
            match i {
                0..=6 => d.rules[i] = (d.rules[i] + 1) % 4,
                7 => d.rules.fill(0),
                8..=12 => e.pin = i - 8,
                _ => {
                    let n=self.prefs.dock.pins.ids().len();
                    if e.pin<n {let next=(e.pin+1)%n;self.prefs.dock.pins.0.swap(e.pin,next); e.pin=next;}
                }
            }
        } else if page == 4 && i < 14 {
            match i {
                10 => e.slot = (e.slot + 1) % 4,
                11 if !confirm => {
                    e.pending = Some(i);
                    e.status = "Press Delete again to remove this theme";
                }
                12 => self.prefs.details.icons = (self.prefs.details.icons + 1) % 3,
                13 => {
                    self.icons = super::load_icons();
                    e.status = if self.icons.is_empty() {
                        "No valid pack; using original"
                    } else {
                        "Custom icons loaded"
                    };
                }
                _ => {
                    let slot = if i == 11 { e.slot } else { i / 2 };
                    let action = if i == 11 { 2 } else { 1 - i % 2 };
                    e.status = if self.prefs.profile(slot, action).is_err() {
                        "Missing, invalid or occupied theme slot"
                    } else {
                        ["Saved to profile", "Preview loaded", "Deleted"][action]
                    };
                }
            }
        } else if page == 5 && i < 14 {
            let a = &mut self.prefs.appearance;
            match i {
                0 => {
                    a.scheme = (a.scheme + 1) % 6;
                    a.custom.fill(None);
                }
                1 => a.wash = (a.wash + 1) % 5,
                2 => a.contrast = !a.contrast,
                3 => a.font = (a.font + 1) % 3,
                4 => {
                    if s.glass == 0 {
                        s.glass = 2;
                        a.refraction = 0;
                        self.prefs.details.opacity = 0;
                    } else if a.refraction != 0 {
                        a.refraction = 0;
                        s.glass = 1;
                        self.prefs.details.opacity = 2;
                    } else if self.prefs.details.opacity != 0 {
                        s.glass = 0;
                        a.refraction = 0;
                    } else {
                        a.refraction = 2;
                        s.glass = 3;
                    }
                }
                5 => a.refraction = (a.refraction + 1) % 4,
                6 => a.motion = (a.motion + 1) % 5,
                7 => {
                    a.ticks = if a.ticks >= 38 { 4 } else { a.ticks + 2 };
                    a.motion = 4;
                }
                8 => a.curve = (a.curve + 1) % 3,
                9 => a.intensity = (a.intensity + 1) % 4,
                10 => a.console = (a.console + 1) % 4,
                11 => a.transparency = (a.transparency + 1) % 4,
                12 => a.spacing = (a.spacing + 1) % 4,
                _ => self.prefs.shell.sidebar = !self.prefs.shell.sidebar,
            }
        } else if page == 6 && i < 14 {
            let p = &mut self.prefs.shell;
            match i {
                0 => {
                    p.edge = (p.edge + 1) % 5;
                    if self.prefs.placement.dock && p.edge == self.prefs.details.edge + 1 {
                        p.edge = (p.edge + 1) % 5;
                    }
                }
                1 => p.attached = !p.attached,
                2 => {
                    p.thickness = if p.thickness >= 52 {
                        36
                    } else {
                        p.thickness + 8
                    }
                }
                3 => p.hide = (p.hide + 1) % 3,
                4..=7 => p.modules.swap(i - 4, (i - 3) % 4),
                8 => p.dnd = !p.dnd,
                9 => p.compact = !p.compact,
                10 => e.slot = (e.slot + 1) % SOURCES.len(),
                11 => p.muted ^= 1 << e.slot,
                12 => {
                    p.edge = 0;
                    p.attached = false;
                    p.hide = 0;
                    p.thickness = 36;
                    p.modules = [0, 1, 2, 3];
                }
                _ => {
                    p.dnd = false;
                    p.muted = 0;
                }
            }
        } else if page == 7 && i < 14 {
            let p = &mut self.prefs.placement;
            match i {
                0 => p.dock = !p.dock,
                1 => {
                    p.remember = !p.remember;
                    if !p.remember {
                        p.windows.fill(None);
                    }
                }
                2 => s.widget = (s.widget + 1) % 6,
                3 => self.prefs.details.widget_size = (self.prefs.details.widget_size + 1) % 4,
                4..=7 => {
                    let widget = &mut p.extra[(i - 4) / 2];
                    if i % 2 == 0 {
                        widget.kind = (widget.kind + 1) % 6;
                    } else {
                        widget.size = (widget.size + 1) % 4;
                    }
                }
                _ => {
                    let n = (i - 8) / 2;
                    let size = if n == 0 {
                        self.prefs.details.widget_size
                    } else {
                        p.extra[n - 1].size
                    };
                    let x = if i % 2 == 0 {
                        24
                    } else {
                        self.width.saturating_sub(248 + 48 * size as usize) as u16
                    };
                    let y = (70 + 154 * n) as u16;
                    if n == 0 {
                        s.x = x;
                        s.y = y;
                    } else {
                        p.extra[n - 1].x = x;
                        p.extra[n - 1].y = y;
                    }
                }
            }
        } else if page == 8 && i < 14 {
            if i % 2 == 0 {
                e.digits = 0;
                e.pending = Some(i);
                e.status = "RRGGBB   /   Enter to preview   /   Esc to stop";
            } else {
                self.prefs.appearance.custom[i / 2] = None;
            }
        } else {
            match i {
                0 => {
                    s.profile = s.profile % 5 + 1;
                    let (mode, glass, gap, radius, quality) = match s.profile {
                        1 => (2, 2, 12, 20, Preset::Balanced),
                        2 => (2, 3, 12, 24, Preset::Fluid),
                        3 => (1, 1, 6, 12, Preset::Balanced),
                        4 => (0, 0, 8, 8, Preset::Balanced),
                        _ => (0, 0, 8, 8, Preset::Economy),
                    };
                    s.layout = mode;
                    s.glass = glass;
                    s.gap = gap;
                    s.radius = radius;
                    self.prefs.preset = quality;
                }
                1 => s.layout = (s.layout + 1) % 3,
                2 => s.glass = (s.glass + 1) % 4,
                3 => {
                    self.prefs.appearance.custom[0] = None;
                    if s.automatic {
                        s.automatic = false;
                        self.prefs.accent = 0;
                    } else if self.prefs.accent == 3 {
                        s.automatic = true;
                    } else {
                        self.prefs.accent += 1;
                    }
                }
                4 => s.align = (s.align + 1) % 3,
                5 => s.inset = if s.inset>12{0}else{s.inset+4},
                6 => s.radius = if s.radius>28{0}else{s.radius+4},
                7 => s.widget = (s.widget + 1) % 6,
                8 => s.gap = (s.gap + 4) % 52,
                9 => s.margin = (s.margin + 4) % 52,
                10 => self.prefs.preset = self.prefs.preset.next(),
                11 => self.prefs.reduced_motion = !self.prefs.reduced_motion,
                12 => s.shortcut = (s.shortcut + 1) % 3,
                13 => {
                    *s = Style::DEFAULT;
                    self.prefs.appearance = design::Appearance::DEFAULT;
                    self.prefs.placement = voryael_ui::style::Placement::DEFAULT;
                    self.prefs.shell = prefs::Shell {
                        dnd: self.prefs.shell.dnd,
                        muted: self.prefs.shell.muted,
                        ..prefs::Shell::DEFAULT
                    };
                    self.prefs.details = voryael_ui::style::Details::DEFAULT;
                    self.prefs.dock = voryael_ui::dock::config::Config::DEFAULT;
                    self.prefs.accent = 0;
                    self.prefs.preset = Preset::Balanced;
                }
                14 => return self.cancel_edit(),
                15 => {
                    self.editor = None;
                    self.save_preferences();
                    invalidate();
                    return;
                }
                _ => return,
            }
        }
        let s = self.prefs.style;
        if (layout != s.layout || (page == 2 && i < 8) || (page == 0 && i == 13)) && i < 14 {
            for w in self.windows.iter_mut().flatten() {
                let rule = self.prefs.details.rules[w.kind as usize];
                w.pinned = rule == 3;
                w.floating = rule >= 2
                    || (rule == 0
                        && s.layout == 2
                        && matches!(w.kind, WindowKind::About | WindowKind::Control));
            }
        }
        self.tiling = s.layout != 0;
        self.tile_gap = s.gap as usize;
        self.margin = s.margin as usize;
        self.fit_panel();
        self.update_accent();
        invalidate();
    }
    pub(super) fn edit_tick(&mut self, now: u64) {
        if let Some(editor) = &self.editor {
            if now >= editor.deadline {
                self.cancel_edit();
            } else if now / 100 != self.editor_second {
                self.editor_second = now / 100;
                invalidate();
            }
        }
    }
    pub(super) fn edit_key(&mut self, e: KeyEvent) -> bool {
        let Some(editor) = &mut self.editor else {
            return false;
        };
        let i = editor.cursor;
        editor.deadline = timer::ticks() + 6000;
        if !editor.dock && editor.page == 4 && e.ctrl && e.key == Key::Char(b'e') && !e.repeat {
            let mut data = Vec::with_capacity(4 + 7 * 4096);
            data.extend_from_slice(b"VI\x01\x07");
            let mode = self.prefs.details.icons;
            if mode == 2 && !self.icons.is_empty() {
                data.extend_from_slice(&self.icons[4..]);
            } else {
                for (i, mask) in ui_art::ICONS.chunks_exact(1024).take(7).enumerate() {
                    let color = if mode == 1 {
                        self.accent
                    } else {
                        start_menu::APPS[i].1
                    };
                    let [_, r, g, b] = color.to_be_bytes();
                    for &alpha in mask {
                        data.extend_from_slice(&[r, g, b, alpha]);
                    }
                }
            }
            editor.status =
                if crate::fs::volume(|fs| fs.create_with_data("share.vicons", &data)).is_ok() {
                    "Saved share.vicons"
                } else {
                    "Can't save: check space and file name"
                };
            invalidate();
            return true;
        }
        if editor.page == 8 && editor.pending.is_some() {
            match e.key {
                Key::Escape => {
                    editor.pending = None;
                    editor.status = "";
                }
                Key::Backspace => editor.digits = editor.digits.saturating_sub(1),
                Key::Char(c) if c.is_ascii_hexdigit() && editor.digits < 6 => {
                    editor.hex[editor.digits] = c.to_ascii_uppercase();
                    editor.digits += 1;
                }
                Key::Enter if editor.digits == 6 => {
                    let value = core::str::from_utf8(&editor.hex).unwrap();
                    let mut candidate = self.prefs.appearance;
                    candidate.custom[i / 2] = u32::from_str_radix(value, 16).ok();
                    editor.pending = None;
                    editor.status = "";
                    let status = if candidate.contrast {
                        "Turn off high contrast to edit colors"
                    } else if candidate.custom_colors(self.accent_seed()).is_none() {
                        "Low contrast   /   Color not applied"
                    } else {
                        self.prefs.appearance = candidate;
                        self.update_accent();
                        "Preview updated"
                    };
                    self.editor.as_mut().unwrap().status = status;
                }
                _ => {}
            }
            invalidate();
            return true;
        }
        if editor.page == 3 && editor.pending.is_some() {
            let letter = match e.key {
                Key::Backspace => 0,
                Key::Char(c) if c.is_ascii_alphabetic() => c.to_ascii_lowercase(),
                Key::Escape => {
                    editor.pending = None;
                    editor.status = "";
                    invalidate();
                    return true;
                }
                _ => return true,
            };
            editor.status = if self.prefs.details.bind(i, letter) {
                "Shortcut updated"
            } else {
                "Conflict: reserved or already in use"
            };
            editor.pending = None;
            invalidate();
            return true;
        }
        if editor.dock && matches!(e.key,Key::Up|Key::Down|Key::Tab|Key::Left|Key::Right){
            let step=match e.key {Key::Up=>ITEMS-2,Key::Down=>2,Key::Left=>ITEMS-1,Key::Tab if e.shift=>ITEMS-1,_=>1};
            loop {
                editor.cursor=(editor.cursor+step)%ITEMS;
                if dock::field_visible(editor.page,editor.cursor){break}
            }
            invalidate();
            return true;
        }
        match e.key {
            Key::PageDown | Key::PageUp => self.editor_page(e.key == Key::PageDown),
            Key::Escape => self.cancel_edit(),
            Key::Enter if !e.repeat => self.edit_action(i),
            Key::Up => editor.cursor = (i + ITEMS - 2) % ITEMS,
            Key::Down => editor.cursor = (i + 2) % ITEMS,
            Key::Tab | Key::Left | Key::Right => {
                editor.cursor = (i + if e.shift || e.key == Key::Left {
                    ITEMS - 1
                } else {
                    1
                }) % ITEMS
            }
            _ => {}
        }
        invalidate();
        true
    }
    pub(super) fn edit_pointer(&mut self, e: mouse::MouseEvent) -> bool {
        if self.editor.is_none() {
            return false;
        }
        let page = self.editor.as_ref().unwrap().page;
        let dock=self.editor.as_ref().unwrap().dock;
        let item = (0..ITEMS).find(|&i| (!dock||dock::field_visible(page,i)) && self.editor_item(i).contains(e.x, e.y));
        if e.kind == mouse::EVENT_BUTTON_UP && e.button == mouse::BUTTON_LEFT {
            if let Some(from) = self.editor.as_mut().unwrap().drag.take() {
                let range = if page == 2 { 8..13 } else { 4..8 };
                if let Some(to) = item.filter(|n| range.contains(n)) {
                    if from == to {
                        self.edit_action(to);
                    } else if page == 2 {
                        if from.max(to)-8<self.prefs.dock.pins.ids().len(){self.prefs.dock.pins.0.swap(from - 8, to - 8);}
                    } else {
                        self.prefs.shell.modules.swap(from - 4, to - 4);
                    }
                }
                invalidate();
            }
        }
        if e.kind == mouse::EVENT_BUTTON_DOWN && e.button == mouse::BUTTON_LEFT {
            if let Some(i) = (0..2).find(|&i| self.editor_nav(i).contains(e.x, e.y)) {
                self.editor_page(i == 1);
            } else if let Some(i) =
                (0..self.edit_pages().len()).find(|&i| self.editor_tab(i).contains(e.x, e.y))
            {
                self.editor.as_mut().unwrap().page = (i + 1) % self.edit_pages().len();
                self.editor_page(false);
            } else if let Some(i) = item {
                if !dock && (page == 2 && (8..13).contains(&i) || page == 6 && (4..8).contains(&i)) {
                    self.editor.as_mut().unwrap().drag = Some(i);
                    invalidate();
                } else {
                    self.edit_action(i);
                }
            }
        }
        true
    }
}
