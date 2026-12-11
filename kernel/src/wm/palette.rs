//! Search and confirmation overlays own input until explicitly dismissed.
use super::*;
use crate::mouse::MouseEvent;

const FILE_LIMIT: usize = 64;
const RESULTS: usize = start_menu::APP_COUNT + settings::PAGES.len() + 2 + FILE_LIMIT;
const ROWS: usize = 6;

#[derive(Clone, Copy)]
enum Item {
    App(usize),
    Page(Page),
    Control,
    #[cfg(feature = "native-run")]
    WebAddress,
    File(usize),
}

pub(super) struct Search {
    query: alloc::boxed::Box<[u8; 2048]>,
    len: usize,
    results: [(u16, Item); RESULTS],
    count: usize,
    selected: usize,
}

impl Search {
    fn new() -> Self {
        Self {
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
        for (i, (name, _)) in start_menu::APPS.iter().enumerate() {
            self.add(name, Item::App(i));
        }
        self.add("Control Center", Item::Control);
        for &(page, name) in settings::PAGES {
            self.add(page.search_name(name), Item::Page(page));
        }
        for (i, (name, _)) in files.iter().take(FILE_LIMIT).enumerate() {
            self.add(name, Item::File(i));
        }
        #[cfg(feature = "native-run")]
        if native_browser::bundled() {
            let query = &self.query[..self.len];
            if (query.starts_with(b"https://") || query.starts_with(b"http://") || query.contains(&b'.'))
                && !query.contains(&b' ') {
                self.results[self.count] = (0, Item::WebAddress);
                self.count += 1;
            }
        }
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
        let w = self
            .width
            .saturating_sub(24)
            .min(if confirm { 360 } else { 516 });
        let h = if confirm { 116 } else { 348 };
        let lift = 8 * (255 - i32::from(self.overlay_light.value())) / 255;
        Rect::new(
            ((self.width - w) / 2) as i32,
            (self.height.saturating_sub(h) / 2) as i32 + lift,
            w,
            h,
        )
    }

    fn catalog_files(&self) -> &[(alloc::string::String, bool)] {
        if self.find(WindowKind::Files).is_some() {
            self.files.searchable_entries()
        } else {
            &[]
        }
    }

    pub(super) fn open_search(&mut self) {
        start_menu::close();
        self.context = None;
        self.dragging = None;
        self.resizing = None;
        let mut search = Search::new();
        search.rank(self.catalog_files());
        self.search = Some(search);
        invalidate();
    }

    fn choose(&mut self, item: Item, _query: &[u8]) -> Action {
        self.search = None;
        invalidate();
        match item {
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
                if let Some(slot) = self.find(WindowKind::Files) {
                    self.open_window(WindowKind::Files);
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
                MUTED,
            );
            for (r, label) in confirm_buttons(panel).iter().zip(["Cancel", "Confirm"]) {
                draw_button(f, w, h, r, label, false, r.contains(mx, my), self.accent);
            }
        } else if let Some(search) = &self.search {
            let panel = self.overlay_panel(false);
            self.card(f, panel.x, panel.y, panel.w, panel.h, "Voryael Search");
            let left = panel.x + 16;
            rounded_rect(f, w, h, left, panel.y + 42, panel.w - 32, 38, 7, SEARCH_BG);
            let query = core::str::from_utf8(&search.query[..search.len]).unwrap_or("");
            draw_text(
                f,
                w,
                h,
                left + 12,
                panel.y + 51,
                panel.right() - 26,
                if query.is_empty() {
                    "Find apps, settings or Explorer entries"
                } else {
                    query
                },
                FG,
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
                    MUTED,
                );
            }
            for i in search.first()..(search.first() + ROWS).min(search.count) {
                let r = row(panel, i - search.first());
                let colors = design::ControlColors::resolve(
                    i == search.selected,
                    r.contains(mx, my),
                    self.accent,
                );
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
                let (kind, name) = match search.results[i].1 {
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
                draw_text(f, w, h, r.x + 10, r.y + 6, r.x + 88, kind, colors.text);
                draw_text(f, w, h, r.x + 90, r.y + 6, r.right() - 8, name, colors.text);
            }
            draw_text(
                f,
                w,
                h,
                left,
                panel.bottom() - 30,
                panel.right() - 12,
                "Up / Down: select     Enter: open     Esc: close",
                MUTED,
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
        Key::Escape => {
            invalidate();
            return Some(Action::None);
        }
        Key::Enter if !e.repeat && search.count != 0 => {
            return Some(wm.choose(search.results[search.selected].1, &search.query[..search.len]))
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
