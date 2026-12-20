//! Versioned appearance fields independent of accounts and hardware settings.
use crate::geometry::Rect;

/// Extra widget slots use the same kind and size ranges as the original slot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Widget {
    pub kind: u8,
    pub size: u8,
    pub x: u16,
    pub y: u16,
}

/// Local placements. Never imported from another profile or a theme.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Placement {
    pub extra: [Widget; 2],
    pub dock: bool,
    pub remember: bool,
    pub windows: [Option<Rect>; 7],
}
impl Placement {
    pub const DEFAULT: Self = Self {
        extra: [
            Widget {
                kind: 0,
                size: 0,
                x: 24,
                y: 184,
            },
            Widget {
                kind: 0,
                size: 0,
                x: 24,
                y: 298,
            },
        ],
        dock: true,
        remember: false,
        windows: [None; 7],
    };
    pub const SIZE: usize = 70;
    /// Store positions in logical pixels; clamp to the current work area on open.
    pub fn bytes(self) -> [u8; Self::SIZE] {
        let mut b = [0; Self::SIZE];
        b[0] = self.dock as u8;
        b[1] = self.remember as u8;
        for (p, w) in b[2..14].chunks_exact_mut(6).zip(self.extra) {
            p[0] = w.kind;
            p[1] = w.size;
            p[2..4].copy_from_slice(&w.x.to_le_bytes());
            p[4..].copy_from_slice(&w.y.to_le_bytes());
        }
        for (p, w) in b[14..].chunks_exact_mut(8).zip(self.windows) {
            if let Some(r) = w {
                for (pair, v) in p
                    .chunks_exact_mut(2)
                    .zip([r.x as u16, r.y as u16, r.w as u16, r.h as u16])
                {
                    pair.copy_from_slice(&v.to_le_bytes());
                }
            }
        }
        b
    }
    /// Validate every slot before applying any placement.
    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() != Self::SIZE || b[0] > 1 || b[1] > 1 {
            return None;
        }
        let mut result = Self {
            dock: b[0] != 0,
            remember: b[1] != 0,
            ..Self::DEFAULT
        };
        let word = |p: &[u8]| u16::from_le_bytes([p[0], p[1]]);
        for (p, w) in b[2..14].chunks_exact(6).zip(&mut result.extra) {
            if p[0] > 5 || p[1] > 3 {
                return None;
            }
            *w = Widget {
                kind: p[0],
                size: p[1],
                x: word(&p[2..]),
                y: word(&p[4..]),
            };
        }
        for (p, w) in b[14..].chunks_exact(8).zip(&mut result.windows) {
            if p == [0; 8] {
                continue;
            }
            let r = Rect::new(
                word(p) as i32,
                word(&p[2..]) as i32,
                word(&p[4..]) as usize,
                word(&p[6..]) as usize,
            );
            if !result.remember || r.w < 320 || r.h < 220 {
                return None;
            }
            *w = Some(r);
        }
        Some(result)
    }
}

#[test]
fn placement_validation() {
    let mut p = Placement::DEFAULT;
    p.remember = true;
    p.windows[6] = Some(Rect::new(518, 15, 440, 512));
    p.extra[1].kind = 5;
    let mut bytes = p.bytes();
    assert_eq!(Placement::decode(&bytes), Some(p));
    bytes[1] = 0;
    assert_eq!(Placement::decode(&bytes), None);
    bytes[1] = 1;
    bytes[8] = 6;
    assert_eq!(Placement::decode(&bytes), None);
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Validated desktop preferences. Offsets and sizes are logical pixels.
pub struct Style {
    pub glass: u8,
    pub align: u8,
    pub inset: u8,
    pub radius: u8,
    pub layout: u8,
    pub gap: u8,
    pub margin: u8,
    pub automatic: bool,
    pub widget: u8,
    pub x: u16,
    pub y: u16,
    pub profile: u8,
    pub shortcut: u8,
}
impl Style {
    /// Initial settings for existing floating desktops.
    pub const DEFAULT: Self = Self {
        glass: 2,
        align: 0,
        inset: 10,
        radius: 18,
        layout: 0,
        gap: 12,
        margin: 12,
        automatic: false,
        widget: 0,
        x: 24,
        y: 70,
        profile: 0,
        shortcut: 0,
    };
    /// Stable disk encoding after the legacy preference fields.
    pub fn bytes(self) -> [u8; 15] {
        let [a, b] = self.x.to_le_bytes();
        let [c, d] = self.y.to_le_bytes();
        [
            self.glass,
            self.align,
            self.inset,
            self.radius,
            self.layout,
            self.gap,
            self.margin,
            self.automatic as u8,
            self.widget,
            a,
            b,
            c,
            d,
            self.profile,
            self.shortcut,
        ]
    }
    /// Reject out-of-range configuration before computing any geometry.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let &[glass, align, inset, radius, layout, gap, margin, automatic, widget, a, b, c, d, profile, shortcut] =
            bytes
        else {
            return None;
        };
        if glass > 3
            || align > 2
            || inset > 16
            || radius > 32
            || layout > 2
            || gap > 48
            || margin > 48
            || automatic > 1
            || widget > 5
            || profile > 5
            || shortcut > 2
        {
            return None;
        }
        Some(Self {
            glass,
            align,
            inset,
            radius,
            layout,
            gap,
            margin,
            automatic: automatic == 1,
            widget,
            x: u16::from_le_bytes([a, b]),
            y: u16::from_le_bytes([c, d]),
            profile,
            shortcut,
        })
    }
}
/// Optional ZP7 fields. Rules follow the seven stable shell window kinds;
/// bindings are secondary Super+letter chords, never raw command strings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Details {
    pub edge: u8,
    pub thickness: u8,
    pub length: u8,
    pub hide: u8,
    pub opacity: u8,
    pub corners: u8,
    pub border: u8,
    pub stiffness: u8,
    pub damping: u8,
    pub widget_size: u8,
    pub saturation: u8,
    pub brightness: u8,
    pub icons: u8,
    pub shadows: bool,
    pub pins: [u8; 5],
    pub rules: [u8; 7],
    pub shortcuts: [u8; 16],
}

impl Details {
    /// Defaults for profiles saved before the extended editor.
    pub const DEFAULT: Self = Self {
        edge: 0,
        thickness: 64,
        length: 0,
        hide: 0,
        opacity: 0,
        corners: 12,
        border: 1,
        stiffness: 0,
        damping: 58,
        widget_size: 0,
        saturation: 100,
        brightness: 100,
        icons: 0,
        shadows: true,
        pins: [0, 1, 2, 3, 4],
        rules: [0; 7],
        shortcuts: [0; 16],
    };
    pub const SIZE: usize = 42;
    /// Portable byte representation, independent of Rust padding.
    pub fn bytes(self) -> [u8; Self::SIZE] {
        let mut b = [0; Self::SIZE];
        b[..14].copy_from_slice(&[
            self.edge,
            self.thickness,
            self.length,
            self.hide,
            self.opacity,
            self.corners,
            self.border,
            self.stiffness,
            self.damping,
            self.widget_size,
            self.saturation,
            self.brightness,
            self.icons,
            self.shadows as u8,
        ]);
        b[14..19].copy_from_slice(&self.pins);
        b[19..26].copy_from_slice(&self.rules);
        b[26..].copy_from_slice(&self.shortcuts);
        b
    }
    /// Reserve all existing Super chords, including alternate overview keys.
    pub fn bind(&mut self, slot: usize, letter: u8) -> bool {
        if slot >= self.shortcuts.len()
            || (letter != 0
                && (!letter.is_ascii_lowercase()
                    || b"pvlwfogct".contains(&letter)
                    || self
                        .shortcuts
                        .iter()
                        .enumerate()
                        .any(|(i, &k)| i != slot && k == letter)))
        {
            return false;
        }
        self.shortcuts[slot] = letter;
        true
    }
    /// Validate every bound before using any offset, index or chord.
    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() != Self::SIZE
            || b[0] > 3
            || !(56..=88).contains(&b[1])
            || b[2] > 3
            || b[3] > 2
            || b[4] > 4
            || b[5] > 28
            || !(1..=4).contains(&b[6])
            || !matches!(b[7], 0 | 8..=24)
            || !(45..=85).contains(&b[8])
            || b[9] > 3
            || !(40..=140).contains(&b[10])
            || !(80..=120).contains(&b[11])
            || b[12] > 2
            || b[13] > 1
            || b[19..26].iter().any(|&r| r > 3)
            || !(0..5).all(|i| b[14..19].contains(&i))
        {
            return None;
        }
        let mut s = Self {
            edge: b[0],
            thickness: b[1],
            length: b[2],
            hide: b[3],
            opacity: b[4],
            corners: b[5],
            border: b[6],
            stiffness: b[7],
            damping: b[8],
            widget_size: b[9],
            saturation: b[10],
            brightness: b[11],
            icons: b[12],
            shadows: b[13] != 0,
            pins: b[14..19].try_into().ok()?,
            rules: b[19..26].try_into().ok()?,
            shortcuts: [0; 16],
        };
        for (i, &k) in b[26..].iter().enumerate() {
            if !s.bind(i, k) {
                return None;
            }
        }
        Some(s)
    }
    /// Keep a light accent against dark ink even at the adjustment limits.
    pub fn accent(self, rgb: u32) -> u32 {
        let [r, g, b] = [16, 8, 0].map(|s| ((rgb >> s) & 255) as i32);
        let gray = (54 * r + 183 * g + 19 * b) / 256;
        let [r, g, b] = [r, g, b].map(|v| {
            ((gray + (v - gray) * self.saturation as i32 / 100) * self.brightness as i32 / 100)
                .clamp(124, 255) as u32
        });
        r << 16 | g << 8 | b
    }
}
/// Pick a chromatic sample from the wallpaper and lift dark channels for dark surfaces.
pub fn wallpaper_accent(pixels: &[u32]) -> u32 {
    let mut best = 0;
    let mut accent = crate::Theme::DARK.accent;
    for &p in pixels.iter().step_by((pixels.len() / 2048).max(1)) {
        let rgb = [(p >> 16) & 255, (p >> 8) & 255, p & 255];
        let high = *rgb.iter().max().unwrap();
        let score = (high - *rgb.iter().min().unwrap()) * high;
        if score > best && score > 1024 {
            best = score;
            let [r, g, b] = rgb.map(|c| 132 + c * 120 / high);
            accent = r << 16 | g << 8 | b;
        }
    }
    accent
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_conflicts_and_corrupt_profiles() {
        let mut d = Details::DEFAULT;
        assert!(d.bind(2, b'a'));
        assert!(!d.bind(3, b'a'));
        assert!(!d.bind(3, b'l'));
        let mut b = d.bytes();
        assert_eq!(Details::decode(&b), Some(d));
        b[26] = b'a';
        assert!(Details::decode(&b).is_none());
        b[26] = 0;
        b[14] = 1;
        assert!(Details::decode(&b).is_none());
        assert!(Details::decode(&b[..41]).is_none());
    }
    #[test]
    fn validated_roundtrip() {
        let mut s = Style::DEFAULT;
        s.widget = 2;
        s.align = 2;
        s.y = 2040;
        let mut b = s.bytes();
        assert_eq!(Style::decode(&b), Some(s));
        b[2] = 255;
        assert!(Style::decode(&b).is_none());
        assert!(Style::decode(&b[..5]).is_none());
    }
    #[test]
    fn wallpaper_fallback() {
        assert_eq!(wallpaper_accent(&[0x333333]), crate::Theme::DARK.accent);
        assert_eq!(wallpaper_accent(&[0, 0xff0000]), 0xfc8484);
    }
}
