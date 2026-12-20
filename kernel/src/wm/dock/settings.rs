//! Dock section and live pages in the existing transactional style editor.
use super::*;
use alloc::{format, string::String};
use voryael_ui::dock::config::Config;

pub(in crate::wm) const SECTIONS: [&str; 5] = [
    "Layout",
    "Appearance",
    "Animations",
    "Behavior",
    "Pinned apps",
];
const FINISH: [&str; 5] = ["Theme", "Solid", "Frosted Glass", "Liquid Glass", "Custom"];
const PROFILES: [&str; 5] = ["Balanced", "Smooth", "Fast", "Disabled", "Custom"];
pub(in crate::wm) fn field_visible(page: usize, i: usize) -> bool {
    i >= 13 || i < [13, 10, 9, 8, start_menu::APP_COUNT][page]
}
pub(in crate::wm) fn section_button(w: &Window, i: usize) -> Rect {
    Rect::new(
        w.x + 26,
        w.y + TITLEBAR_H as i32 + 68 + i as i32 * 50,
        w.w - 52,
        44,
    )
}
impl Wm {
    pub(in crate::wm) fn draw_dock_settings(&self, f: &mut [u32], w: &Window, x: i32, y: i32) {
        let height = f.len() / self.width;
        self.card(
            f,
            w.x + 16,
            w.y + TITLEBAR_H as i32 + 14,
            w.w - 32,
            346,
            "Dock",
        );
        let c = self.prefs.dock;
        let details = [
            ["Bottom", "Top", "Left", "Right"][self.prefs.details.edge as usize],
            FINISH[c.finish as usize],
            PROFILES[c.profile as usize],
            self.hide_name(),
            "Manage",
        ];
        for (i, &name) in SECTIONS.iter().enumerate() {
            let b = section_button(w, i);
            let hovered = b.contains(x, y);
            rounded_rect(
                f,
                self.width,
                height,
                b.x,
                b.y,
                b.w,
                b.h,
                10,
                if hovered {
                    self.colors.hover
                } else {
                    self.colors.tile
                },
            );
            draw_text(
                f,
                self.width,
                height,
                b.x + 14,
                b.y + 12,
                b.right() - 16,
                name,
                self.colors.fg,
            );
            let right = b.right() - 16;
            let left = right - ui_art::text_width(details[i]);
            if left > b.x + ui_art::text_width(name) + 24 {
                draw_text(
                    f,
                    self.width,
                    height,
                    left,
                    b.y + 12,
                    right + 1,
                    details[i],
                    self.accent,
                );
            }
        }
        draw_text(
            f,
            self.width,
            height,
            w.x + 30,
            w.y + TITLEBAR_H as i32 + 325,
            w.x + w.w as i32 - 22,
            "Select a section for live preview",
            self.colors.muted,
        );
    }
    fn hide_name(&self) -> &'static str {
        if self.prefs.dock.smart != 0 {
            "Intelligent"
        } else {
            ["Visible", "Auto-hide", "Overlap"][self.prefs.details.hide as usize]
        }
    }
    pub(in crate::wm) fn dock_labels(&self, page: usize, fields: &mut [String; 16]) {
        let p = self.prefs;
        let c = p.dock;
        let s = p.style;
        let d = p.details;
        let flag = |v: bool| if v { "On" } else { "Off" };
        let on = |v| flag(v != 0);
        for value in &mut fields[..14] {
            value.clear();
        }
        macro_rules! rows {
            ($($label:literal => $value:expr),+ $(,)?)=>{
                for (field,v) in fields.iter_mut().zip([$(format!(concat!($label,"   {}"),$value)),+]){*field=v;}
            }
        }
        match page {
            0 => {
                rows!(
                "Position"=>["Bottom","Top","Left","Right"][d.edge as usize],
                "Align"=>["Center","Start","End"][s.align as usize],
                "Icon size"=>format!("{} px",24+c.size*4),
                "Spacing"=>format!("{} px",6+p.appearance.spacing*2),
                "Margin"=>format!("{} px",s.inset),
                "Padding"=>format!("{} px",c.padding*4),
                "End padding"=>format!("{} px",4+c.ends*4),
                "Extra width"=>format!("{} px",d.length as usize*64),
                "Radius"=>format!("{} px",s.radius),
                "Display"=>["Auto","Left","Right"][c.output as usize],
                "Clock & LAN"=>on(c.tray),"Workspaces"=>on(c.spaces),
                "Dock"=>flag(p.placement.dock));
            }
            1 => {
                rows!("Finish"=>FINISH[c.finish as usize],"Opacity"=>format!("{}%",c.opacity*10),
                "Blur"=>c.blur,"Liquid intensity"=>c.liquid,"Refraction"=>c.bend,
                "Shadows"=>on(c.shadow),"Border"=>on(c.border),"Reflection"=>on(c.reflection),
                "Indicator"=>["Line","Dot","Pill"][c.indicator as usize],"Material icons"=>on(c.material_icons));
            }
            2 => {
                rows!("Profile"=>PROFILES[c.profile as usize],"Magnification"=>on(c.zoom),
                "Zoom"=>format!("{}%",100+c.strength*5),"Duration"=>format!("{} ms",c.speed as usize*10),
                "Lift"=>c.lift,"Launch"=>on(c.launch),"Slide"=>format!("{} ms",c.slide as usize*10),
                "Reduce motion"=>on(c.reduce),"Attention"=>on(c.attention));
            }
            3 => {
                rows!("Visibility"=>self.hide_name(),"Hide fullscreen"=>on(c.fullscreen),
                "Edge delay"=>format!("{} ms",c.delay as usize*10),"Badges"=>on(c.badges),
                "Previews"=>on(c.previews),"Show running"=>on(c.running),"This space only"=>on(c.local),
                "Min thickness"=>format!("{} px",d.thickness));
            }
            _ => {
                for (id, (name, _)) in start_menu::APPS.iter().enumerate() {
                    fields[id] = format!(
                        "{}   {}",
                        name.split(" - ").next().unwrap_or(name),
                        flag(c.pins.ids().contains(&(id as u8)))
                    );
                }
            }
        }
        fields[13] = "Reset section".into();
    }
}
impl prefs::Prefs {
    pub(in crate::wm) fn change_dock(&mut self, page: usize, i: usize) {
        let c = &mut self.dock;
        let d = &mut self.details;
        let s = &mut self.style;
        let default = Config::DEFAULT;
        match (page, i) {
            (0, 0) => d.edge = (d.edge + 1) % 4,
            (0, 1) => s.align = (s.align + 1) % 3,
            (0, 2) => c.size = (c.size + 1) % 11,
            (0, 3) => self.appearance.spacing = (self.appearance.spacing + 1) % 4,
            (0, 4) => s.inset = if s.inset >= 15 { 0 } else { s.inset + 2 },
            (0, 5) => c.padding = (c.padding + 1) % 9,
            (0, 6) => c.ends = (c.ends + 1) % 9,
            (0, 7) => d.length = (d.length + 1) % 4,
            (0, 8) => s.radius = if s.radius >= 31 { 0 } else { s.radius + 2 },
            (0, 9) => c.output = (c.output + 1) % 3,
            (0, 10) => c.tray ^= 1,
            (0, 11) => c.spaces ^= 1,
            (0, 12) => self.placement.dock = !self.placement.dock,
            (0, 13) => {
                d.edge = 0;
                d.length = 0;
                s.align = 0;
                s.inset = Self::DEFAULT.style.inset;
                s.radius = Self::DEFAULT.style.radius;
                self.placement.dock = true;
                self.appearance.spacing = 0;
                *c = Config {
                    size: default.size,
                    padding: default.padding,
                    ends: default.ends,
                    tray: 1,
                    spaces: 1,
                    output: 0,
                    ..*c
                };
            }
            (1, 0) => c.finish = (c.finish + 1) % 5,
            (1, 1) => c.opacity = (c.opacity + 1) % 11,
            (1, 2) => c.blur = (c.blur + 1) % 4,
            (1, 3) => c.liquid = (c.liquid + 1) % 5,
            (1, 4) => c.bend = (c.bend + 1) % 4,
            (1, 5) => c.shadow ^= 1,
            (1, 6) => c.border ^= 1,
            (1, 7) => c.reflection ^= 1,
            (1, 8) => c.indicator = (c.indicator + 1) % 3,
            (1, 9) => c.material_icons ^= 1,
            (2, 0) => c.profile = (c.profile + 1) % 5,
            (2, 1) => c.zoom ^= 1,
            (2, 2) => c.strength = (c.strength + 1) % 17,
            (2, 3) => {
                c.profile = 4;
                c.speed = if c.speed >= 39 { 4 } else { c.speed + 2 }
            }
            (2, 4) => c.lift = (c.lift + 1) % 5,
            (2, 5) => c.launch ^= 1,
            (2, 6) => c.slide = if c.slide >= 59 { 0 } else { c.slide + 2 },
            (2, 7) => c.reduce ^= 1,
            (2, 8) => c.attention ^= 1,
            (3, 0) => {
                if c.smart != 0 {
                    c.smart = 0;
                    d.hide = 2;
                } else if d.hide == 1 {
                    c.smart = 1;
                } else {
                    d.hide = (d.hide + 1) % 3;
                }
            }
            (3, 1) => c.fullscreen ^= 1,
            (3, 2) => c.delay = if c.delay > 95 { 0 } else { c.delay + 5 },
            (3, 3) => c.badges ^= 1,
            (3, 4) => c.previews ^= 1,
            (3, 5) => c.running ^= 1,
            (3, 6) => c.local ^= 1,
            (3, 7) => {
                d.thickness = if d.thickness > 80 {
                    56
                } else {
                    d.thickness + 8
                }
            }
            (4, id) if id < start_menu::APP_COUNT => {
                let id = id as u8;
                if c.pins.ids().contains(&id) {
                    c.pins.remove(id)
                } else {
                    c.pins.insert(id, CAP)
                }
            }
            (1, 13) => {
                *c = Config {
                    finish: 0,
                    opacity: default.opacity,
                    blur: 2,
                    liquid: 2,
                    bend: 2,
                    shadow: 1,
                    border: 0,
                    reflection: 1,
                    indicator: 0,
                    material_icons: 1,
                    ..*c
                };
            }
            (2, 13) => {
                *c = Config {
                    profile: 0,
                    zoom: 1,
                    strength: 7,
                    speed: 14,
                    lift: 2,
                    launch: 1,
                    slide: 22,
                    reduce: 0,
                    attention: 1,
                    ..*c
                };
            }
            (3, 13) => {
                d.hide = 0;
                d.thickness = Self::DEFAULT.details.thickness;
                *c = Config {
                    smart: 0,
                    fullscreen: 1,
                    delay: 15,
                    badges: 1,
                    previews: 1,
                    running: 1,
                    local: 0,
                    ..*c
                };
            }
            (4, 13) => c.pins = default.pins,
            _ => {}
        }
        if page == 1 && (1..=4).contains(&i) {
            c.finish = 4;
        }
    }
}
