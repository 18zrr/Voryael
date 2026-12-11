use alloc::{vec, vec::Vec};
pub const COLS: usize = 53;
pub const ROWS: usize = 20;
pub const FG: u32 = 0xfff4e9e9;
pub const ACCENT: u32 = 0xffffbbba;
pub const BG: u32 = 0xff2a1914;
static FONT: &[u8] = include_bytes!("../glyphs.bin");

pub struct Screen(pub Vec<u32>);
impl Screen {
    pub fn new() -> Self {
        Self(vec![BG; 320 * 200])
    }
    pub fn glyph(&mut self, col: usize, row: usize, ch: char, color: u32) {
        if col >= COLS || row >= ROWS {
            return;
        }
        let cp = ch as usize;
        let cp = if cp < 1280 { cp } else { b'?' as usize };
        for (dy, &bits) in FONT[cp * 10..cp * 10 + 10].iter().enumerate() {
            for dx in 0..6 {
                if bits & (1 << dx) != 0 {
                    self.0[(row * 10 + dy) * 320 + col * 6 + dx] = color
                }
            }
        }
    }
    pub fn text(&mut self, col: usize, row: usize, s: &str, color: u32) {
        for (i, c) in s.chars().take(COLS.saturating_sub(col)).enumerate() {
            self.glyph(col + i, row, c, color)
        }
    }
    pub fn show(&self) -> bool {
        crate::sdk::present(&self.0)
    }
    /// Ctrl-U composition for keyboards that report only ASCII key events.
    pub fn compose(&mut self) -> Option<char> {
        let mut digits = alloc::string::String::new();
        loop {
            self.0[19 * 10 * 320..].fill(BG);
            self.text(0, 19, "Unicode hex:", ACCENT);
            self.text(13, 19, &digits, FG);
            if !self.show() {
                return None;
            }
            match crate::sdk::key() {
                27 => return None,
                13 => {
                    return u32::from_str_radix(&digits, 16)
                        .ok()
                        .and_then(char::from_u32)
                        .filter(|c| !c.is_control())
                }
                8 => {
                    digits.pop();
                }
                k @ (48..=57 | 65..=70 | 97..=102) if digits.len() < 6 => {
                    digits.push(k as u8 as char)
                }
                _ => {}
            }
        }
    }
}
