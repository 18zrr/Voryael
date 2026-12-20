//! Voryael Design Language tokens shared by software-rendered controls.

/// Raised panels, controls, and the inset query surface in Afterglow Dark.
pub const PANEL: u32 = 0x211E2E;
pub const LINE: u32 = 0x39344B;
pub const TILE: u32 = 0x2C283C;
pub const HOVER: u32 = 0x403953;
pub const WELL: u32 = 0x14111F;
pub const GAP: usize = 8;
pub const CONTROL_RADIUS: usize = 7;
pub const PANEL_RADIUS: usize = 12;

/// Named base palettes. Indices are stable on disk.
pub const SCHEMES: [&str; 6] = [
    "Voryael Default",
    "Midnight",
    "Obsidian",
    "Aurora",
    "Monochrome",
    "Light",
];

/// Per-profile visual overrides. Kept separate from local notification policy.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Appearance {
    /// Accent, background, panel, text, secondary text, border, inset.
    pub custom: [Option<u32>; 7],
    pub scheme: u8,
    pub wash: u8,
    pub contrast: bool,
    pub font: u8,
    pub motion: u8,
    pub ticks: u8,
    pub curve: u8,
    pub intensity: u8,
    pub refraction: u8,
    pub console: u8,
    pub transparency: u8,
    pub spacing: u8,
}

impl Appearance {
    pub const DEFAULT: Self = Self {
        custom: [None; 7],
        scheme: 0,
        wash: 0,
        contrast: false,
        font: 0,
        motion: 0,
        ticks: 14,
        curve: 0,
        intensity: 2,
        refraction: 0,
        console: 0,
        transparency: 0,
        spacing: 0,
    };
    pub const SIZE: usize = 12 + 7 * 4;

    /// Encode only shareable visual fields.
    pub fn bytes(self) -> [u8; Self::SIZE] {
        let mut bytes = [0; Self::SIZE];
        bytes[..12].copy_from_slice(&[
            self.scheme,
            self.wash,
            self.contrast as u8,
            self.font,
            self.motion,
            self.ticks,
            self.curve,
            self.intensity,
            self.refraction,
            self.console,
            self.transparency,
            self.spacing,
        ]);
        for (role, b) in self.custom.iter().zip(bytes[12..].chunks_exact_mut(4)) {
            b.copy_from_slice(&role.map_or(0, |v| v + 1).to_le_bytes());
        }
        bytes
    }

    /// Reject unknown enums and partial or oversized records before preview.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != Self::SIZE {
            return None;
        }
        let mut custom = [None; 7];
        for (role, b) in custom.iter_mut().zip(bytes[12..].chunks_exact(4)) {
            let value = u32::from_le_bytes(b.try_into().ok()?);
            if value > 0x1000000 {
                return None;
            }
            *role = value.checked_sub(1);
        }
        let &[scheme @ 0..=5, wash @ 0..=4, contrast @ 0..=1, font @ 0..=2, motion @ 0..=4, ticks @ 4..=40, curve @ 0..=2, intensity @ 0..=3, refraction @ 0..=3, console @ 0..=3, transparency @ 0..=3, spacing @ 0..=3] =
            &bytes[..12]
        else {
            return None;
        };
        Some(Self {
            custom,
            scheme,
            wash,
            contrast: contrast != 0,
            font,
            motion,
            ticks,
            curve,
            intensity,
            refraction,
            console,
            transparency,
            spacing,
        })
    }

    /// Resolve roles once on a preference change, never by rewriting client pixels.
    pub const fn base_colors(self, seed: u32) -> Colors {
        use crate::paint::blend;
        let (base, ink, muted, accent) = match self.scheme {
            1 => (0x0b1628, 0xe6f1ff, 0xa2b9d8, blend(seed, 0x78baff, 130)),
            2 => (0x0b0c0e, 0xf6f5f3, 0xbeb9b5, blend(seed, 0xffc898, 96)),
            3 => (0x0c2024, 0xe8fff6, 0xabcfc8, blend(seed, 0x6ff3cb, 135)),
            4 => (0x141414, 0xffffff, 0xc3c3c3, 0xeeeeee),
            5 => (0xf3f4fa, 0x1b1b2c, 0x47495e, blend(seed, 0x170e3f, 169)),
            _ => (0x171622, 0xf6f4ff, 0xc1bdd4, seed),
        };
        let light = self.scheme == 5;
        let bg = if self.contrast {
            if light {
                0xffffff
            } else {
                0
            }
        } else {
            blend(base, accent, self.wash * 7)
        };
        let fg = if self.contrast {
            if light {
                0
            } else {
                0xffffff
            }
        } else {
            ink
        };
        let panel = if light { 0xffffff } else { blend(bg, fg, 10) };
        let accent = if self.contrast {
            fg
        } else if light {
            accent
        } else {
            blend(accent, 0xffffff, 32)
        };
        Colors {
            bg,
            fg,
            panel,
            accent,
            muted: if self.contrast { fg } else { muted },
            line: if self.contrast { fg } else { blend(bg, fg, 39) },
            tile: blend(panel, fg, 12),
            hover: blend(panel, accent, 34),
            selected: blend(panel, accent, 51),
            well: if light { 0xe8eaf3 } else { blend(bg, 0, 68) },
            good: if light { 0x006147 } else { 0x83e6ba },
            warn: if light { 0x953514 } else { 0xffbb8b },
            light,
        }
    }

    /// Validate custom colors as a group. Keep light/dark polarity consistent
    /// across all surfaces and reserve headroom for translucent backdrops.
    pub fn custom_colors(self, seed: u32) -> Option<Colors> {
        use crate::paint::blend;
        let mut c = self.base_colors(seed);
        if self.contrast || self.custom == [None; 7] {
            return Some(c);
        }
        for (field, role) in [
            &mut c.accent,
            &mut c.bg,
            &mut c.panel,
            &mut c.fg,
            &mut c.muted,
            &mut c.line,
            &mut c.well,
        ]
        .into_iter()
        .zip(self.custom)
        {
            if let Some(color) = role {
                *field = color;
            }
        }
        c.tile = blend(c.panel, c.fg, 12);
        c.hover = blend(c.panel, c.accent, 34);
        c.selected = blend(c.panel, c.accent, 51);
        // Integer, gamma-two approximation. This is a guard against unreadable
        // combinations; it is not a color-management or conformance test.
        let luma = |v: u32| {
            let [_, r, g, b] = v.to_be_bytes();
            let square = |n: u8| u32::from(n) * u32::from(n);
            (21 * square(r) + 72 * square(g) + 7 * square(b)) / 100 + 3251
        };
        for surface in [c.bg, c.panel, c.well, c.tile, c.hover, c.selected] {
            for ink in [c.fg, c.muted, c.accent] {
                let (a, b) = (luma(surface), luma(ink));
                let (bright, dark) = if c.light { (a, b) } else { (b, a) };
                if bright < dark * 3 {
                    return None;
                }
            }
        }
        Some(c)
    }

    /// A later wallpaper or accent change may invalidate imported overrides.
    pub fn colors(self, seed: u32) -> Colors {
        self.custom_colors(seed)
            .unwrap_or_else(|| self.base_colors(seed))
    }
}

/// Semantic colors for one scene, including apps and overlays.
#[derive(Clone, Copy)]
pub struct Colors {
    pub bg: u32,
    pub panel: u32,
    pub line: u32,
    pub tile: u32,
    pub well: u32,
    pub hover: u32,
    pub selected: u32,
    pub fg: u32,
    pub muted: u32,
    pub accent: u32,
    pub good: u32,
    pub warn: u32,
    pub light: bool,
}

/// Surface, rim and text roles for an interactive control.
pub struct ControlColors {
    pub surface: u32,
    pub rim: u32,
    pub text: u32,
}

impl Colors {
    /// Resolve a button, tab or result's visual state against the current accent.
    pub fn control(self, selected: bool, hovered: bool) -> ControlColors {
        if selected {
            ControlColors {
                surface: self.selected,
                rim: self.accent,
                text: self.fg,
            }
        } else if hovered {
            ControlColors {
                surface: self.hover,
                rim: self.accent,
                text: self.fg,
            }
        } else {
            ControlColors {
                surface: self.tile,
                rim: self.tile,
                text: self.fg,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    #[test]
    fn bounded_appearance() {
        let a = Appearance::DEFAULT;
        assert_eq!(Appearance::decode(&a.bytes()), Some(a));
        for i in (0..12).chain((15..Appearance::SIZE).step_by(4)) {
            let mut bad = a.bytes();
            bad[i] = 255;
            assert!(Appearance::decode(&bad).is_none());
            assert!(Appearance::decode(&bad[..i]).is_none());
        }
        let mut custom = a;
        custom.custom[1] = Some(0);
        custom.custom[3] = Some(0xffffff);
        assert_eq!(Appearance::decode(&custom.bytes()), Some(custom));
        assert_eq!(custom.colors(0xaccaff).bg, 0);
        custom.custom[3] = Some(0);
        assert!(custom.custom_colors(0xaccaff).is_none());
    }
    #[test]
    fn readable_control_states() {
        fn luma(c: u32) -> f64 {
            let linear = |shift: u32| {
                let v = ((c >> shift) & 255) as f64 / 255.;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
        }
        for scheme in 0..6 {
            for wash in [0, 4] {
                for seed in [0xbeaaff, 0x85ddd0, 0x8dbdff, 0xffba8c, 0xffffff] {
                    let c = Appearance {
                        scheme,
                        wash,
                        ..Appearance::DEFAULT
                    }
                    .colors(seed);
                    for surface in [c.bg, c.well, c.panel, c.tile, c.hover, c.selected] {
                        let (a, b) = (luma(c.fg), luma(surface));
                        assert!(
                            (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5,
                            "{scheme} {wash} {surface:x}"
                        );
                    }
                }
            }
        }
    }
}
