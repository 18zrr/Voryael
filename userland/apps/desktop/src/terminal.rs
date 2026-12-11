use crate::{screen::*, sdk};
use alloc::{
    string::{String, ToString},
    vec,
    vec::Vec,
};
use vte::{Params, Parser, Perform};

struct Console {
    cells: Vec<(char, u32)>,
    x: usize,
    y: usize,
    color: u32,
}
impl Console {
    fn newline(&mut self) {
        self.x = 0;
        self.y += 1;
        if self.y == ROWS - 2 {
            self.cells.copy_within(COLS.., 0);
            self.cells[(ROWS - 3) * COLS..].fill((' ', FG));
            self.y -= 1;
        }
    }
}
impl Perform for Console {
    fn print(&mut self, c: char) {
        if self.x == COLS {
            self.newline()
        }
        self.cells[self.y * COLS + self.x] = (c, self.color);
        self.x += 1;
    }
    fn execute(&mut self, b: u8) {
        match b {
            10 => self.newline(),
            13 => self.x = 0,
            8 => self.x = self.x.saturating_sub(1),
            _ => {}
        }
    }
    fn csi_dispatch(&mut self, params: &Params, inter: &[u8], ignore: bool, action: char) {
        if ignore || !inter.is_empty() {
            return;
        }
        let mut p = params
            .iter()
            .map(|v| v.first().copied().unwrap_or(0) as usize);
        let n = p.next().unwrap_or(0);
        match action {
            'm' => {
                for v in core::iter::once(n).chain(p) {
                    self.color = match v {
                        30..=37 => [
                            BG, 0xff8585ff, 0xffa5dea4, 0xff82ddff, 0xffff9790, ACCENT, 0xffffe39e,
                            FG,
                        ][v - 30],
                        _ => FG,
                    }
                }
            }
            'J' if n == 2 => {
                self.cells.fill((' ', FG));
                self.x = 0;
                self.y = 0
            }
            'K' => self.cells[self.y * COLS + self.x..(self.y + 1) * COLS].fill((' ', FG)),
            'H' | 'f' => {
                self.y = n.saturating_sub(1).min(ROWS - 3);
                self.x = p.next().unwrap_or(1).saturating_sub(1).min(COLS - 1)
            }
            _ => {}
        }
    }
}
#[no_mangle]
pub extern "C" fn terminal_main() -> i32 {
    let mut screen = Screen::new();
    let mut console = Console {
        cells: vec![(' ', FG); (ROWS - 2) * COLS],
        x: 0,
        y: 0,
        color: FG,
    };
    let mut parser = Parser::new();
    let mut line = String::new();
    let mut history: Vec<String> = Vec::new();
    let mut index: usize = 0;
    loop {
        screen.0.fill(BG);
        screen.text(
            0,
            0,
            "Terminal  |  Up/Down history  Tab complete  Esc close",
            ACCENT,
        );
        for (i, &(c, color)) in console.cells.iter().enumerate() {
            screen.glyph(i % COLS, i / COLS + 1, c, color)
        }
        let visible = line
            .char_indices()
            .rev()
            .nth(COLS - 4)
            .map_or(0, |(i, _)| i);
        screen.text(0, 19, ">", ACCENT);
        screen.text(2, 19, &line[visible..], FG);
        if !screen.show() {
            return 1;
        }
        match sdk::key() {
            27 => return 0,
            8 => {
                line.pop();
            }
            k @ 32..=126 if line.len() < 256 => line.push(k as u8 as char),
            21 => {
                if let Some(c) = screen.compose() {
                    if line.len() + c.len_utf8() <= 256 {
                        line.push(c)
                    }
                }
            }
            k @ (258 | 259) => {
                index = if k == 258 {
                    index.saturating_sub(1)
                } else {
                    (index + 1).min(history.len())
                };
                line = history.get(index).cloned().unwrap_or_default();
            }
            9 => {
                let mut names = [
                    "echo", "upper", "code", "photos", "lua", "python", "wasm", "sample",
                ]
                .into_iter()
                .filter(|s| s.starts_with(&line));
                if let (Some(name), None) = (names.next(), names.next()) {
                    line = name.to_string();
                    line.push(' ')
                }
            }
            13 if !line.is_empty() => {
                parser.advance(&mut console, line.as_bytes());
                console.newline();
                let mut chunk = [0; 1024];
                if sdk::command(&line) == 0 {
                    loop {
                        let got = sdk::child_output(&mut chunk);
                        if got == -11 {
                            screen.0.fill(BG);
                            screen.text(0, 0, "Terminal | foreground input", ACCENT);
                            for (i, &(c, color)) in console.cells.iter().enumerate() {
                                screen.glyph(i % COLS, i / COLS + 1, c, color)
                            }
                            if !screen.show() || sdk::child_key(sdk::key() as usize) < 0 {
                                return 1;
                            }
                        } else if got > 0 {
                            parser.advance(&mut console, &chunk[..got as usize]);
                        } else {
                            break;
                        }
                    }
                }
                if console.x != 0 {
                    console.newline()
                }
                if history.len() == 16 {
                    history.remove(0);
                }
                history.push(core::mem::take(&mut line));
                index = history.len();
            }
            _ => {}
        }
    }
}
