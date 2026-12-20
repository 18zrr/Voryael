//! UI coverage masks; the shell and recovery text retain their fixed-cell grid.
//! DejaVu license: LICENSES/DejaVu.txt. Regenerate with tools/generate_ui_art.py.
static FONT: &[u8; 95 * 361] = include_bytes!("ui_font.alpha");
static COMPACT: &[u8; 95 * 361] = include_bytes!("ui_compact.alpha");
static BOLD: &[u8; 95 * 361] = include_bytes!("ui_bold.alpha");
use core::sync::atomic::{AtomicU8, Ordering};
use voryael_ui::geometry::Rect;

pub const POINTER_W: usize = 22;
pub const POINTER_H: usize = 22;
const NORMAL_BYTES: usize = POINTER_W * POINTER_H * 4;
static POINTER: &[u8; NORMAL_BYTES * 5] = include_bytes!("pointer.rgba");

/// Keep the tip on the input coordinate even when the tail leaves the screen.
pub fn pointer_rect((x, y): (i32, i32), large: bool) -> Rect {
    let scale = if large { 2 } else { 1 };
    // Bibata Modern Classic left_ptr hotspot at 22 px.
    Rect::new(x - 4 * scale as i32, y - scale as i32, POINTER_W * scale, POINTER_H * scale)
}

pub fn draw_pointer(frame: &mut [u32], stride: usize, pos: (i32, i32), large: bool) {
    let sprite = pointer_rect(pos, large);
    let bounds = Rect::new(0, 0, stride, frame.len() / stride);
    let Some(area) = sprite.intersection(bounds) else { return };
    let rgba = &POINTER[if large { NORMAL_BYTES } else { 0 }..];
    for y in area.y..area.bottom() {
        let dst = y as usize * stride + area.x as usize;
        let src = ((y - sprite.y) as usize * sprite.w + (area.x - sprite.x) as usize) * 4;
        for (pixel, p) in frame[dst..dst + area.w].iter_mut().zip(rgba[src..].chunks_exact(4)) {
            if p[3] != 0 {
                let color = u32::from_be_bytes([0, p[0], p[1], p[2]]);
                *pixel = crate::font::blend(*pixel, color, p[3]);
            }
        }
    }
}
static FACE: AtomicU8 = AtomicU8::new(0);
static CLOCK: &[u8; 18 * 1121] = include_bytes!("ui_clock.alpha");
static SMALL_MONO: &[u8; 95 * 200] = include_bytes!("mono_compact.alpha");
static BOLD_MONO: &[u8; 95 * 200] = include_bytes!("mono_bold.alpha");

/// Return an alternative 10x20 mask, or defer to the console's normal glyphs.
pub fn mono(byte: u8) -> Option<&'static [u8]> {
    if !(32..127).contains(&byte) {
        return None;
    }
    let masks = match FACE.load(Ordering::Relaxed) {
        1 => SMALL_MONO,
        2 => BOLD_MONO,
        _ => return None,
    };
    let i = (byte - 32) as usize * 200;
    Some(&masks[i..i + 200])
}

/// Dedicated coverage masks for the large authentication clock.
pub fn clock(text: &str, mut pixel: impl FnMut(usize, usize, u8)) {
    let mut x = 0;
    for b in text.bytes() {
        let Some(i) = b"0123456789: APMamp".iter().position(|&c| c == b) else {
            continue;
        };
        let glyph = &CLOCK[i * 1121..(i + 1) * 1121];
        for (p, &a) in glyph[1..].iter().enumerate() {
            if a != 0 {
                pixel(x + p % 28, p / 28, a);
            }
        }
        x += glyph[0] as usize;
    }
}

/// Select the same metrics for measurement and rasterization on the UI thread.
pub fn select(face: u8) {
    FACE.store(face, Ordering::Relaxed);
}
pub static ICONS: &[u8; 9 * 32 * 32] = include_bytes!("app_icons.alpha");

fn glyph(c: u8) -> &'static [u8] {
    let c = if (32..127).contains(&c) { c } else { b'?' };
    let start = usize::from(c - 32) * 361;
    let font = match FACE.load(Ordering::Relaxed) {
        1 => COMPACT,
        2 => BOLD,
        _ => FONT,
    };
    &font[start..start + 361]
}

pub fn text_width(text: &str) -> i32 {
    text.bytes().map(|c| i32::from(glyph(c)[0])).sum()
}

pub fn text(mut x: i32, y: i32, right: i32, text: &str, mut pixel: impl FnMut(i32, i32, u8)) {
    for c in text.bytes() {
        let mask = glyph(c);
        let advance = i32::from(mask[0]);
        if x + advance > right {
            break;
        }
        for (dy, row) in mask[1..].chunks_exact(18).enumerate() {
            for (dx, &a) in row.iter().enumerate() {
                let px = x + dx as i32 - 1;
                if a != 0 && px < right {
                    pixel(px, y + dy as i32, a);
                }
            }
        }
        x += advance;
    }
}
