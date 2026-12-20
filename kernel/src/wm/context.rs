//! Desktop-only context actions; shared keyboard and pointer hit geometry.
use super::*;
const ITEMS: [&str; 6] = [
    "Open Terminal",
    "Open Explorer",
    "Settings",
    "About Voryael",
    "Refresh desktop",
    "Desktop style",
];

impl Wm {
    pub(super) fn context_click(&mut self, x: i32, y: i32) {
        let Some((left, top, _)) = self.context.take() else {
            return;
        };
        if let Some(index) = (0..ITEMS.len())
            .find(|&i| Rect::new(left + 6, top + 8 + i as i32 * 30, 208, 28).contains(x, y))
        {
            self.context_action(index);
        }
        invalidate();
    }

    fn context_action(&mut self, index: usize) {
        self.context = None;
        match index {
            0 => self.open_window(WindowKind::Terminal),
            1 => {
                if self.find(WindowKind::Files).is_none() {
                    self.files.refresh();
                }
                self.open_window(WindowKind::Files);
            }
            2 => self.open_window(WindowKind::Settings),
            3 => self.open_window(WindowKind::About),
            5 => self.edit(),
            _ => {}
        }
        invalidate();
    }

    pub(super) fn draw_context(&self, f: &mut [u32], mx: i32, my: i32) {
        let Some((x, y, selected)) = self.context else {
            return;
        };
        self.glass(f, Rect::new(x, y, 220, 196), 12, self.colors.bg);
        for (i, label) in ITEMS.iter().enumerate() {
            let r = Rect::new(x + 6, y + 8 + i as i32 * 30, 208, 28);
            if r.contains(mx, my) || selected == i {
                rounded_rect(
                    f,
                    self.width,
                    self.height,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    5,
                    if mouse::buttons() & mouse::BUTTON_LEFT != 0 {
                        self.colors.selected
                    } else {
                        self.colors.hover
                    },
                );
            }
            if let Some(app) = [Some(0), Some(6), Some(2), Some(3), None, Some(2)][i] {
                self.app_icon(f, self.width, self.height, x + 12, r.y + 4, 20, app);
            }
            draw_text(
                f,
                self.width,
                self.height,
                x + 42,
                r.y + 4,
                x + 212,
                label,
                self.colors.fg,
            );
        }
    }
}

pub fn key(event: KeyEvent) -> bool {
    let mut wm = WM.lock();
    let Some((x, y, i)) = wm.context else {
        return false;
    };
    match event.key {
        Key::Escape => wm.context = None,
        Key::Up => wm.context = Some((x, y, (i + ITEMS.len() - 1) % ITEMS.len())),
        Key::Down => wm.context = Some((x, y, (i + 1) % ITEMS.len())),
        Key::Enter => wm.context_action(i),
        _ => {}
    }
    invalidate();
    true
}
