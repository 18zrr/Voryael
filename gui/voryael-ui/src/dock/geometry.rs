//! Adapted from Noctalia dock_geometry.cpp and dock_items.cpp. The output
//! reservation never changes with zoom, hide progress or a drag.
use super::{
    config::Config,
    model::{Order, CAP},
};
use crate::{
    geometry::Rect,
    style::{Details, Style},
};
pub const ZERO: Rect = Rect::new(0, 0, 0, 0);
/// One sampled panel. All app cells are indexed by stable application ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub panel: Rect,
    pub start: Rect,
    pub tray: Rect,
    pub apps: [Rect; CAP],
    pub trigger: Rect,
    pub work: Rect,
    pub edge: u8,
    pub size: usize,
}
impl Layout {
    pub const NONE: Self = Self {
        panel: ZERO,
        start: ZERO,
        tray: ZERO,
        apps: [ZERO; CAP],
        trigger: ZERO,
        work: ZERO,
        edge: 0,
        size: 0,
    };
    /// Axis through the centers of the cells, in logical output coordinates.
    pub fn main(&self, x: i32, y: i32) -> i32 {
        if self.edge < 2 {
            x
        } else {
            y
        }
    }
    /// Drag targets use resting cell centers, including a small dead band.
    pub fn boundary(&self, pins: Order, x: i32, y: i32) -> usize {
        let p = self.main(x, y);
        pins.ids()
            .iter()
            .take_while(|&&id| {
                let r = self.apps[id as usize];
                p > self.main(r.x, r.y) + (r.w * 55 / 100) as i32
            })
            .count()
    }
    /// Actual item cells have priority over the container.
    pub fn item(&self, x: i32, y: i32) -> Option<u8> {
        self.apps
            .iter()
            .position(|r| r.contains(x, y))
            .map(|i| i as u8)
    }
    /// Keep a latched identity through the gap between animated neighbors.
    /// A stationary pointer must never acquire a different application simply
    /// because the row is still growing underneath it.
    pub fn hover(&self, x: i32, y: i32, last: Option<u8>, stationary: bool) -> Option<u8> {
        if let Some(id) = last {
            let r = self.apps[id as usize];
            if r.w > 0
                && (stationary || Rect::new(r.x - 3, r.y - 3, r.w + 6, r.h + 6).contains(x, y))
            {
                return last;
            }
        }
        self.item(x, y)
    }
    /// Move every paint and input rectangle by the same sampled displacement.
    pub fn shift(&mut self, dx: i32, dy: i32) {
        for r in [&mut self.panel, &mut self.start, &mut self.tray]
            .into_iter()
            .chain(&mut self.apps)
        {
            if r.w != 0 {
                r.x += dx;
                r.y += dy;
            }
        }
    }
}

/// Logical output and validated settings used by the layout solver.
#[derive(Clone, Copy)]
pub struct Metrics {
    pub screen: Rect,
    pub style: Style,
    pub details: Details,
    pub cfg: Config,
    pub spacing: u8,
}
impl Metrics {
    /// Calculate the Noctalia capsule, item cells, edge dwell strip and
    /// work area. Compress slots together on small displays before clipping.
    pub fn layout(self, order: Order, weights: &[u8; CAP]) -> Layout {
        let Self {
            screen,
            style: s,
            details: d,
            cfg,
            spacing,
        } = self;
        let vertical = d.edge >= 2;
        let (along, cross) = if vertical {
            (screen.h, screen.w)
        } else {
            (screen.w, screen.h)
        };
        let axis = |u: usize, v: usize, a, b| {
            if vertical {
                Rect::new(screen.x + v as i32, screen.y + u as i32, b, a)
            } else {
                Rect::new(screen.x + u as i32, screen.y + v as i32, a, b)
            }
        };
        let margin = s.inset as usize;
        let far = matches!(d.edge, 0 | 3);
        let limit = along.saturating_sub(24);
        let ends = cfg.ends as usize * 4 + 4;
        let tray = if cfg.tray == 0 {
            0
        } else if vertical {
            72
        } else {
            142
        };
        let n = 1 + order.ids().len();
        let pitch_limit = limit.saturating_sub(ends * 2 + tray) / n;
        let gap = (6 + spacing as usize * 2).min(pitch_limit / 4);
        let cell = (36 + 4 * cfg.size as usize).min(pitch_limit.saturating_sub(gap));
        let size = cell.saturating_sub(12).max(cell * 2 / 3);
        let thickness = (d.thickness as usize).max(cell + 8 * cfg.padding as usize);
        let outer = if far {
            cross.saturating_sub(thickness + margin)
        } else {
            margin
        };
        let reserve = if d.hide == 0 && cfg.smart == 0 {
            (thickness + margin + 8).min(cross)
        } else {
            0
        };
        let content = order.ids().iter().fold(cell, |a, &id| {
            a + ((cell + gap) * weights[id as usize] as usize + 127) / 255
        });
        let len = (content + tray + ends * 2 + d.length as usize * 64).min(limit);
        let slack = along - len;
        let start = match s.align {
            1 => slack.min(12),
            2 => slack.saturating_sub(12),
            _ => slack / 2,
        };
        let panel = axis(start, outer, len, thickness);
        let mut u = start + len.saturating_sub(content + tray) / 2;
        let mut item = |w: usize, pitch: usize| {
            let slot = axis(u, outer + (thickness - w) / 2, w, w);
            u += pitch;
            slot
        };
        let launcher = item(cell, cell + gap);
        let mut apps = [ZERO; CAP];
        for &id in order.ids() {
            let id = id as usize;
            let w = ((cell + gap) * weights[id] as usize + 127) / 255;
            apps[id] = item(w.saturating_sub(gap), w);
        }
        Layout {
            panel,
            start: launcher,
            apps,
            tray: if tray == 0 {
                ZERO
            } else {
                axis(start + len.saturating_sub(tray), outer, tray, thickness)
            },
            work: axis(0, if far { 0 } else { reserve }, along, cross - reserve),
            trigger: axis(start, if far { cross.saturating_sub(2) } else { 0 }, len, 2),
            edge: d.edge,
            size,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn latch_across_displacement_but_release_on_motion() {
        let m = Metrics {
            screen: Rect::new(0, 0, 1280, 720),
            style: Style::DEFAULT,
            details: Details::DEFAULT,
            cfg: Config::DEFAULT,
            spacing: 0,
        };
        let row = m.layout(Order::DEFAULT, &[255; CAP]);
        let a = row.apps[0];
        let b = row.apps[6];
        assert_eq!(row.hover(a.right() + 1, a.y + 10, Some(0), false), Some(0));
        assert_eq!(row.hover(b.x + 6, b.y + 10, Some(0), true), Some(0));
        assert_eq!(row.hover(b.x + 6, b.y + 10, Some(0), false), Some(6));
        assert_eq!(row.boundary(Order::DEFAULT, a.x, a.y), 0);
        assert_eq!(row.boundary(Order::DEFAULT, b.right(), b.y), 2);
    }
    #[test]
    fn integer_flush_edges_and_maximum_content() {
        for edge in 0..4 {
            for align in 0..3 {
                let m = Metrics {
                    screen: Rect::new(640, 0, 640, 480),
                    style: Style {
                        inset: 0,
                        align,
                        ..Style::DEFAULT
                    },
                    details: Details {
                        edge,
                        ..Details::DEFAULT
                    },
                    cfg: Config {
                        size: 10,
                        ends: 8,
                        ..Config::DEFAULT
                    },
                    spacing: 3,
                };
                let p = m.layout(Order([8, 2, 4, 0, 1, 6, 7, 5, 3]), &[255; CAP]);
                let bare = Metrics {
                    cfg: Config { tray: 0, ..m.cfg },
                    ..m
                }
                .layout(Order::NONE, &[255; CAP]);
                assert_eq!(bare.tray, ZERO);
                assert!(bare.start.w > 0 && bare.apps == [ZERO; CAP]);
                assert_eq!(p.trigger.intersection(p.panel), Some(p.trigger));
                assert!(p.panel.intersection(p.work).is_none());
                for (i, r) in p.apps.iter().enumerate() {
                    assert!(r.w > 0 && r.intersection(p.panel) == Some(*r));
                    assert!(r.intersection(p.tray).is_none());
                    assert!(p.apps[..i]
                        .iter()
                        .all(|other| r.intersection(*other).is_none()));
                }
            }
        }
    }
}
