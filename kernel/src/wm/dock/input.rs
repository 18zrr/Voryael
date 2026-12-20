//! Noctalia-style click, press/drag and menu routing. Use app IDs for
//! captures so a disappearing window never redirects a click to a neighbor.
use super::*;
use crate::mouse::{
    MouseEvent, BUTTON_LEFT as LEFT, BUTTON_RIGHT as RIGHT, EVENT_BUTTON_DOWN as DOWN,
    EVENT_BUTTON_UP as UP, EVENT_MOVE as MOVE,
};

#[derive(Clone, Copy)]
pub(super) struct Press {
    pub id: u8,
    x: i32,
    y: i32,
    pub drag: bool,
}
#[derive(Clone, Copy)]
pub(super) struct Popup {
    pub id: u8,
    pub row: usize,
    pub bounds: Rect,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Command {
    Activate,
    New,
    Window(usize),
    Toggle(usize),
    Close(usize),
    CloseAll,
    Pin,
    Settings,
}
pub(super) const ROW: i32 = 30;
impl Dock {
    pub(super) fn over_preview(&self, x: i32, y: i32) -> bool {
        if self.hover.is_none() || self.preview.value() == 0 || self.hint.w == 0 {
            return false;
        }
        let r = self.hint;
        if r.contains(x, y) {
            return true;
        }
        let Some(id) = self.hover else { return false };
        let cell = self.layout.apps[id as usize];
        match self.layout.edge {
            0 | 1 if x >= cell.x && x < cell.right() => {
                y >= cell.bottom().min(r.bottom()) && y < cell.y.max(r.y)
            }
            2 | 3 if y >= cell.y && y < cell.bottom() => {
                x >= cell.right().min(r.right()) && x < cell.x.max(r.x)
            }
            _ => false,
        }
    }
    pub(super) fn popup_position(&self) -> Option<Rect> {
        let mut r = self.popup.or(self.dismissing)?.bounds;
        let offset = (255 - self.popup_fade.value() as i32) * 6 / 255;
        match self.layout.edge {
            0 => r.y += offset,
            1 => r.y -= offset,
            2 => r.x -= offset,
            _ => r.x += offset,
        }
        Some(r)
    }
}
impl Wm {
    pub(super) fn popup_rect(&self, id: u8, width: usize, height: usize) -> Rect {
        let output = self.dock_output();
        let p = self.bar.layout;
        let r = p.apps[id as usize];
        let x = r.x + (r.w as i32 - width as i32) / 2;
        let y = r.y + (r.h as i32 - height as i32) / 2;
        let (x, y) = match p.edge {
            0 => (x, r.y.min(p.panel.y) - height as i32 - 5),
            1 => (x, r.bottom().max(p.panel.bottom()) + 5),
            2 => (r.right().max(p.panel.right()) + 5, y),
            _ => (r.x.min(p.panel.x) - width as i32 - 5, y),
        };
        Rect::new(
            x.clamp(
                output.x + 4,
                (output.right() - width as i32 - 4).max(output.x + 4),
            ),
            y.clamp(4, (output.bottom() - height as i32 - 4).max(4)),
            width,
            height,
        )
    }
    pub(super) fn commands(&self, id: u8) -> impl Iterator<Item = Command> + '_ {
        let group = self.dock_groups()[id as usize];
        let windows = self.order[..self.order_len]
            .iter()
            .rev()
            .copied()
            .filter(move |&i| group.windows & (1 << i) != 0);
        let first = windows.clone().next();
        core::iter::once(Command::Activate)
            .chain((id == 6).then_some(Command::New))
            .chain(windows.map(Command::Window))
            .chain(first.map(Command::Toggle))
            .chain(first.map(Command::Close))
            .chain((group.windows.count_ones() > 1).then_some(Command::CloseAll))
            .chain([Command::Pin, Command::Settings])
    }
    fn dock_menu(&mut self, id: u8) {
        let h = self.commands(id).count() * ROW as usize + 12;
        self.bar.popup = Some(Popup {
            id,
            row: 0,
            bounds: self.popup_rect(id, 236, h),
        });
        self.bar.dismissing = None;
        self.bar.popup_fade = Transition::OFF;
        self.bar.preview = Transition::OFF;
        invalidate();
    }
    pub(in crate::wm) fn dock_minimize(&mut self, i: usize) {
        if self.fullscreen.is_some_and(|(slot, _)| slot == i) {
            self.leave_fullscreen();
        }
        self.depart(i, true);
        if let Some(w) = &mut self.windows[i] {
            w.minimized = true;
        }
        self.focus_next_visible();
        invalidate();
    }
    fn dock_focus(&mut self, i: usize) {
        self.restore_window(i);
        self.focus_index(i);
        invalidate();
    }
    pub(in crate::wm) fn activate_item(&mut self, id: u8) -> Action {
        let g = self.dock_groups()[id as usize];
        let active = self.top_visible();
        if let Some(i) = g.next(active, &self.order[..self.order_len]) {
            start_menu::launched(id as usize);
            if active == Some(i) {
                self.dock_minimize(i)
            } else {
                self.dock_focus(i)
            }
        } else if id == 6 && self.primary_files.is_some() {
            // A filtered-out Explorer on another desktop should not pull
            // the user away from their current workspace.
            start_menu::launched(6);
            self.new_explorer();
        } else if id == 0 {
            // Dock Terminal and Super+Enter address the interactive shell.
            // Launchpad's installed Terminal remains a separate CPL3 program.
            start_menu::launched(0);
            self.open_window(WindowKind::Terminal);
        } else {
            return self.launch(id as usize);
        }
        Action::None
    }
    pub(in crate::wm) fn toggle_pin(&mut self, id: u8) {
        let pins = &mut self.prefs.dock.pins;
        if pins.ids().contains(&id) {
            pins.remove(id)
        } else {
            pins.insert(id, CAP)
        }
        start_menu::update_pins(*pins);
        self.save_preferences();
        invalidate();
    }
    fn dock_action(&mut self, id: u8, command: Command) -> Action {
        self.bar.popup = None;
        self.bar.keyboard = None;
        invalidate();
        match command {
            Command::Activate => return self.activate_item(id),
            Command::Window(i) => self.dock_focus(i),
            Command::Toggle(i) => {
                if self.windows[i].is_some_and(|w| w.minimized) {
                    self.dock_focus(i)
                } else {
                    self.dock_minimize(i)
                }
            }
            Command::New => self.new_explorer(),
            Command::Close(i) => self.close_window(i),
            Command::CloseAll => {
                let mask = self.dock_groups()[id as usize].windows;
                for i in 0..MAX_WINDOWS {
                    if mask & (1 << i) != 0 {
                        self.close_window(i);
                        if self.windows[i].is_some() {
                            break;
                        }
                    }
                }
            }
            Command::Pin => self.toggle_pin(id),
            Command::Settings => {
                self.settings_page = Page::Dock;
                self.open_window(WindowKind::Settings);
                if let Some(i) = self.find(WindowKind::Settings) {
                    self.windows[i].as_mut().unwrap().scroll = 0;
                }
            }
        }
        Action::None
    }
    pub(in crate::wm) fn dock_pointer(&mut self, e: MouseEvent) -> Option<Action> {
        if self.dragging.is_some()
            || self.resizing.is_some()
            || self.widget_drag.is_some()
            || self.context.is_some()
            || start_menu::is_open()
            || self.browser_buttons != 0
        {
            return None;
        }
        let (x, y) = (e.x, e.y);
        let layout = self.bar.layout;
        if let Some(menu) = self.bar.popup {
            let bounds = self.bar.popup_position()?;
            let row = (y - bounds.y - 6).div_euclid(ROW) as usize;
            let command = self.commands(menu.id).nth(row);
            if e.kind == DOWN {
                if bounds.contains(x, y) && e.button == LEFT {
                    if let Some(command) = command {
                        return Some(self.dock_action(menu.id, command));
                    }
                }
                self.bar.dismissing = self.bar.popup.take();
                self.bar.keyboard = None;
                invalidate();
            } else if e.kind == MOVE && bounds.contains(x, y) && command.is_some() {
                self.bar.popup.as_mut().unwrap().row = row;
                invalidate();
            }
            return Some(Action::None);
        }
        if e.kind == DOWN || e.kind == MOVE {
            self.bar.keyboard = None;
        }
        if let Some(mut press) = self.bar.press {
            if e.kind == MOVE && (x.abs_diff(press.x) + y.abs_diff(press.y) > 5) {
                press.drag = true;
                self.bar.press = Some(press);
                invalidate();
            } else if e.kind == UP && e.button == LEFT {
                self.bar.press = None;
                invalidate();
                if press.drag {
                    let r = self.bar.rest.panel;
                    if Rect::new(r.x - 12, r.y - 12, r.w + 24, r.h + 24).contains(x, y) {
                        let pins = &mut self.prefs.dock.pins;
                        let index = self.bar.rest.boundary(*pins, x, y);
                        pins.insert(press.id, index);
                        self.save_preferences();
                    }
                } else if layout.item(x, y) == Some(press.id)
                    || (x.abs_diff(press.x) + y.abs_diff(press.y) <= 5)
                {
                    return Some(self.activate_item(press.id));
                }
            }
            return Some(Action::None);
        }
        if self.bar.over_preview(x, y) && self.bar.hint.contains(x, y) {
            if e.kind == DOWN {
                if let Some(id) = self.bar.hover {
                    if e.button == RIGHT {
                        self.dock_menu(id);
                    } else if let Some(i) = self.preview_target(id, x, y) {
                        self.dock_focus(i);
                    }
                }
            }
            return Some(Action::None);
        }
        if let Some(id) = layout.item(x, y) {
            if e.kind == DOWN {
                match e.button {
                    LEFT => {
                        self.bar.press = Some(Press {
                            id,
                            x,
                            y,
                            drag: false,
                        })
                    }
                    RIGHT => self.dock_menu(id),
                    mouse::BUTTON_MIDDLE if id == 6 => self.new_explorer(),
                    _ => {}
                }
                invalidate();
            }
            return Some(Action::None);
        }
        if e.kind == DOWN && e.button == RIGHT && layout.panel.contains(x, y) {
            self.edit_dock(0);
            return Some(Action::None);
        }
        None
    }
    pub(in crate::wm) fn dock_key(&mut self, e: KeyEvent) -> Option<Action> {
        if e.key == Key::Escape && self.bar.press.take().is_some() {
            invalidate();
            return Some(Action::None);
        }
        if let Some(menu) = self.bar.popup {
            let n = self.commands(menu.id).count();
            match e.key {
                Key::Up | Key::Down | Key::Tab => {
                    self.bar.popup.as_mut().unwrap().row = (menu.row
                        + if e.key == Key::Up || e.shift {
                            n - 1
                        } else {
                            1
                        })
                        % n
                }
                Key::Enter if !e.repeat => {
                    let command = self.commands(menu.id).nth(menu.row);
                    if let Some(command) = command {
                        return Some(self.dock_action(menu.id, command));
                    }
                }
                Key::Escape => {
                    self.bar.dismissing = self.bar.popup.take();
                    self.bar.keyboard = None;
                }
                _ => {}
            }
        } else if let Some(id) = self.bar.keyboard {
            let ids = self.bar.order.ids();
            let n = ids.len();
            let i = ids.iter().position(|&a| a == id).unwrap_or(0);
            match e.key {
                Key::Left | Key::Right | Key::Up | Key::Down | Key::Tab if n > 0 => {
                    let j = (i + if matches!(e.key, Key::Left | Key::Up) || e.shift {
                        n - 1
                    } else {
                        1
                    }) % n;
                    if e.ctrl
                        && i < self.prefs.dock.pins.ids().len()
                        && j < self.prefs.dock.pins.ids().len()
                    {
                        self.prefs.dock.pins.0.swap(i, j);
                        self.save_preferences();
                    } else {
                        self.bar.keyboard = Some(ids[j]);
                    }
                }
                Key::Char(b' ') => self.dock_menu(id),
                Key::Enter if !e.repeat => return Some(self.dock_action(id, Command::Activate)),
                _ => self.bar.keyboard = None,
            }
        } else if e.key == Key::F(6)
            && !e.repeat
            && self.prefs.placement.dock
            && self.fullscreen.is_none()
            && !start_menu::is_open()
            && self.search.is_none()
        {
            self.bar.keyboard = self.bar.order.ids().first().copied();
        } else {
            return None;
        }
        invalidate();
        Some(Action::None)
    }
}
