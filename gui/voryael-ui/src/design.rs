//! Voryael Design Language tokens shared by software-rendered controls.

/// Raised panels, controls, and the inset query surface in Afterglow Dark.
pub const PANEL: u32 = 0x182130;
pub const LINE: u32 = 0x283546;
pub const TILE: u32 = 0x1E2836;
pub const HOVER: u32 = 0x2B3849;
pub const WELL: u32 = 0x111923;
pub const GAP: usize = 8;
pub const CONTROL_RADIUS: usize = 7;
pub const PANEL_RADIUS: usize = 12;

/// Surface, rim and text roles for an interactive control.
pub struct ControlColors {
    pub surface: u32,
    pub rim: u32,
    pub text: u32,
}

impl ControlColors {
    /// Resolve a button, tab or result's visual state against the current accent.
    pub fn resolve(selected: bool, hovered: bool, accent: u32) -> Self {
        use crate::Theme;
        if selected {
            Self {
                surface: accent,
                rim: accent,
                text: Theme::DARK.window,
            }
        } else if hovered {
            Self {
                surface: HOVER,
                rim: accent,
                text: Theme::DARK.text,
            }
        } else {
            Self {
                surface: TILE,
                rim: LINE,
                text: Theme::DARK.text,
            }
        }
    }
}
