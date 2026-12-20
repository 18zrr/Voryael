//! Clipped RGB primitives used by the desktop and by RAM-backed UI surfaces.
use crate::geometry::Rect;

/// Two-state indicator; knob position conveys state independently of color.
pub fn toggle(
    frame: &mut [u32],
    stride: usize,
    x: i32,
    y: i32,
    on: bool,
    c: crate::design::Colors,
) {
    rounded(
        frame,
        stride,
        Rect::new(x, y, 34, 18),
        9,
        if on { c.accent } else { c.line },
    );
    rounded(
        frame,
        stride,
        Rect::new(x + if on { 18 } else { 3 }, y + 3, 12, 12),
        6,
        if on { c.bg } else { c.fg },
    );
}

/// Composite an RGB foreground using 8-bit coverage.
#[inline]
pub const fn blend(dst: u32, color: u32, alpha: u8) -> u32 {
    let a = alpha as u32;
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

/// Shared rounded edge coverage for pointer dispatch and backdrop clipping.
pub fn coverage(r: Rect, radius: usize, x: i32, y: i32) -> u8 {
    if !r.contains(x, y) {
        return 0;
    }
    let k = radius.min(32).min(r.w / 2).min(r.h / 2) as i32;
    let dx = (r.x + k - 1 - x).max(x - r.right() + k);
    let dy = (r.y + k - 1 - y).max(y - r.bottom() + k);
    if dx < 0 || dy < 0 {
        return 255;
    }
    (((2 * k + 1) * 16 - DISTANCE[dy as usize][dx as usize]) * 255 / 32).clamp(0, 255) as u8
}

/// Small underlay for clipping arbitrary client pixels after decoration and
/// content painting, including clients which draw straight into the scene.
pub struct Corners {
    bounds: Rect,
    radius: usize,
    data: [u32; 4 * 28 * 28],
}
impl Corners {
    fn each(&self, stride: usize, len: usize, mut visit: impl FnMut(usize, usize, i32, i32)) {
        if stride == 0 {
            return;
        }
        let r = self.bounds;
        let k = self.radius as i32;
        let screen = Rect::new(0, 0, stride, len / stride);
        let mut i = 0;
        for top in [r.y, r.bottom() - k] {
            for left in [r.x, r.right() - k] {
                for y in top..top + k {
                    for x in left..left + k {
                        if screen.contains(x, y) {
                            visit(i, y as usize * stride + x as usize, x, y);
                        }
                        i += 1;
                    }
                }
            }
        }
    }
    /// Remember the backdrop at the four clipped corners only.
    pub fn save(frame: &[u32], stride: usize, bounds: Rect, radius: usize) -> Self {
        let mut s = Self {
            bounds,
            radius: radius.min(28).min(bounds.w / 2).min(bounds.h / 2),
            data: [0; 4 * 28 * 28],
        };
        let mut data = [0; 4 * 28 * 28];
        s.each(stride, frame.len(), |i, p, _, _| data[i] = frame[p]);
        s.data = data;
        s
    }
    /// Apply a narrow graded rim and the same edge mask used for hit testing.
    pub fn finish(&self, frame: &mut [u32], stride: usize, thickness: usize, rim: u32) {
        if stride == 0 {
            return;
        }
        let r = self.bounds;
        let screen = Rect::new(0, 0, stride, frame.len() / stride);
        let t = thickness.min(4).min(r.w / 2).min(r.h / 2);
        for d in 0..t {
            let b = Rect::new(r.x + d as i32, r.y + d as i32, r.w - 2 * d, r.h - 2 * d);
            let color = blend(rim, 0x211e2e, (d * 36) as u8);
            for y in [b.y, b.bottom() - 1] {
                if let Some(c) = Rect::new(b.x, y, b.w, 1).intersection(screen) {
                    let start = y as usize * stride + c.x as usize;
                    frame[start..start + c.w].fill(color);
                }
            }
            for x in [b.x, b.right() - 1] {
                if x >= 0 && x < stride as i32 {
                    for y in b.y.max(0)..b.bottom().min(screen.bottom()) {
                        frame[y as usize * stride + x as usize] = color;
                    }
                }
            }
        }
        let inner = Rect::new(r.x + t as i32, r.y + t as i32, r.w - 2 * t, r.h - 2 * t);
        self.each(stride, frame.len(), |i, p, x, y| {
            let a = coverage(r, self.radius, x, y);
            let content = if t == 0 {
                frame[p]
            } else {
                blend(
                    rim,
                    frame[p],
                    coverage(inner, self.radius.saturating_sub(t), x, y),
                )
            };
            frame[p] = blend(self.data[i], content, a);
        });
    }
}

// A separable box on 4x4 area averages. The sample footprint never crosses
// the clipped panel. Both passes complete before any backdrop is overwritten.
fn average(samples: impl Iterator<Item = u32>) -> u32 {
    let (mut r, mut g, mut b, mut n) = (0, 0, 0, 0);
    for p in samples {
        r += (p >> 16) & 255;
        g += (p >> 8) & 255;
        b += p & 255;
        n += 1;
    }
    (r / n) << 16 | (g / n) << 8 | b / n
}

/// Composite a bounded frosted surface, degrading to opaque on allocation
/// failure, excessive area or disabled effects. Returns whether blur ran.
pub fn glass(
    frame: &mut [u32],
    stride: usize,
    r: Rect,
    radius: usize,
    tint: u32,
    level: u8,
) -> bool {
    GlassCache::new().draw(frame, stride, r, radius, tint, level, 0, false)
}

/// One bounded backdrop entry. Compare the exact input pixels, including
/// underlying windows, rather than assuming an unchanged rectangle is clean.
pub struct GlassCache {
    key: Option<(Rect, Rect, usize, u32, u8, u8, bool, u8, Option<Optics>)>,
    pixels: alloc::vec::Vec<u32>,
    scratch: alloc::vec::Vec<u32>,
}
/// Optional local light treatment; ordinary desktop glass keeps its original finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Optics {
    pub alpha: u8,
    pub intensity: u8,
    pub reflection: bool,
    pub rim: bool,
}

impl GlassCache {
    /// An empty entry allocates no storage.
    pub const fn new() -> Self {
        Self {
            key: None,
            pixels: alloc::vec::Vec::new(),
            scratch: alloc::vec::Vec::new(),
        }
    }
    /// Discard sampled colors and filtered pixels at a session boundary.
    pub fn clear(&mut self) {
        self.key = None;
        self.pixels.fill(0);
        self.scratch.fill(0);
    }
    /// Draw a clipped glass surface. Extra opacity raises the tint floor;
    /// high quality interpolates the low-resolution blur field.
    pub fn draw(
        &mut self,
        frame: &mut [u32],
        stride: usize,
        r: Rect,
        radius: usize,
        tint: u32,
        level: u8,
        opacity: u8,
        smooth: bool,
    ) -> bool {
        self.material(frame, stride, r, radius, tint, level, opacity, smooth, 0)
    }

    /// Like `draw`, optionally refracting the filtered backdrop inside the rim.
    pub fn material(
        &mut self,
        frame: &mut [u32],
        stride: usize,
        r: Rect,
        radius: usize,
        tint: u32,
        level: u8,
        opacity: u8,
        smooth: bool,
        refraction: u8,
    ) -> bool {
        self.filtered(
            frame, stride, r, radius, tint, level, opacity, smooth, refraction, None,
        )
    }

    /// Sample only the current pre-overlay backdrop. All sampling, including
    /// reflected light, is bounded by the same clipped cache entry.
    pub fn filtered(
        &mut self,
        frame: &mut [u32],
        stride: usize,
        r: Rect,
        radius: usize,
        tint: u32,
        level: u8,
        opacity: u8,
        smooth: bool,
        refraction: u8,
        optics: Option<Optics>,
    ) -> bool {
        if stride == 0 {
            return false;
        }
        let Some(c) = r.intersection(Rect::new(0, 0, stride, frame.len() / stride)) else {
            return false;
        };
        let (w, h) = (c.w.div_ceil(4), c.h.div_ceil(4));
        let key = (
            r, c, radius, tint, level, opacity, smooth, refraction, optics,
        );
        let n = c.w * c.h;
        let left = c.x as usize;
        let rows = c.y as usize..c.bottom() as usize;
        if self.key == Some(key)
            && rows.clone().enumerate().all(|(i, y)| {
                frame[y * stride + left..y * stride + left + c.w]
                    == self.pixels[i * c.w..(i + 1) * c.w]
            })
        {
            for (i, y) in rows.enumerate() {
                frame[y * stride + left..y * stride + left + c.w]
                    .copy_from_slice(&self.pixels[n + i * c.w..n + (i + 1) * c.w]);
            }
            return true;
        }
        self.key = None;
        let scratch = &mut self.scratch;
        if (level == 0 && optics.is_none())
            || w * h > 65536
            || scratch
                .try_reserve_exact((w * h * 2).saturating_sub(scratch.len()))
                .is_err()
        {
            panel(frame, stride, r, radius, blend(tint, 0x948ba6, 86), tint);
            return false;
        }
        let cache = self
            .pixels
            .try_reserve_exact((2 * n).saturating_sub(self.pixels.len()))
            .is_ok();
        if cache {
            self.pixels.resize(self.pixels.len().max(2 * n), 0);
            for (i, y) in rows.clone().enumerate() {
                self.pixels[i * c.w..(i + 1) * c.w]
                    .copy_from_slice(&frame[y * stride + left..y * stride + left + c.w]);
            }
        }
        scratch.resize(scratch.len().max(w * h * 2), 0);
        let (a, b) = scratch.split_at_mut(w * h);
        let k = usize::from(level.min(3)) * 2;
        let source = &*frame;
        for y in 0..h {
            for x in 0..w {
                let left = c.x as usize + x * 4;
                let top = c.y as usize + y * 4;
                a[y * w + x] = average((top..(top + 4).min(c.bottom() as usize)).flat_map(|j| {
                    source[j * stride + left..j * stride + (left + 4).min(c.right() as usize)]
                        .iter()
                        .copied()
                }));
            }
            for x in 0..w {
                b[y * w + x] = average(
                    a[y * w + x.saturating_sub(k)..y * w + (x + k + 1).min(w)]
                        .iter()
                        .copied(),
                );
            }
        }
        for y in 0..h {
            for x in 0..w {
                let filtered =
                    average((y.saturating_sub(k)..(y + k + 1).min(h)).map(|j| b[j * w + x]));
                a[y * w + x] = if optics.is_some() {
                    filtered
                } else {
                    blend(
                        filtered,
                        tint,
                        215 - level.min(3) * 13 + opacity.min(4) * 10,
                    )
                };
            }
        }
        for y in c.y..c.bottom() {
            for x in c.x..c.right() {
                let alpha = coverage(r, radius, x, y);
                let (dx, dy) = ((x - c.x) as usize, (y - c.y) as usize);
                // Bend only the filtered field near the rim. Sampling stays
                // inside the clipped cache even on a one-pixel sliver.
                let bend = |v: usize, n: usize| {
                    if refraction == 0 {
                        return v;
                    }
                    let edge = v.min(n - 1 - v);
                    let shift = 12usize.saturating_sub(edge) * usize::from(refraction.min(3)) / 5;
                    if v < n / 2 {
                        (v + shift).min(n - 1)
                    } else {
                        v.saturating_sub(shift)
                    }
                };
                let (dx, dy) = (bend(dx, c.w), bend(dy, c.h));
                let i = dy / 4 * w + dx / 4;
                let mut color = a[i];
                if smooth {
                    let j = if dy / 4 + 1 < h { i + w } else { i };
                    let right = usize::from(dx / 4 + 1 < w);
                    let alpha_x = (dx % 4 * 64) as u8;
                    color = blend(
                        blend(color, a[i + right], alpha_x),
                        blend(a[j], a[j + right], alpha_x),
                        (dy % 4 * 64) as u8,
                    );
                }
                if let Some(o) = optics {
                    if level == 0 {
                        color = frame[y as usize * stride + x as usize];
                    }
                    let light = o.intensity.min(4) as usize;
                    if light != 0 && o.reflection {
                        let reflection = a[(h - 1 - dy / 4) * w + dx / 4];
                        let strength = (light * 22 * (c.h - dy) / c.h) as u8;
                        color = blend(color, reflection, strength);
                    }
                    // Bound contrast loss over a bright client in dark mode
                    // (and vice versa), without forcing opaque glass everywhere.
                    let luma = |p: u32| ((p >> 16 & 255) * 3 + (p >> 8 & 255) * 6 + (p & 255)) / 10;
                    let delta = luma(color).abs_diff(luma(tint));
                    let floor = delta.saturating_sub(88).min(160) as u8;
                    color = blend(color, tint, o.alpha.max(floor));
                    let inner = Rect::new(
                        r.x + 1,
                        r.y + 1,
                        r.w.saturating_sub(2),
                        r.h.saturating_sub(2),
                    );
                    let rim = 255 - coverage(inner, radius.saturating_sub(1), x, y) as usize;
                    let shine = light * 4 * (c.h - dy) / c.h;
                    color = blend(
                        color,
                        0xffffff,
                        (shine + rim * ((o.rim as usize) * 38 + light * 12 + shine * 2) / 255)
                            as u8,
                    );
                } else if y == r.y || x == r.x || x == r.right() - 1 || y == r.bottom() - 1 {
                    color = blend(color, 0xd7caff, if y == r.y { 100 } else { 48 });
                }
                let p = &mut frame[y as usize * stride + x as usize];
                *p = blend(*p, color, alpha);
            }
        }
        if cache {
            for (i, y) in rows.enumerate() {
                self.pixels[n + i * c.w..n + (i + 1) * c.w]
                    .copy_from_slice(&frame[y * stride + left..y * stride + left + c.w]);
            }
            self.key = Some(key);
        }
        true
    }
}

#[cfg(test)]
mod material_tests {
    use super::*;
    #[test]
    fn liquid_refracts_live_pixels_and_clips_at_each_edge() {
        let mut cache = GlassCache::new();
        let optical = Optics {
            alpha: 100,
            intensity: 3,
            reflection: true,
            rim: true,
        };
        let draw = |cache: &mut GlassCache, r: Rect, bend, reflection| {
            let mut f = [0x132745; 80 * 48];
            for y in 4..20 {
                f[y * 80 + 8..y * 80 + 18].fill(0xffaf55);
            }
            cache.filtered(
                &mut f,
                80,
                r,
                10,
                0x263552,
                1,
                0,
                true,
                bend,
                Some(Optics {
                    reflection,
                    ..optical
                }),
            );
            f
        };
        let r = Rect::new(4, 4, 72, 40);
        let plain = draw(&mut cache, r, 0, false);
        let refracted = draw(&mut cache, r, 3, false);
        let reflected = draw(&mut cache, r, 3, true);
        assert_ne!(plain, refracted);
        assert_ne!(refracted, reflected);
        assert_eq!(reflected[0], 0x132745);
        assert_eq!(reflected, draw(&mut cache, r, 3, true));
        for (x, y) in [(-71, 2), (79, 2), (0, -39), (0, 47)] {
            let clipped = draw(&mut cache, Rect::new(x, y, 72, 40), 3, true);
            assert_eq!(clipped[24 * 80 + 40], 0x132745);
        }
    }
    #[test]
    fn backdrop_damage_and_revocation() {
        let mut cache = GlassCache::new();
        let mut f = [0xffffff; 32 * 32];
        let draw = |c: &mut GlassCache, f: &mut [u32]| {
            c.draw(f, 32, Rect::new(0, 0, 32, 32), 6, 0, 3, 0, true)
        };
        draw(&mut cache, &mut f);
        let first = f;
        f.fill(0xffffff);
        draw(&mut cache, &mut f);
        assert_eq!(f, first);
        f.fill(0);
        draw(&mut cache, &mut f);
        assert_eq!(f[16 * 32 + 16], 0);
        cache.clear();
        assert!(cache.key.is_none() && cache.pixels.iter().all(|p| *p == 0));
    }
    #[test]
    fn client_cannot_paint_transparent_corners() {
        let mut f = [0xabcdef; 80 * 60];
        let r = Rect::new(-8, 0, 80, 60);
        let mask = Corners::save(&f, 80, r, 24);
        f.fill(0xffffff);
        mask.finish(&mut f, 80, 3, 0x998877);
        assert_eq!(f[71], 0xabcdef);
        assert_eq!(f[59 * 80 + 71], 0xabcdef);
        assert_eq!(f[40], 0x998877);
        assert_eq!(f[30 * 80 + 40], 0xffffff);
    }
    #[test]
    fn blur_spreads_and_clips() {
        let mut f = [0; 32 * 24];
        for y in 12..16 {
            f[y * 32 + 12..y * 32 + 16].fill(0xffffff);
        }
        let r = Rect::new(4, 4, 24, 16);
        assert!(glass(&mut f, 32, r, 6, 0, 1));
        assert!(f[12 * 32 + 17] > 0);
        assert_eq!(f[12 * 32 + 3], 0);
        assert_eq!(f[4 * 32 + 4], 0);
        assert_eq!(coverage(r, 6, 4, 4), 0);
        assert_eq!(coverage(r, 6, 16, 12), 255);
        assert!(!glass(&mut f, 32, r, 6, 0, 0));
        assert_eq!(f[12 * 32 + 12], 0);
    }
}
