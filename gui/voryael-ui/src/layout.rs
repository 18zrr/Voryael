//! Allocation-free scroll strip. Positions remain signed until raster clipping.
use crate::geometry::Rect;
use crate::style::{Details, Style};

/// Panel and reservation in logical coordinates. A hidden panel uses an
/// edge trigger; overlay panels never resize clients when visibility changes.
#[derive(Clone, Copy, Debug)]
pub struct Panel {
    pub bounds: Rect,
    pub work: Rect,
    pub trigger: Rect,
    pub start: Rect,
    pub apps: [Rect; 5],
    pub tray: Rect,
}
impl Panel {
    /// Axis-independent positioning with a minimum 480px short side.
    pub fn layout(width: usize, height: usize, s: Style, d: Details) -> Self {
        Self::spaced(width, height, s, d, 0)
    }

    /// Keep the tray and app hit boxes disjoint when adding icon spacing.
    pub fn spaced(width: usize, height: usize, s: Style, d: Details, spacing: u8) -> Self {
        // Compatibility adapter for callers which still use five ordinals.
        use crate::dock::{
            config::Config,
            geometry::Metrics,
            model::{Order, CAP, LEGACY},
        };
        let p = Metrics {
            screen: Rect::new(0, 0, width, height),
            style: s,
            details: d,
            cfg: Config::DEFAULT,
            spacing: spacing.min(3),
        }
        .layout(Order::DEFAULT, &[255; CAP]);
        Self {
            bounds: p.panel,
            work: p.work,
            trigger: p.trigger,
            start: p.start,
            apps: LEGACY.map(|id| p.apps[id as usize]),
            tray: p.tray,
        }
    }
}

/// Snap against the reserved work area. Remainder pixels belong to the
/// right/bottom cell. Small work areas use halves instead of unusable quarters.
pub fn snap(area: Rect, x: i32, y: i32) -> Option<Rect> {
    let left = x <= area.x + 6;
    let right = x >= area.right() - 7;
    let top = y <= area.y + 6;
    let bottom = y >= area.bottom() - 7;
    if !left && !right {
        return top.then_some(area);
    }
    if area.w < 640 {
        return Some(area);
    }
    let half = area.w / 2;
    let quarter = (top || bottom) && area.h >= 440;
    let mid = area.h / 2;
    Some(Rect::new(
        if left { area.x } else { area.x + half as i32 },
        if quarter && bottom {
            area.y + mid as i32
        } else {
            area.y
        },
        if left { half } else { area.w - half },
        if !quarter {
            area.h
        } else if top {
            mid
        } else {
            area.h - mid
        },
    ))
}

#[test]
fn snap_respects_reservations() {
    let area = Rect::new(78, 48, 901, 701);
    assert_eq!(snap(area, 0, 0), Some(Rect::new(78, 48, 450, 350)));
    assert_eq!(snap(area, 1000, 800), Some(Rect::new(528, 398, 451, 351)));
    assert_eq!(snap(area, 200, 130), None);
}

/// One ordered member of a strip. Equal adjacent keys form a vertical stack.
#[derive(Clone, Copy, Debug)]
pub struct Tile {
    pub column: usize,
    pub width_percent: usize,
    pub bounds: Rect,
}

/// Place stacks within one logical output. Split stacks that can no longer fit
/// after a mode change without mutating the user's grouping.
pub fn arrange(tiles: &mut [Tile], area: Rect, focus: usize, gap: usize, margin: usize) {
    let gap = gap.min(48);
    let margin = margin.min(48).min(area.w / 4).min(area.h / 4);
    let width = area.w - 2 * margin;
    let height = area.h - 2 * margin;
    let capacity = ((height + gap) / (220 + gap)).max(1);
    let mut x = 0;
    let mut i = 0;
    while i < tiles.len() {
        let column = tiles[i].column;
        let count = tiles[i..]
            .iter()
            .take(capacity)
            .take_while(|t| t.column == column)
            .count();
        let w = (width * tiles[i].width_percent.clamp(30, 100) / 100)
            .max(400)
            .min(width);
        let available = height - gap * (count - 1);
        for (row, tile) in tiles[i..i + count].iter_mut().enumerate() {
            let y = available * row / count;
            tile.bounds = Rect::new(
                x,
                area.y + (margin + y + gap * row) as i32,
                w,
                available * (row + 1) / count - y,
            );
        }
        x += (w + gap) as i32;
        i += count;
    }
    let Some(active) = tiles.get(focus).or(tiles.first()) else {
        return;
    };
    let scroll = (active.bounds.x - ((width - active.bounds.w) / 2) as i32)
        .clamp(0, (x - (gap + width) as i32).max(0));
    for tile in tiles {
        tile.bounds.x += area.x + margin as i32 - scroll;
    }
}

/// Dense workspace numbers for occupied slots plus one trailing empty space.
/// Return the new active index and the index of the empty space.
pub fn compact(spaces: &mut [Option<usize>], active: usize) -> (usize, usize) {
    let mut next = 0;
    let mut current = None;
    for old in 0..=spaces.len() {
        if spaces.contains(&Some(old)) {
            if old == active {
                current = Some(next);
            }
            for s in spaces.iter_mut().flatten() {
                if *s == old {
                    *s = next;
                }
            }
            next += 1;
        }
    }
    (current.unwrap_or(next), next)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panel_reserves_only_its_edge() {
        for (w, h) in [(640, 480), (1280, 720), (3840, 2160)] {
            for edge in 0..4 {
                for align in 0..3 {
                    let mut d = Details {
                        edge,
                        thickness: 88,
                        length: 3,
                        ..Details::DEFAULT
                    };
                    let s = Style {
                        align,
                        inset: 16,
                        ..Style::DEFAULT
                    };
                    let p = Panel::layout(w, h, s, d);
                    assert!(p.bounds.intersection(p.work).is_none());
                    assert_eq!(p.bounds.intersection(Rect::new(0, 0, w, h)), Some(p.bounds));
                    for a in p.apps {
                        assert!(a.intersection(p.tray).is_none());
                        assert_eq!(a.intersection(p.bounds), Some(a));
                    }
                    d.hide = 2;
                    assert_eq!(Panel::layout(w, h, s, d).work, Rect::new(0, 0, w, h));
                }
            }
        }
    }
    #[test]
    fn scroll_stack_and_scale() {
        for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)] {
            for scale in [100, 125, 150, 200] {
                let area = Rect::new(0, 0, w * 100 / scale, h * 100 / scale - 80);
                let mut t = [Tile {
                    column: 0,
                    width_percent: 58,
                    bounds: area,
                }; 5];
                for (i, v) in t.iter_mut().enumerate() {
                    v.column = i / 2;
                }
                t[4].width_percent = 100;
                arrange(&mut t, area, 4, 12, 16);
                assert_eq!(t[4].bounds.right(), area.right() - 16);
                assert!(t[0].bounds.x < 0);
                for (i, a) in t.iter().enumerate() {
                    assert!(a.bounds.bottom() <= area.bottom() - 16);
                    for b in &t[i + 1..] {
                        assert!(a.bounds.intersection(b.bounds).is_none());
                    }
                }
                arrange(&mut t, area, 0, 12, 16);
                assert_eq!(t[0].bounds.x, 16);
                if area.h >= 484 {
                    assert_eq!(t[1].bounds.y, t[0].bounds.bottom() + 12);
                }
            }
        }
    }
    #[test]
    fn remove_empty_keep_owners() {
        let mut s = [Some(0), None, Some(2), Some(2)];
        assert_eq!(compact(&mut s, 2), (1, 2));
        assert_eq!(s, [Some(0), None, Some(1), Some(1)]);
        assert_eq!(compact(&mut s, 3), (2, 2));
    }
}
