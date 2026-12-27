//! Foreground RGBA commits. Never retain a user address. Multiple commits
//! during one refresh coalesce; the latest complete frame owns every pixel.
use alloc::vec::Vec;
use core::ops::Range;
use voryael_ui::geometry::Rect;
use zeroize::Zeroize;

const WIDTH: usize = 320;
const HEIGHT: usize = 200;
const STRIDE: usize = WIDTH * 4;
pub(crate) const BYTES: usize = STRIDE * HEIGHT;

pub(crate) struct Surface {
    owner: Option<u32>,
    pixels: Vec<u8>,
    dirty: Option<Range<usize>>,
}

impl Surface {
    pub(crate) const fn new() -> Self {
        Self { owner: None, pixels: Vec::new(), dirty: None }
    }

    pub(crate) fn active(&self) -> bool { self.owner.is_some() }
    pub(crate) fn owned_by(&self, pid: u32) -> bool { self.owner == Some(pid) }
    pub(crate) fn pending(&self) -> bool { self.dirty.is_some() }
    pub(crate) fn damage(&mut self) -> Option<Range<usize>> { self.dirty.take() }

    /// Return true on a focus transition. The caller can reuse the previous
    /// kernel copy on the next transfer; sanitize it across owner changes.
    pub(crate) fn commit(&mut self, pid: u32, staging: &mut Vec<u8>) -> bool {
        assert_eq!(staging.len(), BYTES);
        let changed = self.owner.replace(pid) != Some(pid);
        if changed {
            self.pixels.zeroize();
            self.dirty = Some(0..HEIGHT);
        } else {
            let mut rows = self.dirty.take().unwrap_or(HEIGHT..0);
            for (i, (a, b)) in self.pixels.chunks_exact(STRIDE)
                .zip(staging.chunks_exact(STRIDE)).enumerate()
            {
                if a != b {
                    rows.start = rows.start.min(i);
                    rows.end = rows.end.max(i + 1);
                }
            }
            self.dirty = (!rows.is_empty()).then_some(rows);
        }
        core::mem::swap(&mut self.pixels, staging);
        changed
    }

    /// A failed launch or a late exit from a nested application cannot
    /// dismiss a different process's visible window.
    pub(crate) fn dismiss(&mut self, pid: u32) -> bool {
        if !self.owned_by(pid) { return false; }
        self.owner = None;
        self.dirty = None;
        self.pixels.zeroize();
        true
    }

    pub(crate) fn draw(&self, frame: &mut [u32], width: usize, height: usize,
                       rows: Option<Range<usize>>) -> Option<Rect> {
        if !self.active() || width < WIDTH || height < HEIGHT { return None; }
        let scale = if width >= 2 * WIDTH && height >= 2 * HEIGHT { 2 } else { 1 };
        let left = (width - WIDTH * scale) / 2;
        let top = (height - HEIGHT * scale) / 2;
        let rows = rows.unwrap_or(0..HEIGHT);
        let rect = Rect::new(left as i32, (top + rows.start * scale) as i32,
                             WIDTH * scale, rows.len() * scale);
        for y in rows {
            let p = (top + y * scale) * width + left;
            let src = &self.pixels[y * STRIDE..(y + 1) * STRIDE];
            let dst = &mut frame[p..p + WIDTH * scale];
            for (color, pixel) in src.chunks_exact(4).zip(dst.chunks_exact_mut(scale)) {
                pixel.fill(u32::from_be_bytes([0, color[0], color[1], color[2]]));
            }
            if scale == 2 { frame.copy_within(p..p + 2 * WIDTH, p + width); }
        }
        Some(rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn coalesced_rows_match_a_full_commit_at_both_scales() {
        for (w, h) in [(321, 203), (1024, 769), (1280, 800)] {
            let mut s = Surface::new();
            assert!(!s.owned_by(7));
            let mut pixels = vec![0x1b; BYTES];
            assert!(s.commit(7, &mut pixels));
            assert!(s.owned_by(7));
            let mut scene = vec![0x999999; w * h];
            let mut reference = scene.clone();
            assert_eq!(s.damage(), Some(0..HEIGHT));
            s.draw(&mut scene, w, h, None).unwrap();
            let mut pixels = s.pixels.clone();
            assert!(!s.commit(7, &mut pixels));
            assert!(!s.pending());
            for y in [183, 2, 19, 183] {
                pixels.copy_from_slice(&s.pixels);
                pixels[y * STRIDE + 6] ^= 0x7f;
                assert!(!s.commit(7, &mut pixels));
            }
            let rows = s.damage();
            assert_eq!(rows, Some(2..184));
            s.draw(&mut scene, w, h, rows).unwrap();
            s.draw(&mut reference, w, h, None).unwrap();
            assert_eq!(scene, reference);
            assert!(s.commit(8, &mut pixels));
            assert!(s.owned_by(8) && !s.owned_by(7));
            assert!(pixels.is_empty());
            assert!(!s.dismiss(7));
            assert!(s.active() && s.pending());
            assert!(s.dismiss(8));
            assert!(!s.owned_by(8));
            assert!(!s.active() && !s.pending());
            assert!(s.pixels.is_empty());
        }
    }
}
