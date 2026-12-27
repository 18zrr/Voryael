//! A Terminal blink changes at most two columns of one glyph. Keep the
//! actual antialiased pixels below them, including any wallpaper tint.
//! Other layers can revoke the fast path without changing the blink phase.
use voryael_ui::geometry::Rect;

pub(super) struct Caret<const H: usize> {
    phase: Option<bool>,
    rect: Option<Rect>,
    under: [[u32; 2]; H],
}

impl<const H: usize> Caret<H> {
    pub(super) const fn new() -> Self {
        Self { phase: None, rect: None, under: [[0; 2]; H] }
    }

    pub(super) fn pending(&self, now: u64) -> bool {
        self.phase.is_some_and(|shown| shown != Self::visible(now))
    }

    pub(super) fn visible(now: u64) -> bool { (now / 25) % 2 == 0 }

    pub(super) fn clear(&mut self) {
        self.phase = None;
        self.revoke();
    }

    pub(super) fn revoke(&mut self) {
        self.rect = None;
        self.under.fill([0; 2]);
    }

    pub(super) fn capture(&mut self, frame: &[u32], stride: usize, r: Rect, now: u64, exposed: bool) {
        self.phase = Some(Self::visible(now));
        self.revoke();
        if !exposed || stride == 0 || r.w != 2 || r.h != H
            || r.intersection(Rect::new(0, 0, stride, frame.len() / stride)) != Some(r)
        {
            return;
        }
        for (i, row) in self.under.iter_mut().enumerate() {
            let p = (r.y as usize + i) * stride + r.x as usize;
            row.copy_from_slice(&frame[p..p + 2]);
        }
        self.rect = Some(r);
    }

    /// Only called on a retained, pointer-free scene. Check the entire
    /// footprint before changing any pixels: a later paint may cover it.
    pub(super) fn update(&mut self, frame: &mut [u32], stride: usize, now: u64, color: u32) -> Option<Rect> {
        let r = self.rect?;
        let shown = self.phase?;
        let ink = [color; 2];
        let offset = |i| (r.y as usize + i) * stride + r.x as usize;
        for (i, under) in self.under.iter().enumerate() {
            let p = offset(i);
            if frame.get(p..p + 2)? != if shown { &ink } else { under } {
                return None;
            }
        }
        let next = Self::visible(now);
        for (i, under) in self.under.iter().enumerate() {
            let p = offset(i);
            frame[p..p + 2].copy_from_slice(if next { &ink } else { under });
        }
        self.phase = Some(next);
        Some(r)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;
    use super::*;

    #[test]
    fn blink_restores_text_and_declines_occluded_or_clipped_damage() {
        let mut c = Caret::<3>::new();
        let r = Rect::new(2, 1, 2, 3);
        let original: Vec<_> = (0..20u32).collect();
        let mut f = original.clone();
        c.capture(&f, 5, r, 30, true);
        assert!(!c.pending(49) && c.pending(50));
        assert_eq!(c.update(&mut f, 5, 50, 100), Some(r));
        assert_eq!(&f[5..10], &[5, 6, 100, 100, 9]);
        assert_eq!(c.update(&mut f, 5, 76, 100), Some(r));
        assert_eq!(f, original);
        f[18] = 77;
        let covered = f.clone();
        assert!(c.update(&mut f, 5, 100, 100).is_none());
        assert_eq!(f, covered);
        for (rect, exposed) in [(r, false), (Rect::new(-1, 0, 2, 3), true),
                                (Rect::new(4, 1, 2, 3), true), (Rect::new(2, 2, 2, 3), true)] {
            c.capture(&f, 5, rect, 100, exposed);
            assert!(c.pending(125));
            assert!(c.update(&mut f, 5, 125, 100).is_none());
            assert_eq!(f, covered);
        }
        c.clear();
        assert!(!c.pending(0) && !c.pending(25));
        assert_eq!(c.under, [[0; 2]; 3]);
    }
}
