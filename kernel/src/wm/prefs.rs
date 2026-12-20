use crate::{display, fs::volume};
use voryael_fs::FsError;
use voryael_ui::design::Appearance;
use voryael_ui::dock::{config::Config, model::Order};
use voryael_ui::motion::Preset;
use voryael_ui::style::{Details, Placement, Style};

const NAME: &str = "voryael.prefs";
const LEGACY_NAME: &str = "desktop.prefs";
const BASE: usize = 32 + Details::SIZE;
const THEME: usize = 39 + Appearance::SIZE;
const LOCAL: usize = BASE + Appearance::SIZE;
const PLACEMENT: usize = LOCAL + 12;
const RECORD: usize = PLACEMENT + Placement::SIZE;

/// Local shell settings excluded from theme exchange.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Shell {
    pub dnd: bool,
    pub muted: u8,
    pub compact: bool,
    pub edge: u8,
    pub attached: bool,
    pub hide: u8,
    pub thickness: u8,
    pub modules: [u8; 4],
    pub sidebar: bool,
}

impl Shell {
    pub const DEFAULT: Self = Self {
        dnd: false,
        muted: 0,
        compact: false,
        edge: 0,
        attached: false,
        hide: 0,
        thickness: 36,
        modules: [0, 1, 2, 3],
        sidebar: true,
    };
    fn bytes(self) -> [u8; 12] {
        let [a, b, c, d] = self.modules;
        [
            self.dnd as u8,
            self.muted,
            self.compact as u8,
            self.edge,
            self.attached as u8,
            self.hide,
            self.thickness,
            a,
            b,
            c,
            d,
            self.sidebar as u8,
        ]
    }
    fn decode(data: &[u8]) -> Option<Self> {
        let &[dnd @ 0..=1, muted, compact @ 0..=1, edge @ 0..=4, attached @ 0..=1, hide @ 0..=2, thickness @ (36 | 44 | 52), a, b, c, d, sidebar @ 0..=1] =
            data
        else {
            return None;
        };
        let modules = [a, b, c, d];
        if !(0..4).all(|n| modules.contains(&n)) {
            return None;
        }
        Some(Self {
            dnd: dnd != 0,
            muted,
            compact: compact != 0,
            edge,
            attached: attached != 0,
            hide,
            thickness,
            modules,
            sidebar: sidebar != 0,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
pub(super) enum Wallpaper {
    Landscape,
    Gradient,
    Meridian,
}

impl Wallpaper {
    pub fn next(self) -> Self {
        match self {
            Self::Meridian => Self::Landscape,
            Self::Landscape => Self::Gradient,
            Self::Gradient => Self::Meridian,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Meridian => "Meridian",
            Self::Landscape => "Landscape",
            Self::Gradient => "Gradient",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct ExplorerView {
    pub grid: bool,
    pub by_kind: bool,
    pub descending: bool,
}

impl ExplorerView {
    pub const DEFAULT: Self = Self {
        grid: false,
        by_kind: false,
        descending: false,
    };
}

#[derive(Clone, Copy)]
pub struct Prefs {
    pub dock: Config,
    pub placement: Placement,
    pub appearance: Appearance,
    pub(super) shell: Shell,
    pub details: Details,
    pub style: Style,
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
    fn legacy_details(self) -> Details {
        Details {
            pins: self.dock.pins.ordinals().unwrap_or(self.details.pins),
            ..self.details
        }
    }
    /// Only visual fields cross the import boundary. Keep shortcuts, rules,
    /// accessibility, display configuration and account data local.
    fn theme(self) -> [u8; THEME] {
        let mut bytes = [0; THEME];
        bytes[..6].copy_from_slice(&[b'V', b'T', 2, self.accent, self.preset as u8, 0]);
        bytes[6..20].copy_from_slice(&self.style.bytes()[..14]);
        bytes[20..39].copy_from_slice(&self.legacy_details().bytes()[..19]);
        bytes[39..].copy_from_slice(&self.appearance.bytes());
        bytes
    }

    fn import(&mut self, data: &[u8]) -> Result<(), FsError> {
        let appearance = match (data.len(), data.get(..3)) {
            (39, Some(b"VT\x01")) => Appearance::DEFAULT,
            (THEME, Some(b"VT\x02")) => {
                Appearance::decode(&data[39..]).ok_or(FsError::InvalidPath)?
            }
            _ => return Err(FsError::InvalidPath),
        };
        if data[3] >= 4 || data[5] != 0 {
            return Err(FsError::InvalidPath);
        }
        let preset = match data[4] {
            0 => Preset::Balanced,
            1 => Preset::Economy,
            2 => Preset::Fluid,
            3 => Preset::Ultra,
            _ => return Err(FsError::InvalidPath),
        };
        let mut style = self.style.bytes();
        style[..14].copy_from_slice(&data[6..20]);
        let mut details = self.details.bytes();
        details[..19].copy_from_slice(&data[20..39]);
        let style = Style::decode(&style).ok_or(FsError::InvalidPath)?;
        let details = Details::decode(&details).ok_or(FsError::InvalidPath)?;
        self.style = style;
        self.appearance = appearance;
        self.details = details;
        // A legacy theme only carries five ordinals. Keep an expanded or
        // reduced local pin list, otherwise honor the theme's permutation.
        if self.dock.pins.ordinals().is_some() {
            self.dock.pins = Order::legacy(details.pins);
        }
        self.accent = data[3];
        self.preset = preset;
        Ok(())
    }

    pub(super) fn profile(&mut self, slot: usize, action: usize) -> Result<(), FsError> {
        let name = [
            "one.vtheme",
            "two.vtheme",
            "three.vtheme",
            "four.vtheme",
            "share.vtheme",
        ][slot];
        volume(|fs| {
            if action == 0 {
                let bytes = self.theme();
                return fs.create_with_data(name, &bytes).map(|_| ());
            }
            let id = fs.resolve(name)?;
            let data = fs.read_range(id, 0, THEME + 1)?;
            let mut candidate = *self;
            candidate.import(&data)?;
            match action {
                1 => {
                    *self = candidate;
                    Ok(())
                }
                2 => fs.unlink(name),
                _ => Err(FsError::InvalidPath),
            }
        })
    }
    pub const DEFAULT: Self = Self {
        dock: Config::DEFAULT,
        placement: Placement::DEFAULT,
        appearance: Appearance::DEFAULT,
        shell: Shell::DEFAULT,
        details: Details::DEFAULT,
        style: Style::DEFAULT,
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
            let data = fs.read_range(id, 0, RECORD + Config::SIZE + 1)?;
            let mut dock = None;
            let mut appearance = Appearance::DEFAULT;
            let mut placement = Placement::DEFAULT;
            let mut shell = Shell::DEFAULT;
            let mut details = Details::DEFAULT;
            let (style, data) = match (data.get(2), data.len()) {
                (Some(8), RECORD) | (Some(9), _) => {
                    if data[2] == 9 {
                        dock = Some(
                            Config::decode(data.get(RECORD..).ok_or(FsError::InvalidPath)?)
                                .ok_or(FsError::InvalidPath)?,
                        );
                    }
                    appearance =
                        Appearance::decode(&data[BASE..LOCAL]).ok_or(FsError::InvalidPath)?;
                    shell = Shell::decode(&data[LOCAL..PLACEMENT]).ok_or(FsError::InvalidPath)?;
                    placement =
                        Placement::decode(&data[PLACEMENT..RECORD]).ok_or(FsError::InvalidPath)?;
                    details = Details::decode(&data[32..BASE]).ok_or(FsError::InvalidPath)?;
                    (
                        Style::decode(&data[17..32]).ok_or(FsError::InvalidPath)?,
                        &data[..17],
                    )
                }
                (Some(8), _) => return Err(FsError::InvalidPath),
                (Some(7), n) if n == 32 + Details::SIZE => {
                    details = Details::decode(&data[32..]).unwrap_or(Details::DEFAULT);
                    (
                        Style::decode(&data[17..32]).unwrap_or(Style::DEFAULT),
                        &data[..17],
                    )
                }
                (Some(6), 32) => (
                    Style::decode(&data[17..]).unwrap_or(Style::DEFAULT),
                    &data[..17],
                ),
                _ => (Style::DEFAULT, &data[..]),
            };
            let [b'Z', b'P', version, accent, wall, wl, wh, hl, hh, ref tail @ ..] = data[..]
            else {
                return Err(FsError::InvalidPath);
            };
            let wallpaper = match (version, wall) {
                (_, 0) => Wallpaper::Landscape,
                (_, 1) => Wallpaper::Gradient,
                (5..=9, 2) => Wallpaper::Meridian,
                _ => return Err(FsError::InvalidPath),
            };
            let (version, tail, reduced_motion, preset) = match (version, tail) {
                (5..=9, [previous @ .., reduced, preset]) if previous.len() == 6 => (
                    4,
                    previous,
                    *reduced == 1,
                    match preset {
                        1 => Preset::Economy,
                        2 => Preset::Fluid,
                        3 => Preset::Ultra,
                        _ => Preset::Balanced,
                    },
                ),
                _ => (version, tail, false, Preset::Balanced),
            };
            let (monitor_version, monitor, explorer) = match (version, tail) {
                (4, [monitor @ .., grid, kind, desc]) if monitor.len() == 3 => (
                    3,
                    monitor,
                    ExplorerView {
                        grid: *grid == 1,
                        by_kind: *kind == 1 && *desc <= 1,
                        descending: *kind <= 1 && *desc == 1,
                    },
                ),
                _ => (version, tail, ExplorerView::DEFAULT),
            };
            let (sample_seconds, sort_cpu, sort_desc) = match (monitor_version, monitor) {
                (1, []) => (1, false, false),
                (2, [seconds @ (1 | 2 | 5)]) => (*seconds, false, false),
                (3, [seconds @ (1 | 2 | 5), column, direction]) => {
                    if *column <= 1 && *direction <= 1 {
                        (*seconds, *column == 1, *direction == 1)
                    } else {
                        (*seconds, false, false)
                    }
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
                dock: dock.unwrap_or(Config {
                    pins: Order::legacy(details.pins),
                    ..Config::DEFAULT
                }),
                placement,
                appearance,
                shell,
                details,
                style,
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
        let details = self.legacy_details();
        let [wl, wh] = self.width.to_le_bytes();
        let [hl, hh] = self.height.to_le_bytes();
        volume(|fs| {
            let bytes = [
                b'Z',
                b'P',
                if self.dock
                    != (Config {
                        pins: Order::legacy(details.pins),
                        ..Config::DEFAULT
                    })
                {
                    9
                } else if self.appearance != Appearance::DEFAULT
                    || self.shell != Shell::DEFAULT
                    || self.placement != Placement::DEFAULT
                {
                    8
                } else if details != Details::DEFAULT || self.style.widget > 2 {
                    7
                } else if self.style == Style::DEFAULT {
                    5
                } else {
                    6
                },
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
            let mut record = [0u8; RECORD + Config::SIZE];
            record[..17].copy_from_slice(&bytes);
            record[17..32].copy_from_slice(&self.style.bytes());
            record[32..BASE].copy_from_slice(&details.bytes());
            record[BASE..LOCAL].copy_from_slice(&self.appearance.bytes());
            record[LOCAL..PLACEMENT].copy_from_slice(&self.shell.bytes());
            record[PLACEMENT..RECORD].copy_from_slice(&self.placement.bytes());
            record[RECORD..].copy_from_slice(&self.dock.bytes());
            let bytes = match bytes[2] {
                5 => &record[..17],
                6 => &record[..32],
                7 => &record[..BASE],
                8 => &record[..RECORD],
                _ => &record[..],
            };
            match fs.resolve(NAME) {
                Ok(id) if fs.read_range(id, 0, 2)? == b"ZP" => fs.write(id, bytes),
                Ok(_) => Err(FsError::InvalidPath),
                Err(FsError::FileNotFound) => fs.create_with_data(NAME, bytes).map(|_| ()),
                Err(e) => return Err(e),
            }
        })
    }
}
