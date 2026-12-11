use crate::{display, fs::volume};
use voryael_fs::FsError;
use voryael_ui::motion::Preset;

const NAME: &str = "voryael.prefs";
const LEGACY_NAME: &str = "desktop.prefs";

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
pub(super) enum Wallpaper { Landscape, Gradient, Meridian }

impl Wallpaper {
    pub fn next(self) -> Self {
        match self { Self::Meridian => Self::Landscape, Self::Landscape => Self::Gradient, Self::Gradient => Self::Meridian }
    }

    pub fn label(self) -> &'static str {
        match self { Self::Meridian => "Meridian", Self::Landscape => "Landscape", Self::Gradient => "Gradient" }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct ExplorerView {
    pub grid: bool,
    pub by_kind: bool,
    pub descending: bool,
}

impl ExplorerView {
    pub const DEFAULT: Self = Self { grid: false, by_kind: false, descending: false };
}

#[derive(Clone, Copy)]
pub struct Prefs {
    pub width: u16,
    pub height: u16,
    pub accent: u8,
    pub(super) wallpaper: Wallpaper,
    pub reduced_motion: bool,
    pub preset: Preset,
    pub sample_seconds: u8,
    pub sort_cpu: bool,
    pub sort_desc: bool,
    pub(super) explorer: ExplorerView,
}

impl Prefs {
    pub const DEFAULT: Self = Self {
        width: 0,
        height: 0,
        accent: 0,
        wallpaper: Wallpaper::Meridian,
        reduced_motion: false,
        preset: Preset::Balanced,
        sample_seconds: 1,
        sort_cpu: false,
        sort_desc: false,
        explorer: ExplorerView::DEFAULT,
    };
    pub fn load() -> Self {
        volume(|fs| {
            // Read the old file until the first successful save. Leave it
            // in place so the same disk can still boot the previous release.
            let id = match fs.resolve(NAME) {
                Err(FsError::FileNotFound) => fs.resolve(LEGACY_NAME)?,
                result => result?,
            };
            let data = fs.read_range(id, 0, 18)?;
            let [b'Z', b'P', version, accent, wall, wl, wh, hl, hh, ref tail @ ..] = data[..]
            else {
                return Err(FsError::InvalidPath);
            };
            let wallpaper = match (version, wall) {
                (_, 0) => Wallpaper::Landscape,
                (_, 1) => Wallpaper::Gradient,
                (5, 2) => Wallpaper::Meridian,
                _ => return Err(FsError::InvalidPath),
            };
            let (version, tail, reduced_motion, preset) = match (version, tail) {
                (5, [previous @ .., reduced, preset]) if previous.len() == 6 => (
                    4, previous, *reduced == 1, match preset {
                        1 => Preset::Economy, 2 => Preset::Fluid, _ => Preset::Balanced,
                    }),
                _ => (version, tail, false, Preset::Balanced),
            };
            let (monitor_version, monitor, explorer) = match (version, tail) {
                (4, [monitor @ .., grid, kind, desc]) if monitor.len() == 3 => (
                    3, monitor, ExplorerView {
                        grid: *grid == 1,
                        by_kind: *kind == 1 && *desc <= 1,
                        descending: *kind <= 1 && *desc == 1,
                    }
                ),
                _ => (version, tail, ExplorerView::DEFAULT),
            };
            let (sample_seconds, sort_cpu, sort_desc) = match (monitor_version, monitor) {
                (1, []) => (1, false, false),
                (2, [seconds @ (1 | 2 | 5)]) => (*seconds, false, false),
                (3, [seconds @ (1 | 2 | 5), column, direction]) => {
                    if *column <= 1 && *direction <= 1 { (*seconds, *column == 1, *direction == 1) }
                    else { (*seconds, false, false) }
                }
                _ => return Err(FsError::InvalidPath),
            };
            let (width, height) = (u16::from_le_bytes([wl, wh]), u16::from_le_bytes([hl, hh]));
            if accent as usize >= super::ACCENTS.len()
                || ((width, height) != (0, 0)
                    && display::validate(width as usize, height as usize).is_err())
            {
                return Err(FsError::InvalidPath);
            }
            Ok(Self {
                width,
                height,
                accent,
                wallpaper,
                reduced_motion,
                preset,
                sample_seconds,
                sort_cpu,
                sort_desc,
                explorer,
            })
        })
        .unwrap_or(Self::DEFAULT)
    }
    pub fn save(self) -> Result<(), FsError> {
        let [wl, wh] = self.width.to_le_bytes();
        let [hl, hh] = self.height.to_le_bytes();
        volume(|fs| {
            let bytes = [
                b'Z',
                b'P',
                5,
                self.accent,
                self.wallpaper as u8,
                wl,
                wh,
                hl,
                hh,
                self.sample_seconds,
                self.sort_cpu as u8,
                self.sort_desc as u8,
                self.explorer.grid as u8,
                self.explorer.by_kind as u8,
                self.explorer.descending as u8,
                self.reduced_motion as u8,
                self.preset as u8,
            ];
            match fs.resolve(NAME) {
                Ok(id) if fs.read_range(id, 0, 2)? == b"ZP" => fs.write(id, &bytes),
                Ok(_) => Err(FsError::InvalidPath),
                Err(FsError::FileNotFound) => fs.create_with_data(NAME, &bytes).map(|_| ()),
                Err(e) => return Err(e),
            }
        })
    }
}
