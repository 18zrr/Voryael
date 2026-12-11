use crate::{input, screen::*, sdk};
use alloc::{format, string::String, vec::Vec};

struct Tab {
    text: String,
    cursor: usize,
    undo: Option<(String, usize)>,
    dirty: bool,
}
impl Tab {
    fn prev(&self) -> usize {
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }
    fn next(&self) -> usize {
        self.cursor
            + self.text[self.cursor..]
                .chars()
                .next()
                .map_or(0, char::len_utf8)
    }
    fn remember(&mut self) {
        self.undo = Some((self.text.clone(), self.cursor));
        self.dirty = true;
    }
    fn line_bounds(&self) -> (usize, usize) {
        let start = self.text[..self.cursor].rfind('\n').map_or(0, |i| i + 1);
        let end = self.text[self.cursor..]
            .find('\n')
            .map_or(self.text.len(), |i| i + self.cursor);
        (start, end)
    }
    fn vertical(&mut self, down: bool) {
        let (start, end) = self.line_bounds();
        let col = self.text[start..self.cursor].chars().count();
        let (left, right) = if down {
            if end == self.text.len() {
                return;
            }
            let left = end + 1;
            (
                left,
                self.text[left..]
                    .find('\n')
                    .map_or(self.text.len(), |i| i + left),
            )
        } else {
            if start == 0 {
                return;
            }
            (
                self.text[..start - 1].rfind('\n').map_or(0, |i| i + 1),
                start - 1,
            )
        };
        self.cursor = self.text[left..right]
            .char_indices()
            .nth(col)
            .map_or(right, |(i, _)| left + i);
    }
}
#[no_mangle]
pub extern "C" fn code_main() -> i32 {
    let mut tabs = Vec::new();
    for i in 0..sdk::documents() {
        let Ok(bytes) = input(Some(i), 65536) else {
            return 1;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            sdk::write(b"Code requires UTF-8\n");
            return 1;
        };
        tabs.push(Tab {
            text,
            cursor: 0,
            undo: None,
            dirty: false,
        });
    }
    if tabs.is_empty() {
        return 1;
    }
    let mut screen = Screen::new();
    let mut active = 0;
    let mut query = String::new();
    let mut searching = false;
    let mut status = "^S save  ^Z undo  ^F find  Tab switch  Esc close";
    loop {
        let count = tabs.len();
        let dirty = tabs.iter().any(|t| t.dirty);
        let tab = &mut tabs[active];
        screen.0.fill(BG);
        screen.text(
            0,
            0,
            &format!(
                "Code   {}/{} {}",
                active + 1,
                count,
                if tab.dirty { "*" } else { "" }
            ),
            ACCENT,
        );
        let advance = |(x, y): (usize, usize), c: char| {
            if c == '\n' || x + 1 == COLS {
                (0, y + 1)
            } else {
                (x + 1, y)
            }
        };
        let cursor = tab.text[..tab.cursor].chars().fold((0, 0), advance);
        let top = cursor.1.saturating_sub(16);
        let (mut x, mut y) = (0, 0);
        let mut quoted = false;
        let mut comment = false;
        for c in tab.text.chars() {
            if y >= top + 17 {
                break;
            }
            if c == '#' && !quoted {
                comment = true
            }
            if c == '"' && !comment {
                quoted = !quoted
            }
            if y >= top {
                let color = if comment {
                    0xff9faa88
                } else if quoted {
                    0xffa4dea7
                } else if c.is_ascii_digit() {
                    0xff83cfff
                } else {
                    FG
                };
                screen.glyph(x, y - top + 1, c, color)
            }
            if c == '\n' {
                comment = false
            }
            (x, y) = advance((x, y), c);
        }
        screen.glyph(cursor.0, cursor.1 - top + 1, '_', ACCENT);
        if searching {
            screen.text(0, 19, &format!("Find: {query}"), ACCENT)
        } else {
            screen.text(0, 19, status, ACCENT)
        }
        if !screen.show() {
            return 1;
        }
        let k = sdk::key();
        let typed = match k {
            21 => screen.compose(),
            32..=126 => Some(k as u8 as char),
            _ => None,
        };
        if k != 27 && status == "Esc again to discard unsaved tabs" {
            status = "Edited"
        }
        if searching {
            match k {
                27 => searching = false,
                8 => {
                    query.pop();
                }
                13 => {
                    searching = false;
                    if let Some(i) = tab.text[tab.cursor..].find(&query) {
                        tab.cursor += i;
                        status = "Match"
                    } else if let Some(i) = tab.text.find(&query) {
                        tab.cursor = i;
                        status = "Match"
                    } else {
                        status = "No match"
                    }
                }
                _ => {
                    if let Some(c) = typed {
                        if query.len() + c.len_utf8() <= 48 {
                            query.push(c)
                        }
                    }
                }
            }
            continue;
        }
        match k {
            27 if dirty && status != "Esc again to discard unsaved tabs" => {
                status = "Esc again to discard unsaved tabs"
            }
            27 => return 0,
            9 => active = (active + 1) % count,
            19 => {
                if sdk::save(active, tab.text.as_bytes()) {
                    tab.dirty = false;
                    status = "Saved"
                } else {
                    status = "Save refused"
                }
            }
            26 => {
                if let Some((text, pos)) = tab.undo.take() {
                    tab.text = text;
                    tab.cursor = pos;
                    tab.dirty = true;
                    status = "Undone"
                }
            }
            6 => {
                query.clear();
                searching = true;
            }
            256 => tab.cursor = tab.prev(),
            257 => tab.cursor = tab.next(),
            258 | 259 => tab.vertical(k == 259),
            260 => tab.cursor = tab.line_bounds().0,
            261 => tab.cursor = tab.line_bounds().1,
            262 if tab.cursor < tab.text.len() => {
                tab.remember();
                tab.text.remove(tab.cursor);
                status = "Edited"
            }
            8 if tab.cursor > 0 => {
                tab.remember();
                let prev = tab.prev();
                tab.text.drain(prev..tab.cursor);
                tab.cursor = prev;
                status = "Edited"
            }
            _ => {
                if let Some(c) = typed.or((k == 13).then_some('\n')) {
                    if tab.text.len() + c.len_utf8() <= 65536 {
                        tab.remember();
                        tab.text.insert(tab.cursor, c);
                        tab.cursor += c.len_utf8();
                        status = "Edited"
                    }
                }
            }
        }
    }
}
