//! Logical pixel rectangles. All raster operations clip before indexing a surface.

/// Half-open rectangle in desktop coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
}

impl Rect {
    /// Create a rectangle without clipping it.
    pub const fn new(x: i32, y: i32, w: usize, h: usize) -> Self {
        Self { x, y, w, h }
    }

    /// Exclusive right edge.
    pub fn right(self) -> i32 {
        self.x
            .saturating_add_unsigned(self.w.min(u32::MAX as usize) as u32)
    }

    /// Exclusive bottom edge.
    pub fn bottom(self) -> i32 {
        self.y
            .saturating_add_unsigned(self.h.min(u32::MAX as usize) as u32)
    }

    /// Test a logical pointer position.
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Return the shared pixels, if any.
    pub fn intersection(self, other: Self) -> Option<Self> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (r, b) = (
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        (x < r && y < b).then(|| Self::new(x, y, r.abs_diff(x) as usize, b.abs_diff(y) as usize))
    }

    /// Copy the clipped rectangle between equal-stride RAM surfaces.
    pub fn copy(self, src: &[u32], dst: &mut [u32], stride: usize) {
        if stride == 0 {
            return;
        }
        if let Some(r) =
            self.intersection(Self::new(0, 0, stride, src.len().min(dst.len()) / stride))
        {
            for y in r.y..r.bottom() {
                let left = y as usize * stride + r.x as usize;
                dst[left..left + r.w].copy_from_slice(&src[left..left + r.w]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_and_empty_damage() {
        let mut dst = [0; 12];
        Rect::new(-1, 1, 3, 9).copy(&[4; 12], &mut dst, 4);
        assert_eq!(dst, [0, 0, 0, 0, 4, 4, 0, 0, 4, 4, 0, 0]);
        assert!(!Rect::new(8, 8, 0, 2).contains(8, 8));
    }
}
