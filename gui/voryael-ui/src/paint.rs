//! Clipped RGB primitives used by the desktop and by RAM-backed UI surfaces.
use crate::geometry::Rect;

/// Composite an RGB foreground using 8-bit coverage.
#[inline]
pub fn blend(dst: u32, color: u32, alpha: u8) -> u32 {
    let a = u32::from(alpha);
    if a == 0 {
        return dst;
    }
    if a == 255 {
        return color;
    }
    let inv = 255 - a;
    let rb = (((color & 0xFF00FF) * a + (dst & 0xFF00FF) * inv) >> 8) & 0xFF00FF;
    let g = (((color & 0xFF00) * a + (dst & 0xFF00) * inv) >> 8) & 0xFF00;
    rb | g
}

// Distance from a pixel centre to the arc centre, in 1/32 pixel units.
// All standard ZDL corners use this read-only table instead of per-pixel roots.
const fn distances() -> [[i32; 32]; 32] {
    let mut table = [[0; 32]; 32];
    let mut y = 0;
    while y < 32 {
        let mut x = 0;
        while x < 32 {
            let dx = 2 * x as u32 + 1;
            let dy = 2 * y as u32 + 1;
            table[y][x] = ((dx * dx + dy * dy) << 8).isqrt() as i32;
            x += 1;
        }
        y += 1;
    }
    table
}
static DISTANCE: [[i32; 32]; 32] = distances();

/// Fill a rounded surface, clipping its bands and corners to the framebuffer.
pub fn rounded(frame: &mut [u32], stride: usize, rect: Rect, radius: usize, color: u32) {
    if stride == 0 {
        return;
    }
    let bounds = Rect::new(0, 0, stride, frame.len() / stride);
    let Some(clip) = rect.intersection(bounds) else {
        return;
    };
    let r = radius.min(rect.w / 2).min(rect.h / 2).min(32) as i32;
    let left = rect.x + r;
    let right = rect.right() - r;
    for y in clip.y..clip.bottom() {
        let offset = y as usize * stride;
        let dy = (rect.y + r - 1 - y).max(y - (rect.bottom() - r));
        if dy < 0 {
            frame[offset + clip.x as usize..offset + clip.right() as usize].fill(color);
            continue;
        }
        let a = left.clamp(clip.x, clip.right());
        let b = right.clamp(a, clip.right());
        frame[offset + a as usize..offset + b as usize].fill(color);
        for x in (clip.x..a).chain(b..clip.right()) {
            let dx = (left - 1 - x).max(x - right);
            let dist = DISTANCE[dy as usize][dx as usize];
            let alpha = (((2 * r + 1) * 16 - dist) * 255 / 32).clamp(0, 255) as u8;
            let p = &mut frame[offset + x as usize];
            *p = blend(*p, color, alpha);
        }
    }
}

/// Paint a raised panel or control with a one-pixel rim.
pub fn panel(frame: &mut [u32], stride: usize, rect: Rect, radius: usize, rim: u32, surface: u32) {
    rounded(frame, stride, rect, radius, rim);
    if rect.w > 2 && rect.h > 2 {
        rounded(
            frame,
            stride,
            Rect::new(rect.x + 1, rect.y + 1, rect.w - 2, rect.h - 2),
            radius.saturating_sub(1),
            surface,
        );
    }
}
