//! Native adapter for Noctalia's DockInstance and snapshot lifecycle.
//! Copyright (c) 2026 Noctalia Authors (LICENSES/Noctalia-MIT.txt).
use super::*;
use voryael_ui::dock::{
    animation,
    geometry::{Layout, Metrics, ZERO},
    model::{Group, Order, CAP},
};
mod input;
mod render;
mod settings;
use core::cell::RefCell;
use input::{Popup, Press};
pub(super) use settings::{field_visible, section_button, SECTIONS};

pub(super) struct Dock {
    layout: Layout,
    rest: Layout,
    groups: [Group; CAP],
    order: Order,
    display: Order,
    presence: [Transition; CAP],
    running: [Transition; CAP],
    focus: [Transition; CAP],
    zoom: [Spring; CAP],
    zoom_target: [i32; CAP],
    envelope: Spring,
    resize_from: Layout,
    resize: Transition,
    slide: Transition,
    hover: Option<u8>,
    hint: Rect,
    keyboard: Option<u8>,
    hover_since: u64,
    dwell: Option<u64>,
    press: Option<Press>,
    popup: Option<Popup>,
    dismissing: Option<Popup>,
    leaving: Option<u8>,
    fade_scratch: RefCell<Vec<u32>>,
    popup_fade: Transition,
    preview: Transition,
    launch: [Option<u64>; CAP],
    attention: [Option<u64>; CAP],
    rise: [i32; CAP],
    last_notice: u64,
    previous: Layout,
    movement: Transition,
    tint: u32,
    from_tint: u32,
    target_tint: u32,
    theme: Transition,
    last_edge: Option<u8>,
    pub(super) pending: bool,
    pub(super) foreground: Option<u8>,
    under: RefCell<render::Underlay>,
    icons: RefCell<[render::Icon; CAP]>,
    cache: RefCell<voryael_ui::paint::GlassCache>,
    pub(super) quality: u8,
    slow: i16,
}

impl Dock {
    pub(super) const fn new() -> Self {
        Self {
            layout: Layout::NONE,
            rest: Layout::NONE,
            groups: [Group {
                windows: 0,
                minimized: 0,
                active: false,
                foreground: false,
                badges: 0,
            }; CAP],
            order: Order::NONE,
            display: Order::NONE,
            presence: [Transition::OFF; CAP],
            running: [Transition::OFF; CAP],
            focus: [Transition::OFF; CAP],
            zoom: [Spring::new(0, 0); CAP],
            slide: Transition::OFF,
            zoom_target: [0; CAP],
            envelope: Spring::new(0, 0),
            resize_from: Layout::NONE,
            resize: Transition::OFF,
            hover: None,
            hint: ZERO,
            keyboard: None,
            hover_since: 0,
            dwell: None,
            press: None,
            popup: None,
            popup_fade: Transition::OFF,
            preview: Transition::OFF,
            dismissing: None,
            leaving: None,
            fade_scratch: RefCell::new(Vec::new()),
            launch: [None; CAP],
            attention: [None; CAP],
            rise: [0; CAP],
            last_notice: 0,
            previous: Layout::NONE,
            movement: Transition::OFF,
            tint: 0,
            from_tint: 0,
            target_tint: 0,
            theme: Transition::OFF,
            last_edge: None,
            pending: false,
            foreground: None,
            under: RefCell::new(render::Underlay::new()),
            icons: RefCell::new([const { render::Icon::new() }; CAP]),
            cache: RefCell::new(voryael_ui::paint::GlassCache::new()),
            quality: 0,
            slow: 0,
        }
    }
    pub(super) fn clear(&mut self) {
        self.under.get_mut().clear();
        self.cache.get_mut().clear();
        *self = Self::new();
    }
    pub(super) fn wake(&self, now: u64) -> bool {
        self.dwell.is_some_and(|t| now >= t)
            || (self.hover.is_some() && self.hover_since != 0 && now >= self.hover_since + 35)
    }
    pub(super) fn busy(&self) -> bool {
        self.press.is_some() || self.popup.is_some()
    }
    pub(super) fn record_cost(&mut self, ticks: u16) {
        // Hysteresis: several missed budgets to degrade, a sustained run
        // of affordable frames before returning to full interpolation.
        self.slow = (self.slow
            + if ticks >= 3 {
                4
            } else if ticks <= 1 {
                -1
            } else {
                0
            })
        .clamp(-40, 20);
        if self.slow == 20 && self.quality < 2 {
            self.quality += 1;
            self.slow = 0;
        }
        if self.slow == -40 && self.quality != 0 {
            self.quality -= 1;
            self.slow = 0;
        }
    }
}

fn notice_app(source: &str) -> Option<usize> {
    match source {
        "Explorer" | "Editor" => Some(6),
        "Settings" => Some(2),
        "Browser" => Some(5),
        _ => None,
    }
}

/// Inputs that must stay consistent across the visibility, item, hover and
/// layout passes. In particular, never resample the clock within a pass.
struct Sample {
    metrics: Metrics,
    point: (i32, i32),
    now: u64,
    time: u64,
    first: bool,
    changed_edge: bool,
}

impl Wm {
    pub(super) fn dock_output(&self) -> Rect {
        match self.prefs.dock.output {
            1 => self.output_at(0),
            2 => self.output_at(self.width as i32 - 1),
            _ if self.prefs.details.edge == 2 => self.output_at(0),
            _ if self.prefs.details.edge == 3 => self.output_at(self.width as i32 - 1),
            _ => self.shell_output(),
        }
    }
    fn dock_metrics(&self) -> Metrics {
        Metrics {
            screen: self.dock_output(),
            style: self.prefs.style,
            details: self.prefs.details,
            cfg: self.prefs.dock,
            spacing: self.prefs.appearance.spacing,
        }
    }
    pub(super) fn panel_layout(&self) -> Layout {
        let m = self.dock_metrics();
        let mut p = m.layout(self.bar.order, &[255; CAP]);
        let all = Rect::new(0, 0, self.width, self.height);
        if !self.prefs.placement.dock {
            p.work = all;
        } else if p.edge < 2 {
            p.work.x = 0;
            p.work.w = self.width;
        } else if (p.edge == 2 && m.screen.x == 0)
            || (p.edge == 3 && m.screen.right() == all.right())
        {
            p.work.w += self.width - m.screen.w;
            if p.edge == 3 {
                p.work.x = 0;
            }
        } else {
            // An interior seam cannot be subtracted from a single work rectangle.
            p.work = all;
        }
        p
    }
    pub(super) fn dock(&self) -> Layout {
        self.bar.layout
    }
    pub(super) fn dock_work(&self) -> Rect {
        self.dock_metrics().layout(self.bar.order, &[255; CAP]).work
    }
    pub(super) fn dock_groups(&self) -> [Group; CAP] {
        let mut groups = [Group::default(); CAP];
        let active = self.focused_client();
        for (i, w) in self.windows.iter().enumerate() {
            let Some(w) = w else { continue };
            if w.kind == WindowKind::Control
                || (self.prefs.dock.local != 0 && w.space != self.space)
            {
                continue;
            }
            let g = &mut groups[w.kind.icon()];
            g.windows |= 1 << i;
            if w.minimized {
                g.minimized |= 1 << i;
            }
            g.active |= active == Some(i);
        }
        if let Some(id) = self.bar.foreground {
            groups[id as usize].foreground = true;
            groups[id as usize].active = true;
        }
        if self.prefs.dock.badges != 0 {
            for notice in crate::notifications::snapshot() {
                if let Some(id) = notice_app(notice.source) {
                    groups[id].badges += 1;
                }
            }
        }
        groups
    }
    pub(super) fn launchers(&self, groups: &[Group; CAP]) -> scene::Launchers {
        let cfg = self.prefs.dock;
        let mut running = 0;
        if cfg.running != 0 {
            for (i, group) in groups.iter().enumerate() {
                if group.running() { running |= 1 << i; }
            }
        }
        scene::Launchers {
            previous: self.bar.order, pins: cfg.pins,
            available: start_menu::APP_COUNT, running,
        }
    }
    /// Drive a bounded dock instance from the compositor clock. No application
    /// lookups, preference writes or window mutations take place during paint.
    pub(super) fn advance_dock(&mut self, x: i32, y: i32, now: u64) {
        let m = self.dock_metrics();
        let cfg = m.cfg;
        let duration = cfg.duration(self.motion_duration());
        let groups = self.dock_groups();
        let mut pins = cfg.pins;
        let notice = crate::notifications::latest();
        let muted = self.prefs.shell.dnd
            || crate::notifications::SOURCES
                .iter()
                .position(|&s| s == notice.source)
                .is_some_and(|i| self.prefs.shell.muted & (1 << i) != 0);
        let old_order = self.bar.order;
        let dock = self.launchers(&groups);
        let order = self.plan().filter(|(request, _)| request.dock == dock)
            .map_or_else(|| dock.order(), |(_, plan)| plan.order);
        let rest = m.layout(order, &[255; CAP]);
        let suppressed = !self.prefs.placement.dock
            || (self.fullscreen.is_some() && cfg.fullscreen != 0)
            || self.overview.is_some()
            || LOGGED_OUT.load(Ordering::Acquire);
        let hide = m.details.hide;
        let overlaps = |w: Window| self.visible(w) && w.bounds().intersection(rest.panel).is_some();
        let autohide = if cfg.smart != 0 {
            self.top_visible()
                .and_then(|i| self.windows[i])
                .is_some_and(|w| {
                    overlaps(w) || (w.maximized && w.bounds().intersection(m.screen).is_some())
                })
        } else {
            hide == 1 || hide == 2 && self.windows.iter().flatten().copied().any(overlaps)
        };
        let force = self.editor.is_some() || start_menu::is_open() || self.bar.keyboard.is_some();
        let switcher = self.switcher();
        let returning_from_overview = self.overview_light.value() != 0;
        let can_hover = !returning_from_overview
            && !self.modal_surface()
            && self.editor.is_none()
            && self.dragging.is_none()
            && self.resizing.is_none()
            && self.widget_drag.is_none()
            && self.search.is_none()
            && self.confirm_action.is_none()
            && self.context.is_none()
            && !start_menu::is_open();
        let bar = &mut self.bar;
        bar.pending = false;
        if suppressed || !can_hover {
            bar.press = None;
            bar.popup = None;
            bar.keyboard = None;
            bar.hover = None;
            bar.hover_since = 0;
            bar.hint = ZERO;
            bar.preview = Transition::OFF;
            bar.dismissing = None;
            bar.leaving = None;
        }
        if bar.keyboard.is_some_and(|id| !order.ids().contains(&id)) {
            bar.keyboard = None;
        }
        if bar
            .popup
            .is_some_and(|menu| !order.ids().contains(&menu.id))
        {
            bar.popup = None;
        }
        if suppressed {
            bar.layout = Layout::NONE;
            bar.dwell = None;
            bar.slide = Transition::OFF;
            bar.preview = Transition::OFF;
            return;
        }
        let first = bar.last_edge.is_none();
        let changed_edge = bar.last_edge != Some(rest.edge);
        bar.last_edge = Some(rest.edge);
        // The overview already animates the whole workspace. Resolve its
        // covered dock before revealing the desktop, without another slide.
        let time = if first || returning_from_overview {
            0
        } else {
            duration
        };
        let sample = Sample {
            metrics: m,
            point: (x, y),
            now,
            time,
            first,
            changed_edge,
        };
        let p = bar.layout;
        let visible = bar.visibility(&sample, rest, switcher, autohide, force, can_hover);
        if notice.id > bar.last_notice {
            bar.last_notice = notice.id;
            if !first && !muted && cfg.attention != 0 {
                if let Some(id) = notice_app(notice.source) {
                    bar.attention[id] = Some(now);
                }
            }
        }
        let (mut display, weights) = bar.sample_items(&sample, order, groups, rest);
        if !first
            && !changed_edge
            && bar.rest != rest
            && old_order == order
            && bar.slide.value() == 255
        {
            bar.resize_from = p;
            bar.resize = Transition::OFF;
        }
        bar.pending |= bar.resize.ease(
            true,
            now,
            if changed_edge || old_order != order {
                0
            } else {
                time * 11 / 7
            },
            2,
        );
        bar.groups = groups;
        bar.order = order;
        bar.rest = rest;
        let drag = bar.press.filter(|p| p.drag);
        if let Some(press) = drag {
            let boundary = rest.boundary(pins, x, y);
            pins.insert(press.id, boundary);
            display = scene::Launchers { previous: order, pins, ..dock }.order();
        }
        bar.sample_hover(&sample, can_hover && visible, drag, self.last_pointer);
        let mut next = m.layout(display, &weights);
        bar.sample_zoom(&sample, display, drag, &mut next);
        bar.place(&sample, display, visible, drag, next);
        if bar.target_tint != self.colors.panel {
            bar.from_tint = bar.tint;
            bar.target_tint = self.colors.panel;
            bar.theme = Transition::OFF;
        }
        bar.pending |= bar.theme.advance(true, now, time * 10 / 7);
        bar.tint = blend(bar.from_tint, bar.target_tint, bar.theme.value());
        self.update_hint();
    }
}

impl Dock {
    fn visibility(
        &mut self,
        s: &Sample,
        rest: Layout,
        switcher: Option<Rect>,
        autohide: bool,
        force: bool,
        can_hover: bool,
    ) -> bool {
        let bar = self;
        let Sample {
            metrics: m,
            point: (x, y),
            now,
            time,
            ..
        } = *s;
        let cfg = m.cfg;
        // Dwell only on a two-pixel strip. The gap between a floating dock
        // and its edge remains traversable once the dock has appeared.
        let p = bar.layout;
        let along = if rest.edge < 2 {
            x >= p.panel.x && x < p.panel.right()
        } else {
            y >= p.panel.y && y < p.panel.bottom()
        };
        let gap = along
            && m.screen.contains(x, y)
            && match rest.edge {
                0 => y >= rest.panel.y,
                1 => y < rest.panel.bottom(),
                2 => x < rest.panel.right(),
                _ => x >= rest.panel.x,
            };
        let over = p.item(x, y).is_some() || p.panel.contains(x, y);
        let spaces = switcher
            .is_some_and(|r| Rect::new(r.x - 12, r.y - 12, r.w + 24, r.h + 24).contains(x, y));
        let keep = !autohide
            || force
            || bar.busy()
            || (bar.slide.value() != 0 && (gap || over || spaces || bar.over_preview(x, y)));
        if keep || !rest.trigger.contains(x, y) || !can_hover {
            bar.dwell = None;
        } else {
            bar.dwell.get_or_insert(now + cfg.delay as u64);
        }
        let visible = keep || bar.dwell.is_some_and(|t| now >= t);
        let slide_time = if time == 0 { 0 } else { cfg.slide as u64 };
        bar.pending |= bar
            .slide
            .ease(visible, now, slide_time, if visible { 0 } else { 2 });
        visible
    }

    fn sample_items(
        &mut self,
        s: &Sample,
        order: Order,
        groups: [Group; CAP],
        rest: Layout,
    ) -> (Order, [u8; CAP]) {
        let bar = self;
        let Sample {
            metrics: m,
            now,
            time,
            first,
            ..
        } = *s;
        let cfg = m.cfg;
        let mut weights = [0; CAP];
        let mut display = order;
        for i in 0..CAP {
            let present = order.ids().contains(&(i as u8));
            let time = if bar.slide.value() == 0 { 0 } else { time };
            bar.pending |= bar.presence[i].ease(present, now, time * 9 / 7, 2);
            weights[i] = bar.presence[i].value();
            if !present && weights[i] > 0 {
                if let Some(pos) = bar.display.ids().iter().position(|&id| id as usize == i) {
                    display.insert(i as u8, pos);
                }
            }
            if cfg.launch != 0
                && !first
                && (groups[i].windows & !bar.groups[i].windows != 0
                    || groups[i].foreground && !bar.groups[i].foreground)
            {
                bar.launch[i] = Some(now);
            }
            bar.pending |= bar.running[i].advance(groups[i].running(), now, time);
            bar.pending |= bar.focus[i].advance(groups[i].active, now, time);
            bar.rise[i] = 0;
            for (event, period, cycles) in [
                (&mut bar.launch[i], time * 15 / 7, 1),
                (&mut bar.attention[i], time * 3, 2),
            ] {
                if let Some(t) = *event {
                    let age = now.saturating_sub(t);
                    if age >= period * cycles || !present || bar.slide.value() == 0 {
                        *event = None;
                    } else {
                        bar.rise[i] = bar.rise[i].max(animation::bounce(
                            age % period,
                            period,
                            cfg.lift as i32 * rest.size as i32 / 6,
                        ));
                        bar.pending = true;
                    }
                }
            }
        }
        (display, weights)
    }

    fn sample_hover(
        &mut self,
        s: &Sample,
        can_hover: bool,
        drag: Option<Press>,
        last_pointer: (i32, i32),
    ) {
        let bar = self;
        let Sample {
            point: (x, y),
            now,
            time,
            ..
        } = *s;
        let (p, rest, order) = (bar.layout, bar.rest, bar.order);
        let over = p.item(x, y).is_some() || p.panel.contains(x, y);
        let hovered = if can_hover
            && drag.is_none()
            && bar.popup.is_none()
            && (over || rest.panel.contains(x, y) || bar.over_preview(x, y))
        {
            if bar.over_preview(x, y) {
                bar.hover
            } else {
                p.hover(x, y, bar.hover, last_pointer == (x, y))
                    .or_else(|| rest.item(x, y))
            }
        } else {
            None
        }
        .filter(|id| order.ids().contains(id));
        let hovered = bar.keyboard.or(hovered);
        if bar.hover != hovered {
            bar.leaving = bar.hover.filter(|id| {
                hovered.is_none()
                    && bar.popup.is_none()
                    && drag.is_none()
                    && order.ids().contains(id)
                    && bar.preview.value() > 0
            });
            bar.hover = hovered;
            bar.hover_since = if hovered.is_some() { now.max(1) } else { 0 };
            if bar.leaving.is_none() {
                bar.preview = Transition::OFF;
            }
        }
        if bar.hover_since != 0 && now >= bar.hover_since + 35 {
            bar.hover_since = 0;
        }
        bar.pending |= bar
            .preview
            .advance(hovered.is_some() && bar.hover_since == 0, now, time);
        bar.pending |= bar
            .popup_fade
            .advance(bar.popup.is_some(), now, time * 6 / 7);
        if bar.preview.value() == 0 {
            bar.leaving = None;
        }
        if bar.popup_fade.value() == 0 {
            bar.dismissing = None;
        }
    }

    fn sample_zoom(&mut self, s: &Sample, display: Order, drag: Option<Press>, next: &mut Layout) {
        let bar = self;
        let Sample {
            point: (x, y),
            metrics: m,
            now,
            time,
            ..
        } = *s;
        let (cfg, hovered, rest, order) = (m.cfg, bar.hover, bar.rest, bar.order);
        let mut extra =
            if let Some(id) = hovered.filter(|_| cfg.zoom != 0 && time > 0 && display == order) {
                let cell = rest.apps[id as usize];
                let start = rest.main(cell.x, cell.y);
                let pos = if cell.w == 0 || bar.keyboard.is_some() || bar.over_preview(x, y) {
                    start + cell.w as i32 / 2
                } else {
                    rest.main(x, y).clamp(start, start + cell.w as i32 - 1)
                };
                animation::magnify(&rest, order, pos, cfg.strength)
            } else {
                [0; CAP]
            };
        let stiffness = if time == 0 || drag.is_some() {
            0
        } else {
            let rate = if hovered.is_some() { 260 } else { 196 };
            (rate / time).clamp(5, 30) as i64
        };
        let target = extra.iter().sum();
        if bar.zoom_target.iter().sum::<i32>() != target {
            bar.envelope.retarget(now);
        }
        let (width, moving) = bar.envelope.sample(target, now, stiffness, 65);
        bar.pending |= moving;
        for i in 0..CAP {
            if bar.zoom_target[i] != extra[i] {
                bar.zoom_target[i] = extra[i];
                bar.zoom[i].retarget(now);
            }
            let (growth, moving) = bar.zoom[i].sample(extra[i], now, stiffness, 65);
            extra[i] = if display.ids().contains(&(i as u8)) {
                growth.max(0)
            } else {
                0
            };
            bar.pending |= moving;
        }
        animation::normalize(&mut extra, width.max(0));
        animation::spread(next, display, &extra, m.screen);
        animation::resize(next, &bar.resize_from, bar.resize.value());
    }
    fn place(
        &mut self,
        s: &Sample,
        display: Order,
        visible: bool,
        drag: Option<Press>,
        mut next: Layout,
    ) {
        let bar = self;
        let Sample {
            point: (x, y),
            metrics: m,
            now,
            time,
            first,
            changed_edge,
        } = *s;
        let (p, rest) = (bar.layout, bar.rest);
        // Retarget reorder from the last displayed position, not a stale slot.
        if display != bar.display && !first {
            bar.previous = p;
            bar.movement = Transition::OFF;
        }
        bar.display = display;
        bar.pending |= bar.movement.ease(true, now, time, 2);
        if bar.movement.value() < 255 && !changed_edge {
            for &id in display.ids() {
                let old = bar.previous.apps[id as usize];
                let r = &mut next.apps[id as usize];
                if old.w != 0 {
                    let remaining = 255 - bar.movement.value() as i32;
                    if rest.edge < 2 {
                        r.x += (old.x - r.x) * remaining / 255;
                    } else {
                        r.y += (old.y - r.y) * remaining / 255;
                    }
                }
            }
        }
        if changed_edge && !first && visible {
            bar.slide = Transition::OFF;
            bar.pending |= bar.slide.advance(true, now, time);
        }
        let span = if rest.edge < 2 {
            rest.panel.h
        } else {
            rest.panel.w
        };
        let shift =
            (255 - bar.slide.value() as i32) * (span as i32 + m.style.inset as i32 + 18) / 255;
        match rest.edge {
            0 => next.shift(0, shift),
            1 => next.shift(0, -shift),
            2 => next.shift(-shift, 0),
            _ => next.shift(shift, 0),
        }
        if let Some(press) = drag {
            let r = &mut next.apps[press.id as usize];
            if rest.edge < 2 {
                r.x = (x - r.w as i32 / 2).clamp(m.screen.x, m.screen.right() - r.w as i32);
            } else {
                r.y = (y - r.h as i32 / 2).clamp(0, m.screen.bottom() - r.h as i32);
            }
        }
        // Extend hit areas into the launch/attention headroom as well.
        for (r, &rise) in next.apps.iter_mut().zip(&bar.rise) {
            if r.w == 0 {
                continue;
            }
            match rest.edge {
                0 => r.y -= rise,
                1 => r.y += rise,
                2 => r.x += rise,
                _ => r.x -= rise,
            }
        }
        bar.layout = if bar.slide.value() == 0 {
            Layout::NONE
        } else {
            next
        };
    }
}
