//! Scrollable columns. A window owns its pre-tile state until released.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Saved {
    bounds: Rect,
    maximized: bool,
    restore: (i32, i32, usize, usize),
}

impl Window {
    fn release_tile(&mut self, area: Rect) {
        let Some(saved) = self.tile.take() else {
            return;
        };
        let fit = |r: Rect| {
            let w = r.w.min(area.w);
            let h = r.h.min(area.h);
            Rect::new(
                r.x.clamp(area.x, area.right() - w as i32),
                r.y.clamp(area.y, area.bottom() - h as i32),
                w,
                h,
            )
        };
        self.motion = None;
        self.set_bounds(fit(saved.bounds));
        self.maximized = saved.maximized;
        let (x, y, w, h) = saved.restore;
        let r = fit(Rect::new(x, y, w, h));
        self.restore = (r.x, r.y, r.w, r.h);
    }
}

impl Wm {
    /// The wider logical head hosts shared shell UI. Floating windows may
    /// still be dragged across the seam; snap and fullscreen target one head.
    pub(super) fn shell_output(&self) -> Rect {
        self.output_at((self.width.saturating_sub(1) / 2) as i32)
    }

    pub(super) fn output_at(&self, x: i32) -> Rect {
        let all = Rect::new(0, 0, self.width, self.height);
        let Some(split) = display::gpu::split().filter(|&s| s > 0 && s < self.width) else {
            return all;
        };
        if x < split as i32 {
            Rect::new(0, 0, split, self.height)
        } else {
            Rect::new(split as i32, 0, self.width - split, self.height)
        }
    }

    pub(super) fn shell_work(&self) -> Rect {
        self.work_on_output((self.width.saturating_sub(1) / 2) as i32)
    }

    pub(super) fn work_on_output(&self, x: i32) -> Rect {
        let output=self.output_at(x);
        let mut work=self.work_area().intersection(output).unwrap_or(output);
        if self.prefs.placement.dock && output==self.dock_output(){
            // The global rectangle cannot express a cutout at an interior seam.
            if let Some(reserved)=work.intersection(self.dock_work()) {
                if reserved.w>=320 {work=reserved;}
            }
        }
        work
    }

    pub(super) fn visible(&self, w: Window) -> bool {
        w.space == self.space && !w.minimized
    }
    pub(super) fn sync_spaces(&mut self) {
        let mut spaces = self.windows.map(|w| w.map(|w| w.space));
        let names = self.space_names;
        self.space_names.fill([0; 12]);
        (self.space, self.empty) = voryael_ui::layout::compact(&mut spaces, self.space);
        for (window, id) in self.windows.iter_mut().zip(spaces) {
            if let (Some(w), Some(id)) = (window, id) {
                self.space_names[id] = names[w.space];
                w.space = id;
            }
        }
    }
    pub(super) fn output_clip(&self, w: Window) -> Rect {
        let screen = Rect::new(0, 0, self.width, self.height);
        let Some(tile) = w.tile else { return screen };
        if self.fullscreen.is_some() {
            return screen;
        }
        self.output_at(tile.bounds.x + (tile.bounds.w / 2) as i32)
    }
    pub(super) fn space_label(&self, n: usize) -> alloc::string::String {
        let name = &self.space_names[n];
        let len = name.iter().position(|&b| b == 0).unwrap_or(name.len());
        if n == self.empty {
            "+".into()
        } else if len == 0 {
            alloc::format!("{}", n + 1)
        } else {
            core::str::from_utf8(&name[..len]).unwrap_or("").into()
        }
    }
    pub(super) fn next_column(&self) -> usize {
        self.windows
            .iter()
            .flatten()
            .map(|w| w.column)
            .max()
            .unwrap_or(0)
            + 1
    }
    pub(super) fn leave_fullscreen(&mut self) {
        if let Some((i, r)) = self.fullscreen.take() {
            if let Some(w) = &mut self.windows[i] {
                w.motion = None;
                w.set_bounds(r);
            }
        }
    }
    pub(super) fn select_space(&mut self, n: usize, moving: Option<usize>) {
        self.leave_fullscreen();
        self.dragging = None;
        self.resizing = None;
        let old = self.space;
        self.space = n.min(self.empty);
        if let Some(i) = moving {
            let col = self.next_column();
            if let Some(w) = &mut self.windows[i] {
                w.space = self.space;
                w.column = col;
            }
            self.focus_index(i);
        }
        let duration = self.motion_duration();
        if self.space != old && duration > 0 {
            for w in self
                .windows
                .iter_mut()
                .flatten()
                .filter(|w| w.space == self.space && !w.minimized)
            {
                let target = w.motion.map_or(w.bounds(), |m| m.to);
                w.y += if self.space > old { 36 } else { -36 };
                w.motion = None;
                w.animate_to(target, duration);
            }
        }
        self.sync_spaces();
        self.focus_next_visible();
        invalidate();
    }
    pub(super) fn switch(&mut self, next: bool, send: bool) {
        self.sync_spaces();
        let n = if next {
            (self.space + 1) % (self.empty + 1)
        } else {
            (self.space + self.empty) % (self.empty + 1)
        };
        self.select_space(n, if send { self.top_visible() } else { None });
    }
    pub(super) fn column_width(&mut self, id: usize, width: usize) {
        let col = self.windows[id].unwrap().column;
        for w in self
            .windows
            .iter_mut()
            .flatten()
            .filter(|w| w.column == col)
        {
            w.percent = width.clamp(30, 100);
        }
    }
    fn navigate(&mut self, key: Key, shift: bool) {
        let Some(i) = self.top_visible() else { return };
        let w = self.windows[i].unwrap();
        if !self.tiling || w.floating {
            return;
        }
        let horizontal = matches!(key, Key::Left | Key::Right);
        let forward = matches!(key, Key::Right | Key::Down);
        let neighbor = self
            .windows
            .iter()
            .enumerate()
            .filter_map(|(j, o)| {
                let other = (*o)?;
                if !self.visible(other)
                    || other.floating
                    || self.output_clip(other) != self.output_clip(w)
                {
                    return None;
                }
                let (a, b) = if horizontal {
                    (w.column, other.column)
                } else {
                    if other.column != w.column {
                        return None;
                    }
                    (i, j)
                };
                (a != b && (b > a) == forward).then_some((a.abs_diff(b), j))
            })
            .min()
            .map(|(_, j)| j);
        if shift && !horizontal {
            if forward {
                if let Some(other) = self
                    .windows
                    .iter()
                    .flatten()
                    .filter(|v| {
                        self.visible(**v)
                            && !v.floating
                            && v.column < w.column
                            && self.output_clip(**v) == self.output_clip(w)
                    })
                    .max_by_key(|v| v.column)
                    .copied()
                {
                    let v = self.windows[i].as_mut().unwrap();
                    v.column = other.column;
                    v.percent = other.percent;
                }
            } else {
                let col = self.next_column();
                self.windows[i].as_mut().unwrap().column = col;
            }
        } else if let Some(j) = neighbor {
            if shift {
                let dest = self.windows[j].unwrap().column;
                for v in self.windows.iter_mut().flatten() {
                    if v.column == w.column {
                        v.column = dest;
                    } else if v.column == dest {
                        v.column = w.column;
                    }
                }
            } else {
                self.focus_index(j);
            }
        }
    }
    /// Keep the association between compact column ordinals and window
    /// slots entirely in the broker. Recompute it when applying a plan.
    pub(super) fn strip(&self, output: usize) -> (scene::Strip, [usize; MAX_WINDOWS]) {
        let mut ids = [0; MAX_WINDOWS];
        let mut strip = scene::Strip::NONE;
        if !self.tiling || self.fullscreen.is_some() { return (strip, ids); }
        let split = display::gpu::split().unwrap_or(self.width);
        let (x, end) = [(0, split), (split, self.width)][output];
        if end <= x { return (strip, ids); }
        let clip = Rect::new(x as i32, 0, end - x, self.height);
        let Some(area) = self.work_area().intersection(clip) else { return (strip, ids) };
        for &id in &self.order[..self.order_len] {
            let Some(w) = self.windows[id] else { continue };
            if !self.visible(w) || w.floating { continue; }
            let r = w.tile.map_or(w.bounds(), |s| s.bounds);
            let center = (r.x + (r.w / 2) as i32).clamp(0, self.width as i32 - 1) as usize;
            if (x..end).contains(&center) {
                ids[strip.count] = id;
                strip.count += 1;
            }
        }
        if strip.count == 0 { return (strip, ids); }
        strip.area = area;
        strip.gap = self.tile_gap;
        strip.margin = self.margin;
        let active = ids[strip.count - 1];
        ids[..strip.count].sort_unstable_by_key(|&i| (self.windows[i].unwrap().column, i));
        let mut last = None;
        let mut column = 0;
        for (i, &id) in ids[..strip.count].iter().enumerate() {
            let w = self.windows[id].unwrap();
            if last.is_some_and(|prev| prev != w.column) { column += 1; }
            last = Some(w.column);
            strip.columns[i] = column;
            strip.widths[i] = w.percent as u8;
            if id == active { strip.focus = i; }
        }
        (strip, ids)
    }

    pub(super) fn retile(&mut self) {
        let work = self.work_area();
        let duration = self.motion_duration();
        if self.fullscreen.is_some() {
            return;
        }
        for w in self.windows.iter_mut().flatten() {
            if !self.tiling || w.floating {
                w.release_tile(work);
            }
        }
        if !self.tiling {
            return;
        }
        for output in 0..2 {
            let (strip, ids) = self.strip(output);
            if strip.count == 0 { continue; }
            let tiles = self.plan().filter(|(request, _)| request.strips[output] == strip)
                .map_or_else(|| strip.tiles(), |(_, plan)| plan.tiles[output]);
            for (&id, bounds) in ids[..strip.count].iter().zip(tiles) {
                let w = self.windows[id].as_mut().unwrap();
                if w.tile.is_none() {
                    w.settle();
                    w.tile = Some(Saved {
                        bounds: w.bounds(),
                        maximized: w.maximized,
                        restore: w.restore,
                    });
                    w.maximized = false;
                }
                if w.motion.map_or(w.bounds(), |m| m.to) != bounds {
                    w.animate_to(bounds, duration);
                }
            }
        }
    }
}

pub(crate) fn gesture(action: voryael_ui::gestures::Gesture) {
    use voryael_ui::gestures::Gesture;
    let mut wm = WM.lock();
    if !wm.initialized
        || LOGGED_OUT.load(Ordering::Acquire)
        || wm.editor.is_some()
        || wm.confirm_action.is_some()
        || wm.search.is_some()
        || wm.context.is_some()
        || wm.display_input_active
        || wm.dragging.is_some()
        || wm.resizing.is_some()
        || wm.browser_buttons != 0
        || start_menu::is_open()
    {
        return;
    }
    match action {
        Gesture::Overview => {
            wm.overview = if wm.overview.is_some() {
                None
            } else {
                Some(wm.top_visible().unwrap_or(MAX_WINDOWS))
            };
            wm.pickup = None;
        }
        _ if wm.overview.is_some() => return,
        Gesture::Workspace(next) => wm.switch(next, false),
        Gesture::Column(next) if wm.fullscreen.is_none() => {
            wm.navigate(if next { Key::Right } else { Key::Left }, false)
        }
        Gesture::Zoom(wider) if wm.tiling && wm.fullscreen.is_none() => {
            if let Some(i) = wm.top_visible() {
                let w = wm.windows[i].unwrap();
                if !w.floating {
                    wm.column_width(
                        i,
                        if wider {
                            w.percent + 8
                        } else {
                            w.percent.saturating_sub(8)
                        },
                    );
                }
            }
        }
        _ => return,
    }
    invalidate();
}

/// Desktop chords run only after modal and login input dispatch.
pub(crate) fn shortcut(e: KeyEvent) -> bool {
    if !e.super_key {
        return false;
    }
    let mut wm = WM.lock();
    if !wm.initialized {
        return false;
    }
    let mut key = match e.key {
        Key::Char(c) => Key::Char(c.to_ascii_lowercase()),
        k => k,
    };
    if let Key::Char(c) = key {
        if !e.alt && !e.ctrl && !e.shift && c != 0 {
            if let Some(action) = wm.prefs.details.shortcuts.iter().position(|&k| k == c) {
                if e.repeat {
                    return true;
                }
                match action {
                    0 => wm.open_search(),
                    1 => wm.open_window(WindowKind::Control),
                    2 => {
                        wm.overview = Some(wm.top_visible().unwrap_or(MAX_WINDOWS));
                        wm.dragging = None;
                        wm.resizing = None;
                    }
                    3 => wm.edit(),
                    4 => wm.open_window(WindowKind::Terminal),
                    5 => wm.open_window(WindowKind::Settings),
                    6 => {
                        if wm.find(WindowKind::Files).is_none() {
                            wm.files.refresh();
                        }
                        wm.open_window(WindowKind::Files);
                    }
                    7 => wm.open_window(WindowKind::Browser),
                    8 | 9 => wm.switch(action == 8, false),
                    10 => {
                        wm.leave_fullscreen();
                        wm.tiling = !wm.tiling;
                    }
                    _ => key = Key::Char(b"vf=-c"[action - 11]),
                }
                if action <= 10 {
                    invalidate();
                    return true;
                }
            }
        }
    }
    match key {
        Key::PageDown | Key::PageUp => wm.switch(key == Key::PageDown, e.shift),
        Key::Char(b'p') => wm.edit(),
        Key::Char(b't') if !e.repeat => {
            wm.leave_fullscreen();
            if let Some(i) = wm.top_visible() {
                let w = wm.windows[i].as_mut().unwrap();
                w.pinned = !w.pinned;
                w.floating = true;
            }
        }
        Key::Char(b'c') => {
            wm.leave_fullscreen();
            if let Some(i) = wm.top_visible() {
                let r = wm.windows[i].unwrap();
                if r.tile.is_none() && !r.maximized {
                    let area = wm.work_area();
                    let target = Rect::new(
                        area.x + (area.w.saturating_sub(r.w) / 2) as i32,
                        area.y + (area.h.saturating_sub(r.h) / 2) as i32,
                        r.w,
                        r.h,
                    );
                    let duration = wm.motion_duration();
                    wm.windows[i].as_mut().unwrap().animate_to(target, duration);
                }
            }
        }
        Key::Enter => wm.open_window(WindowKind::Terminal),
        Key::Char(b'v') => {
            drop(wm);
            if !e.repeat {
                command("float");
            }
            return true;
        }
        Key::Char(b'f') => {
            if e.repeat {
                return true;
            }
            if wm.fullscreen.is_some() {
                wm.leave_fullscreen();
            } else if let Some(i) = wm.top_visible() {
                let app = wm.windows[i].unwrap();
                let bounds = app.tile.map_or(app.bounds(), |t| t.bounds);
                let head = wm.output_at(bounds.x + (bounds.w/2) as i32);
                let r = Rect::new(head.x, -(TITLEBAR_H as i32), head.w, head.h + TITLEBAR_H);
                let w = wm.windows[i].as_mut().unwrap();
                w.settle();
                let old = w.bounds();
                w.set_bounds(r);
                wm.fullscreen = Some((i, old));
            }
        }
        Key::Left | Key::Right | Key::Up | Key::Down => {
            wm.leave_fullscreen();
            wm.navigate(key, e.shift);
        }
        Key::Char(b'-' | b'=' | b'w') => {
            if let Some(i) = wm.top_visible() {
                let p = wm.windows[i].unwrap().percent;
                wm.column_width(
                    i,
                    match key {
                        Key::Char(b'-') => p.saturating_sub(8),
                        Key::Char(b'=') => p + 8,
                        _ if p == 100 => 54,
                        _ => 100,
                    },
                );
            }
        }
        _ => return false,
    }
    invalidate();
    true
}
pub fn command(arg: &str) -> alloc::string::String {
    let mut wm = WM.lock();
    if arg != "status" {
        wm.leave_fullscreen();
    }
    match arg {
        "on" => wm.tiling = true,
        "off" => wm.tiling = false,
        "toggle" => wm.tiling = !wm.tiling,
        "float" if wm.tiling => {
            let area = wm.work_area();
            if let Some(i) = wm.top_visible() {
                let w = wm.windows[i].as_mut().unwrap();
                w.floating = !w.floating;
                if !w.floating {
                    w.pinned = false;
                }
                if w.floating {
                    w.release_tile(area);
                }
            }
        }
        "status" => (),
        "next" => wm.switch(true, false),
        "prev" => wm.switch(false, false),
        _ if arg.starts_with("name ") => {
            let name = arg[5..].trim().as_bytes();
            if name.len() > 12 || !name.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
                return "workspace name: 12 ASCII characters maximum".into();
            }
            let n = wm.space;
            wm.space_names[n].fill(0);
            wm.space_names[n][..name.len()].copy_from_slice(name);
        }
        _ if arg.starts_with("margin ") => match arg[7..].parse::<usize>() {
            Ok(m @ 0..=48) => wm.margin = m,
            _ => return "margin 0..48".into(),
        },
        _ => match arg
            .strip_prefix("gap ")
            .and_then(|v| v.parse::<usize>().ok())
        {
            Some(gap @ 0..=48) => wm.tile_gap = gap,
            _ => return "tile on|off|float|gap 0..48|margin 0..48|next|prev|status".into(),
        },
    }
    #[cfg(feature = "installed-system")]
    { wm = refresh_layout(wm); }
    wm.retile();
    invalidate();
    let tiled = wm
        .windows
        .iter()
        .flatten()
        .filter(|w| wm.visible(**w) && w.tile.is_some())
        .count();
    alloc::format!(
        "Tiling {}, gap {}, {} tiled",
        if wm.tiling { "on" } else { "off" },
        wm.tile_gap,
        tiled
    )
}
