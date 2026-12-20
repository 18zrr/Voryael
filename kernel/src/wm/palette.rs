//! Search and confirmation overlays own input until explicitly dismissed.
use super::*;
use crate::mouse::MouseEvent;

const FILE_LIMIT: usize = 64;
const RESULTS: usize = start_menu::APP_COUNT + settings::PAGES.len() + 12 + FILE_LIMIT;
const ROWS: usize = 6;

#[derive(Clone, Copy)]
enum Item {
    Edit,
    Session(usize),
    Overview,
    ToggleLayout,
    Calculation(i64),
    App(usize),
    Page(Page),
    Control,
    #[cfg(feature = "native-run")]
    WebAddress,
    File(usize),
}

pub(super) struct Search {
    settings_only: bool,
    query: alloc::boxed::Box<[u8; 2048]>,
    len: usize,
    results: [(u16, Item); RESULTS],
    count: usize,
    selected: usize,
}

impl Search {
    fn new(settings_only: bool) -> Self {
        Self {
            settings_only,
            query: alloc::boxed::Box::new([0; 2048]),
            len: 0,
            results: [(0, Item::Control); RESULTS],
            count: 0,
            selected: 0,
        }
    }

    fn add(&mut self, label: &str, item: Item) {
        if let Some(score) = voryael_ui::search::score(label, &self.query[..self.len]) {
            self.results[self.count] = (score, item);
            self.count += 1;
        }
    }

    fn rank(&mut self, files: &[(alloc::string::String, bool)]) {
        self.count = 0;
        self.selected = 0;
        if self.settings_only {
            for &(page, name) in settings::PAGES {
                let query = &self.query[..self.len];
                let score = core::iter::once(page.search_name(name))
                    .chain(page.keywords().split(" / "))
                    .filter_map(|label| voryael_ui::search::score(label, query))
                    .min();
                if let Some(score) = score {
                    self.results[self.count] = (score, Item::Page(page));
                    self.count += 1;
                }
            }
            self.add("Desktop and panel", Item::Edit);
            self.sort();
            return;
        }
        for (i, (name, _)) in start_menu::APPS.iter().enumerate() {
            self.add(name, Item::App(i));
        }
        self.add("Control Center", Item::Control);
        self.add("Desktop and panel", Item::Edit);
        if self.len != 0 {
            self.add("Workspace overview", Item::Overview);
            self.add("Toggle tiling", Item::ToggleLayout);
            for (i, label) in ["Log out", "Restart", "Shut down"].iter().enumerate() {
                self.add(label, Item::Session(i));
            }
        }
        if let Some(result) = voryael_ui::search::calculate(&self.query[..self.len]) {
            self.results[self.count] = (0, Item::Calculation(result));
            self.count += 1;
        }
        for &(page, name) in settings::PAGES {
            self.add(page.search_name(name), Item::Page(page));
        }
        for (i, (name, _)) in files.iter().take(FILE_LIMIT).enumerate() {
            self.add(name, Item::File(i));
        }
        #[cfg(feature = "native-run")]
        if native_browser::bundled() {
            let query = &self.query[..self.len];
            if (query.starts_with(b"https://")
                || query.starts_with(b"http://")
                || query.contains(&b'.'))
                && !query.contains(&b' ')
            {
                self.results[self.count] = (0, Item::WebAddress);
                self.count += 1;
            }
        }
        self.sort();
    }

    fn sort(&mut self) {
        // Fixed-size, stable insertion sort; no disk reads or heap allocation on input.
        for i in 1..self.count {
            let j = self.results[..i].partition_point(|entry| entry.0 <= self.results[i].0);
            self.results[j..=i].rotate_right(1);
        }
    }

    fn first(&self) -> usize {
        (self.selected + 1).saturating_sub(ROWS)
    }
}

impl Page {
    fn keywords(self) -> &'static str {
        match self {
            Page::System => "Memory / Architecture / Boot / Sampling",
            Page::Dock => "Dock / Position / Glass / Magnification / Pins / Auto hide",
            Page::Display => "Resolution / Adapter / Refresh rate",
            Page::Appearance => "Style / Theme / Accent / Wallpaper / Motion",
            Page::Storage => "Disk / Volume / Free space",
            Page::Devices => "Bluetooth / GPU / Pointer",
            Page::Input => "Keyboard / Mouse",
            Page::Network => "Ethernet / Address / Wi-Fi / DNS",
            Page::About => "Kernel / Version / Computer name",
            #[cfg(feature = "installed-system")]
            Page::Updater => "Updates / Packages / System boot review",
        }
    }

    fn search_name(self, tab: &'static str) -> &'static str {
        if self == Page::Appearance {
            "Appearance"
        } else {
            tab
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Confirmation {
    Session(usize),
    ClearHistory,
}

impl Confirmation {
    fn question(self) -> &'static str {
        match self {
            Self::Session(0) => "Log out of this workspace?",
            Self::Session(1) => "Restart Voryael?",
            Self::Session(_) => "Shut down Voryael?",
            Self::ClearHistory => "Clear notification history?",
        }
    }
}

fn row(panel: Rect, i: usize) -> Rect {
    Rect::new(panel.x + 16, panel.y + 92 + i as i32 * 36, panel.w - 32, 32)
}

fn confirm_buttons(panel: Rect) -> [Rect; 2] {
    [
        Rect::new(panel.x + 16, panel.y + 68, 120, 30),
        Rect::new(panel.right() - 136, panel.y + 68, 120, 30),
    ]
}

impl Wm {
    fn overlay_panel(&self, confirm: bool) -> Rect {
        let screen = self.shell_output();
        let w = screen
            .w
            .saturating_sub(24)
            .min(if confirm { 360 } else { 516 });
        let h = if confirm { 116 } else { 380 };
        let lift = 8 * (255 - i32::from(self.overlay_light.value())) / 255;
        Rect::new(
            screen.x + ((screen.w - w) / 2) as i32,
            (self.height.saturating_sub(h) / 2) as i32 + lift,
            w,
            h,
        )
    }

    fn catalog_files(&self) -> &[(alloc::string::String, bool)] {
        self.files.searchable_entries()
    }

    pub(super) fn open_search(&mut self) {
        self.search_scope(false);
    }

    pub(super) fn search_scope(&mut self, settings_only: bool) {
        start_menu::close();
        self.context = None;
        self.dragging = None;
        self.resizing = None;
        if !settings_only && self.find(WindowKind::Files).is_none() {
            self.files.refresh();
        }
        let mut search = Search::new(settings_only);
        search.rank(self.catalog_files());
        self.search = Some(search);
        invalidate();
    }

    fn choose(&mut self, item: Item, _query: &[u8]) -> Action {
        if let Some(history) = &mut self.search_history {
            if !_query.is_empty() && _query.len() <= 96 && !matches!(item, Item::Session(_)) {
                if let Ok(q) = core::str::from_utf8(_query) {
                    history.retain(|v| v != q);
                    if history.len() == 8 {
                        history.remove(0);
                    }
                    history.push(q.into());
                }
            }
        }
        self.search = None;
        invalidate();
        match item {
            Item::Edit => self.edit(),
            Item::Session(i) => return self.session_action(i),
            Item::ToggleLayout => {
                self.leave_fullscreen();
                self.tiling = !self.tiling;
            }
            Item::Overview => self.overview = Some(self.top_visible().unwrap_or(MAX_WINDOWS)),
            Item::Calculation(_) => {}
            Item::App(i) => return self.launch(i),
            #[cfg(feature = "native-run")]
            Item::WebAddress => {
                self.open_window(WindowKind::Browser);
                let address = core::str::from_utf8(_query).unwrap_or("");
                native_browser::input(native_browser::event::NAVIGATE, 0, 0, 0, address);
            }
            Item::Control => self.open_window(WindowKind::Control),
            Item::Page(page) => {
                self.settings_page = page;
                self.confirm_defaults = false;
                self.display_input_active = false;
                self.open_window(WindowKind::Settings);
                if let Some(i) = self.find(WindowKind::Settings) {
                    self.windows[i].as_mut().unwrap().scroll = 0;
                }
            }
            Item::File(i) => {
                self.open_window(WindowKind::Files);
                if let Some(slot) = self.find(WindowKind::Files) {
                    let w = self.windows[slot].as_mut().unwrap();
                    w.shortcut_help = false;
                    self.files.reveal_result(i, w);
                }
            }
        }
        Action::None
    }

    fn confirmed(&mut self, choice: Confirmation) -> Action {
        self.confirm_action = None;
        invalidate();
        match choice {
            Confirmation::Session(i) => self.finish_session(i),
            Confirmation::ClearHistory => {
                crate::notifications::clear();
                Action::None
            }
        }
    }

    pub(super) fn overlay_pointer(&mut self, e: MouseEvent) -> Option<Action> {
        let confirm = self.confirm_action;
        if confirm.is_none() && self.search.is_none() {
            return None;
        }
        let panel = self.overlay_panel(confirm.is_some());
        if e.kind == mouse::EVENT_BUTTON_DOWN && e.button == mouse::BUTTON_LEFT {
            if let Some(choice) = confirm {
                let [cancel, yes] = confirm_buttons(panel);
                if yes.contains(e.x, e.y) {
                    return Some(self.confirmed(choice));
                }
                if cancel.contains(e.x, e.y) {
                    self.confirm_action = None;
                }
            } else if !panel.contains(e.x, e.y) {
                self.search = None;
            } else if let Some(search) = &self.search {
                for i in search.first()..(search.first() + ROWS).min(search.count) {
                    if row(panel, i - search.first()).contains(e.x, e.y) {
                        let search = self.search.take().unwrap();
                        return Some(self.choose(search.results[i].1, &search.query[..search.len]));
                    }
                }
            }
            invalidate();
        } else if e.kind == mouse::EVENT_WHEEL && panel.contains(e.x, e.y) {
            if let Some(search) = &mut self.search {
                search.selected = search
                    .selected
                    .saturating_add_signed(-(e.scroll as isize))
                    .min(search.count.saturating_sub(1));
                invalidate();
            }
        }
        Some(Action::None)
    }

    pub(super) fn draw_overlay(&self, f: &mut [u32], mx: i32, my: i32) {
        let (w, h) = (self.width, self.height);
        if let Some(choice) = self.confirm_action {
            let panel = self.overlay_panel(true);
            self.card(f, panel.x, panel.y, panel.w, panel.h, choice.question());
            draw_text(
                f,
                w,
                h,
                panel.x + 16,
                panel.y + 39,
                panel.right() - 12,
                "Y: confirm     Esc: cancel",
                self.colors.muted,
            );
            for (r, label) in confirm_buttons(panel).iter().zip(["Cancel", "Confirm"]) {
                draw_button(f, w, h, r, label, false, r.contains(mx, my), self.colors);
            }
        } else if let Some(search) = &self.search {
            let panel = self.overlay_panel(false);
            self.glass(f, panel, 20, self.colors.bg);
            draw_text(
                f,
                w,
                h,
                panel.x + 14,
                panel.y + 12,
                panel.right() - 18,
                if search.settings_only {
                    "Search Settings"
                } else {
                    "Voryael Search"
                },
                self.accent,
            );
            let left = panel.x + 16;
            draw_text(
                f,
                w,
                h,
                panel.x + 223,
                panel.y + 12,
                panel.right() - 10,
                if self.search_history.is_some() {
                    "Ctrl+H Clear   /   PgUp Recall"
                } else {
                    "Ctrl+H   Session history: off"
                },
                self.colors.muted,
            );
            rounded_rect(
                f,
                w,
                h,
                left,
                panel.y + 42,
                panel.w - 32,
                38,
                7,
                self.colors.well,
            );
            let query = core::str::from_utf8(&search.query[..search.len]).unwrap_or("");
            draw_text(
                f,
                w,
                h,
                left + 12,
                panel.y + 51,
                panel.right() - 26,
                if query.is_empty() && search.settings_only {
                    "Find a page or setting"
                } else if query.is_empty() {
                    "Find apps, settings or Explorer entries"
                } else {
                    query
                },
                self.colors.fg,
            );
            if search.count == 0 {
                draw_text(
                    f,
                    w,
                    h,
                    left + 8,
                    panel.y + 100,
                    panel.right() - 24,
                    "No matches",
                    self.colors.muted,
                );
            }
            for i in search.first()..(search.first() + ROWS).min(search.count) {
                let r = row(panel, i - search.first());
                let colors = self
                    .colors
                    .control(i == search.selected, r.contains(mx, my));
                if i == search.selected || r.contains(mx, my) {
                    rounded_rect(
                        f,
                        w,
                        h,
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        design::CONTROL_RADIUS,
                        colors.surface,
                    );
                }
                let result;
                let (kind, name) = match search.results[i].1 {
                    Item::Session(i) => ("SESSION", ["Log out", "Restart", "Shut down"][i]),
                    Item::ToggleLayout => ("ACTION", "Toggle tiling"),
                    Item::Overview => ("ACTION", "Workspace overview"),
                    Item::Edit => ("SETTING", "Desktop and panel"),
                    Item::Calculation(v) => {
                        result = alloc::format!("= {}", v);
                        ("INTEGER", result.as_str())
                    }
                    Item::App(i) => ("APP", start_menu::APPS[i].0),
                    Item::Page(page) => (
                        "SETTING",
                        settings::PAGES
                            .iter()
                            .find(|p| p.0 == page)
                            .map_or("", |p| page.search_name(p.1)),
                    ),
                    Item::Control => ("SYSTEM", "Control Center"),
                    #[cfg(feature = "native-run")]
                    Item::WebAddress => ("BROWSER", query),
                    Item::File(i) => self
                        .catalog_files()
                        .get(i)
                        .map_or(("FILE", ""), |(n, dir)| {
                            (if *dir { "FOLDER" } else { "FILE" }, n.as_str())
                        }),
                };
                draw_text(
                    f,
                    w,
                    h,
                    r.x + 10,
                    r.y + 6,
                    r.x + 98,
                    kind,
                    if i == search.selected {
                        self.accent
                    } else {
                        self.colors.muted
                    },
                );
                let icon = match search.results[i].1 {
                    Item::App(app) => Some(app),
                    Item::File(_) => Some(6),
                    Item::Page(_) | Item::Edit => Some(2),
                    #[cfg(feature = "native-run")]
                    Item::WebAddress => Some(5),
                    _ => None,
                };
                if let Some(icon) = icon {
                    self.app_icon(f, w, h, r.right() - 32, r.y + 4, 24, icon);
                }
                draw_text(
                    f,
                    w,
                    h,
                    r.x + 104,
                    r.y + 6,
                    r.right() - 38,
                    name,
                    colors.text,
                );
            }
            if search.selected < search.count {
                let preview = match search.results[search.selected].1 {
                    Item::File(i) => self.files.search_preview(i).unwrap_or_default(),
                    Item::Page(page) if search.settings_only => page.keywords().into(),
                    Item::Page(page) => alloc::format!(
                        "Settings   /   {}",
                        settings::PAGES
                            .iter()
                            .find(|p| p.0 == page)
                            .map_or("", |p| page.search_name(p.1))
                    ),
                    Item::App(id) => {
                        let running = self
                            .windows
                            .iter()
                            .flatten()
                            .find(|w| w.kind != WindowKind::Control && w.kind.icon() == id);
                        if let Some(w) = running {
                            alloc::format!(
                                "{}   /   Workspace {}{}",
                                w.kind.title(),
                                w.space + 1,
                                if w.minimized { "   /   Minimized" } else { "" }
                            )
                        } else {
                            alloc::format!("Open   /   {}", start_menu::APPS[id].0)
                        }
                    }
                    Item::Edit => "Appearance, panels, motion and shortcuts".into(),
                    Item::Control => "Quick controls and notification history".into(),
                    Item::Overview => {
                        alloc::format!("{} windows   /   {} workspaces", self.order_len, self.empty)
                    }
                    Item::ToggleLayout => if self.tiling {
                        "Switch to floating"
                    } else {
                        "Switch to tiling"
                    }
                    .into(),
                    Item::Session(_) => "Confirmation required".into(),
                    Item::Calculation(_) => "Integer calculation".into(),
                    #[cfg(feature = "native-run")]
                    Item::WebAddress => "Navigate in Browser".into(),
                };
                fill(
                    f,
                    w,
                    h,
                    left,
                    panel.bottom() - 69,
                    panel.w - 32,
                    1,
                    self.colors.line,
                );
                draw_text(
                    f,
                    w,
                    h,
                    left,
                    panel.bottom() - 60,
                    panel.right() - 18,
                    &preview,
                    self.accent,
                );
            }
            draw_text(
                f,
                w,
                h,
                left,
                panel.bottom() - 30,
                panel.right() - 12,
                "Up / Down: select     Enter: open     Esc: close",
                self.colors.muted,
            );
        }
    }
}

/// Dispatch global shortcuts and modal input before any underlying app sees it.
pub fn overlay_key(e: KeyEvent) -> Option<Action> {
    let mut wm = WM.lock();
    if !wm.initialized {
        return None;
    }
    if let Some(choice) = wm.confirm_action {
        match e.key {
            Key::Char(b'y' | b'Y') if !e.repeat => return Some(wm.confirmed(choice)),
            Key::Escape | Key::Char(b'n' | b'N') => {
                wm.confirm_action = None;
                invalidate();
            }
            _ => {}
        }
        return Some(Action::None);
    }
    if wm.edit_key(e) {
        return Some(Action::None);
    }
    if wm.overview_key(e) {
        return Some(Action::None);
    }
    if let Some(action)=wm.dock_key(e){return Some(action);}
    if let Some(action) = wm.control_key(e) {
        return Some(action);
    }
    if e.ctrl
        && e.key == Key::Char(b'f')
        && wm.settings_focused()
        && wm.search.is_none()
        && !wm.display_input_active
    {
        wm.search_scope(true);
        return Some(Action::None);
    }
    if e.key == Key::SuperTap {
        wm.toggle_menu();
        return Some(Action::None);
    }
    if e.super_key && e.key == Key::Char(b' ') {
        if wm.search.is_none() {
            wm.open_search();
        }
        return Some(Action::None);
    }
    let mut search = wm.search.take()?;
    match e.key {
        Key::Char(b'h') if e.ctrl && !e.repeat => {
            wm.search_history = if wm.search_history.is_some() {
                None
            } else {
                Some(Vec::new())
            };
        }
        Key::PageUp => {
            if let Some(history) = wm.search_history.as_ref().filter(|h| !h.is_empty()) {
                let index = history
                    .iter()
                    .position(|q| q.as_bytes() == &search.query[..search.len])
                    .unwrap_or(history.len());
                let q = history[(index + history.len() - 1) % history.len()].as_bytes();
                search.query[..q.len()].copy_from_slice(q);
                search.len = q.len();
                search.rank(wm.catalog_files());
            }
        }
        Key::Escape => {
            invalidate();
            return Some(Action::None);
        }
        Key::Enter if !e.repeat && search.count != 0 => {
            return Some(wm.choose(
                search.results[search.selected].1,
                &search.query[..search.len],
            ))
        }
        Key::Up => search.selected = search.selected.saturating_sub(1),
        Key::Down => search.selected = (search.selected + 1).min(search.count.saturating_sub(1)),
        Key::Backspace => {
            search.len = search.len.saturating_sub(1);
            search.rank(wm.catalog_files());
        }
        Key::Char(c @ 32..=126) if !e.ctrl && !e.alt && search.len < search.query.len() => {
            search.query[search.len] = c;
            search.len += 1;
            search.rank(wm.catalog_files());
        }
        _ => {}
    }
    wm.search = Some(search);
    invalidate();
    Some(Action::None)
}
