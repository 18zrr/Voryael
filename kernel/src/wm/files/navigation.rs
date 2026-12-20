//! Directory tabs and bounded navigation history. Resolve a destination
//! before changing the active location, including when retracing history.
use super::*;

pub(super) enum Place<'a> {
    Heading,
    Path(&'a str),
    Child(&'a str),
}

pub(super) struct Tab {
    pub(super) dir: String,
    pub(super) query: String,
    pub(super) view: prefs::ExplorerView,
    back: Vec<String>,
    forward: Vec<String>,
    selection: usize,
    pub(super) first_row: usize,
}

impl Tab {
    pub(super) const fn new() -> Self {
        Self {
            dir: String::new(),
            query: String::new(),
            view: prefs::ExplorerView::DEFAULT,
            back: Vec::new(),
            forward: Vec::new(),
            selection: 0,
            first_row: 0,
        }
    }
}

fn remember(history: &mut Vec<String>, location: String) {
    if history.len() == 32 {
        history.remove(0);
    }
    history.push(location);
}

impl Files {
    pub(super) fn set_listing(&mut self, mut entries: Vec<(String, bool)>) {
        self.read_failed = false;
        let query = self.tab.query.as_bytes();
        if !query.is_empty() {
            entries.retain(|(name, _)| {
                name.as_bytes()
                    .windows(query.len())
                    .any(|s| s.eq_ignore_ascii_case(query))
            });
        }
        entries.sort_unstable_by(|a, b| {
            let names = a.0.cmp(&b.0);
            if self.tab.view.by_kind {
                let kind = a.1.cmp(&b.1).then_with(|| Kind::of(&a.0, a.1).label().cmp(Kind::of(&b.0, b.1).label()));
                (if self.tab.view.descending { kind.reverse() } else { kind }).then(names)
            } else {
                b.1.cmp(&a.1).then(if self.tab.view.descending { names.reverse() } else { names })
            }
        });
        self.entries = entries;
        self.status = if query.is_empty() {
            let folders = self.entries.iter().filter(|(_, folder)| *folder).count();
            let files = self.entries.len() - folders;
            format!("{folders} {}  /  {files} {}", if folders == 1 { "folder" } else { "folders" },
                if files == 1 { "file" } else { "files" })
        } else {
            format!(
                "Find: {} | {} matches | Esc: clear",
                self.tab.query,
                self.entries.len()
            )
        };
    }

    fn change_dir(&mut self, path: String) -> Option<String> {
        match volume(|fs| fs.list(&path)) {
            Ok(entries) => {
                self.marked.clear();
                let previous = core::mem::replace(&mut self.tab.dir, path);
                self.tab.query.clear();
                self.selected = 0;
                self.tab.first_row = 0;
                self.set_listing(entries);
                Some(previous)
            }
            Err(e) => {
                self.status = format!("Cannot open folder: {e}");
                None
            }
        }
    }

    pub(super) fn navigate(&mut self, path: String) {
        if path == self.tab.dir {
            return;
        }
        if let Some(old) = self.change_dir(path) {
            remember(&mut self.tab.back, old);
            self.tab.forward.clear();
        }
    }

    pub(super) fn travel(&mut self, forward: bool) {
        let history = if forward {
            &self.tab.forward
        } else {
            &self.tab.back
        };
        let Some(path) = history.last().cloned() else {
            return;
        };
        if let Some(old) = self.change_dir(path) {
            if forward {
                self.tab.forward.pop();
                remember(&mut self.tab.back, old);
            } else {
                self.tab.back.pop();
                remember(&mut self.tab.forward, old);
            }
        }
    }

    pub(super) fn search(&mut self) {
        self.mode = Mode::Search;
        self.input.clone_from(&self.tab.query);
    }

    pub(super) fn clear_search(&mut self) {
        self.tab.query.clear();
        self.refresh();
    }

    pub(super) fn open_location(&mut self) {
        self.mode = Mode::Browse;
        if self.input.is_empty() { return; }
        let mut path = if self.input.starts_with('/') { String::new() } else { self.tab.dir.clone() };
        for part in self.input.split('/') {
            match part {
                "" | "." => {}
                ".." => path.truncate(path.rfind('/').unwrap_or(0)),
                name => { path.push('/'); path.push_str(name); }
            }
        }
        if path == self.tab.dir { self.clear_search(); } else { self.navigate(path); }
    }

    fn switch_tab(&mut self, slot: usize) {
        if let Some(new) = self.other_tabs[slot].take() {
            self.tab.selection = self.selected;
            self.other_tabs[self.slot] = Some(core::mem::replace(&mut self.tab, new));
            self.slot = slot;
            self.selected = self.tab.selection;
            self.entries.clear();
            self.refresh();
        }
    }

    pub(super) fn new_tab(&mut self) {
        let Some(i) = (0..4).find(|&i| i != self.slot && self.other_tabs[i].is_none()) else {
            self.status = "Four tabs are already open".into();
            return;
        };
        self.open_slot(i);
    }

    fn open_slot(&mut self, i: usize) {
        let mut tab = Tab::new();
        tab.view = self.tab.view;
        tab.dir.clone_from(&self.tab.dir);
        self.other_tabs[i] = Some(tab);
        self.switch_tab(i);
    }

    pub(super) fn next_tab(&mut self, back: bool) {
        for offset in 1..4 {
            let i = if back {
                (self.slot + 4 - offset) % 4
            } else {
                (self.slot + offset) % 4
            };
            if self.other_tabs[i].is_some() {
                self.switch_tab(i);
                return;
            }
        }
    }

    pub(super) fn close_tab(&mut self) {
        let old = self.slot;
        self.next_tab(true);
        if self.slot != old {
            self.other_tabs[old] = None;
        }
    }

    fn nav_rect(window: &Window, row: usize, index: usize, columns: usize) -> Rect {
        let width = (window.w - 24) / columns;
        Rect::new(
            window.x + 12 + (index * width) as i32,
            window.y + (TITLEBAR_H + 6 + row * 31) as i32,
            width - 3,
            26,
        )
    }

    // Pack open tabs in slot order, then leave a single add button at the end.
    fn tab_strip(&self, w: &Window, mut visit: impl FnMut(Rect, Option<usize>, &str)) {
        let count = 1 + self.other_tabs.iter().flatten().count();
        let width = ((w.w - 24 - if count < 4 { 36 } else { 0 }) / count).min(164);
        let mut x = w.x + 12;
        let y = w.y + TITLEBAR_H as i32 + 6;
        for i in 0..4 {
            let tab = if i == self.slot { Some(&self.tab) } else { self.other_tabs[i].as_ref() };
            if let Some(tab) = tab {
                let label = tab.dir.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or("Home");
                visit(Rect::new(x, y, width-4, 26), Some(i), label);
                x += width as i32;
            }
        }
        if count < 4 {
            visit(Rect::new(x, y, 32, 26), None, "+");
        }
    }

    fn address(w: &Window) -> Rect {
        Rect::new(w.x+12, w.y+TITLEBAR_H as i32+68, w.w-24, 26)
    }

    // Visit visible breadcrumb targets from leaf to root. Painting and input
    // use identical clipping, including at the narrowest window size.
    fn crumbs(&self, w: &Window, mut visit: impl FnMut(Rect, &str, &str)) {
        let bar = Self::address(w);
        let root = Rect::new(bar.x, bar.y, 88, bar.h);
        visit(root, crate::fs::account_label(), "");
        let mut right = (root.right() + self.tab.dir.split('/').filter(|s| !s.is_empty())
            .map(|s| ui_art::text_width(s) + 22).sum::<i32>()).min(bar.right()-48);
        let mut path = self.tab.dir.as_str();
        while let Some((parent, name)) = path.rsplit_once('/') {
            let available = right - root.right() - 4;
            if available < 30 {
                break;
            }
            let width = (ui_art::text_width(name) + 18).min(available) as usize;
            let rect = Rect::new(right - width as i32, root.y, width, 26);
            visit(rect, name, path);
            right = rect.x - 4;
            path = parent;
        }
    }

    pub(super) fn navigation_click(&mut self, w: &Window, x: i32, y: i32) -> bool {
        let mut tab_hit = None;
        self.tab_strip(w, |r, slot, _| if r.contains(x,y) { tab_hit = Some(slot); });
        if let Some(slot) = tab_hit {
            match slot {
                Some(i) => self.switch_tab(i),
                None => self.new_tab(),
            }
            return true;
        }
        for i in 0..5 {
            if Self::nav_rect(w, 1, i, 5).contains(x, y) {
                match i {
                    0 => self.travel(false),
                    1 => self.travel(true),
                    2 if !self.tab.query.is_empty() => self.clear_search(),
                    2 => self.search(),
                    3 => self.tab.view.grid = !self.tab.view.grid,
                    _ => self.close_tab(),
                }
                return true;
            }
        }
        let mut target = None;
        self.crumbs(w, |r, _, path| {
            if r.contains(x, y) {
                target = Some(path.to_string());
            }
        });
        if let Some(path) = target {
            self.navigate(path);
            return true;
        }
        if Self::address(w).contains(x, y) {
            self.input.clear();
            self.mode = Mode::Location;
            return true;
        }
        false
    }

    pub(super) fn draw_navigation(&self, f: &mut [u32], stride: usize, h: usize, w: &Window, palette: design::Colors) {
        let accent = palette.accent;
        let (mx, my) = mouse::position();
        self.tab_strip(w, |r, slot, label| {
            let current = slot == Some(self.slot);
            let surface = if current { blend(palette.panel, accent, 35) }
                else if r.contains(mx,my) { palette.hover } else { palette.panel };
            rounded_rect(f, stride, h, r.x, r.y, r.w, r.h, 7, surface);
            if current { fill(f,stride,h,r.x+6,r.bottom()-2,r.w-12,2,accent); }
            draw_text(f, stride, h, r.x+10, r.y+3, r.right()-5, label, if current { palette.fg } else { palette.muted });
        });
        for (i, label) in [
            "Back",
            "Forward",
            if self.tab.query.is_empty() { "Find" } else { "Clear" },
            if self.tab.view.grid { "List" } else { "Grid" },
            "Close",
        ]
        .iter()
        .enumerate()
        {
            let r = Self::nav_rect(w, 1, i, 5);
            let unavailable = match i {
                0 => self.tab.back.is_empty(),
                1 => self.tab.forward.is_empty(),
                4 => self.other_tabs.iter().all(Option::is_none),
                _ => false,
            };
            if unavailable {
                draw_text_centered(f, stride, h, r.x+r.w as i32/2, r.y+4, label, palette.muted);
                continue;
            }
            draw_button(
                f,
                stride,
                h,
                &r,
                label,
                i == 2 && !self.tab.query.is_empty(),
                r.contains(mx, my),
                palette,
            );
        }
        let bar = Self::address(w);
        let editing = matches!(self.mode, Mode::Search | Mode::Location);
        voryael_ui::paint::panel(f,stride,bar,7,if editing { accent } else { palette.line }, palette.well);
        if editing {
            let label = if self.mode == Mode::Search { "Find:" } else { "Path:" };
            draw_text(f,stride,h,bar.x+8,bar.y+3,bar.right(),label,accent);
            let start = bar.x + 16 + ui_art::text_width(label);
            let mut field = self.input.as_str();
            let mut width = ui_art::text_width(field);
            for c in self.input.chars() {
                if start + width < bar.right() - 8 { break; }
                width -= ui_art::text_width(&field[..c.len_utf8()]);
                field = &field[c.len_utf8()..];
            }
            draw_text(f,stride,h,start,bar.y+3,bar.right()-5,field,palette.fg);
            fill(f,stride,h,start+width+1,bar.y+6,1,14,accent);
            return;
        }
        self.crumbs(w, |r, label, path| {
            let current = path == self.tab.dir;
            if current || r.contains(mx,my) {
                rounded_rect(f,stride,h,r.x+2,r.y+2,r.w-4,r.h-4,5,
                    if current { blend(palette.well,accent,27) } else { palette.hover });
            }
            draw_text(f,stride,h,r.x+7,r.y+3,r.right()-4,label,if current { palette.fg } else { palette.muted });
        });
        draw_text(f,stride,h,bar.right()-40,bar.y+3,bar.right()-4,"Path",accent);
    }

    pub(super) fn pane(&self, w: &Window) -> Window {
        if self.sidebar_enabled && w.w >= 700 && matches!(self.mode, Mode::Browse | Mode::Search | Mode::Location) {
            Window {
                x: w.x + 132,
                w: w.w - 132,
                ..*w
            }
        } else {
            *w
        }
    }

    pub(super) fn sidebar(&self, w: &Window, mut visit: impl FnMut(Rect, &str, Place<'_>)) {
        if self.pane(w).x == w.x {
            return;
        }
        let rect = |i: usize| {
            Rect::new(
                w.x + 8,
                w.y + TITLEBAR_H as i32 + 42 + i as i32 * 32,
                122,
                28,
            )
        };
        visit(rect(0), crate::fs::account_label(), Place::Path(""));
        let max_rows = w.h.saturating_sub(TITLEBAR_H + 96) / 32;
        let mut row = 1;
        if max_rows >= 2 && self.entries.iter().any(|(_, folder)| *folder) {
            visit(rect(row), "Folders", Place::Heading);
            row += 1;
            for (name, _) in self.entries.iter().filter(|(_, folder)| *folder).take(6) {
                if row > max_rows { break; }
                visit(rect(row), name, Place::Child(name));
                row += 1;
            }
        }
        let recent = self.tab.back.iter().enumerate().rev().filter(|(i, path)| {
            !path.is_empty() && *path != &self.tab.dir && !self.tab.back[i+1..].contains(path)
        });
        for (i, (_, path)) in recent.take(6).enumerate() {
            if i == 0 {
                if row >= max_rows { break; }
                visit(rect(row), "Recent", Place::Heading);
                row += 1;
            }
            if row > max_rows { break; }
            visit(rect(row), path.rsplit('/').next().unwrap_or(path), Place::Path(path));
            row += 1;
        }
    }
}
