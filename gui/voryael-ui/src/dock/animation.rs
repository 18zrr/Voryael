//! Independent fixed-point implementation of Latte's fractional neighbor
//! spread. Use resting centers, never the displacement from the last frame.
use super::{
    geometry::Layout,
    model::{Order, CAP},
};

/// Extra diameters in pixels. The two sides receive complementary weights
/// as the pointer crosses the central cell. Bound the total spread at ends.
pub fn magnify(rest: &Layout, order: Order, p: i32, strength: u8) -> [i32; CAP] {
    let mut extra = [0; CAP];
    let ids = order.ids();
    let Some(&first) = ids.first() else {
        return extra;
    };
    let r = rest.apps[first as usize];
    let left = rest.main(r.x, r.y);
    let pitch = if ids.len() > 1 {
        let b = rest.apps[ids[1] as usize];
        rest.main(b.x, b.y) - left
    } else {
        r.w as i32
    };
    if pitch <= 0 {
        return extra;
    }
    let p = p.clamp(left, left + pitch * ids.len() as i32 - 1);
    let peak = ((rest.size * strength as usize + 10) / 20) as i32;
    let focus = ((p - left) / pitch) as usize;
    let fraction = ((p - left) % pitch + (pitch - r.w as i32) / 2).clamp(0, pitch);
    let right = (peak * fraction + pitch / 2) / pitch;
    extra[ids[focus] as usize] = peak;
    if focus > 0 {
        extra[ids[focus - 1] as usize] = peak - right;
    }
    if focus + 1 < ids.len() {
        extra[ids[focus + 1] as usize] = right;
    }
    extra
}

/// Distribute the sampled envelope with a carried remainder. Otherwise the
/// independent rounding of three springs can oscillate the capsule width by
/// a pixel, forcing the compositor to refilter an unchanged background.
pub fn normalize(extra: &mut [i32; CAP], width: i32) {
    let total: i32 = extra.iter().sum();
    if total == 0 {
        return;
    }
    let mut sum = 0;
    for v in extra {
        let before = (sum * width + total / 2) / total;
        sum += *v;
        *v = (sum * width + total / 2) / total - before;
    }
}

/// Position magnified cells with cumulative half-width spacing; constrain
/// the complete row rather than clamping each icon against its neighbor.
pub fn spread(
    layout: &mut Layout,
    order: Order,
    extra: &[i32; CAP],
    screen: crate::geometry::Rect,
) {
    let vertical = layout.edge >= 2;
    let total: i32 = extra.iter().sum();
    if total == 0 {
        return;
    }
    let lo = layout.main(screen.x, screen.y);
    let hi = layout.main(screen.right(), screen.bottom());
    let begin = layout.main(layout.panel.x, layout.panel.y);
    let end = layout.main(layout.panel.right(), layout.panel.bottom());
    let allowed = total.min((hi - lo - (end - begin) - 4).max(0));
    let mut offset = (-(allowed / 2)).clamp(lo - begin, hi - end - allowed);
    let shift = |r: &mut crate::geometry::Rect, n| if vertical { r.y += n } else { r.x += n };
    shift(&mut layout.panel, offset);
    shift(&mut layout.start, offset);
    if vertical {
        layout.panel.h += allowed as usize
    } else {
        layout.panel.w += allowed as usize
    }
    let mut sum = 0;
    for &id in order.ids() {
        let r = &mut layout.apps[id as usize];
        let before = sum * allowed / total;
        sum += extra[id as usize];
        let after = sum * allowed / total;
        let growth = after - before;
        shift(r, offset);
        match layout.edge {
            0 => r.y -= growth,
            3 => r.x -= growth,
            _ => (),
        }
        r.w += growth as usize;
        r.h += growth as usize;
        offset += growth;
    }
    shift(&mut layout.tray, offset);
}

/// Short rise and soft return with a small secondary rebound.
pub fn bounce(age: u64, duration: u64, height: i32) -> i32 {
    if age >= duration {
        return 0;
    }
    let p = (age * 100 / duration) as i32;
    let (u, n, h) = if p < 72 {
        (p, 72, height)
    } else {
        (p - 72, 28, height / 5)
    };
    4 * u * (n - u) * h / (n * n)
}

/// Retarget a capsule resize from its actual rendered extents. Work area
/// and trigger follow the final rest geometry, not intermediate frames.
pub fn resize(layout: &mut Layout, from: &Layout, t: u8) {
    if t == 255 || from.panel.w == 0 || from.edge != layout.edge {
        return;
    }
    let lerp = |a: i32, b: i32| a + (b - a) * t as i32 / 255;
    let rect = |a: crate::geometry::Rect, b: crate::geometry::Rect| {
        if a.w == 0 || b.w == 0 {
            return b;
        }
        crate::geometry::Rect::new(
            lerp(a.x, b.x),
            lerp(a.y, b.y),
            lerp(a.w as i32, b.w as i32) as usize,
            lerp(a.h as i32, b.h as i32) as usize,
        )
    };
    layout.panel = rect(from.panel, layout.panel);
    layout.start = rect(from.start, layout.start);
    layout.tray = rect(from.tray, layout.tray);
    layout.size = lerp(from.size as i32, layout.size as i32) as usize;
    for (a, b) in from.apps.iter().zip(&mut layout.apps) {
        *b = rect(*a, *b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        dock::{config::Config, geometry::Metrics},
        geometry::Rect,
        style::{Details, Style},
    };
    #[test]
    fn neighbor_transfer_keeps_a_constant_envelope() {
        let m = Metrics {
            screen: Rect::new(0, 0, 1280, 720),
            style: Style::DEFAULT,
            details: Details::DEFAULT,
            cfg: Config::DEFAULT,
            spacing: 0,
        };
        let r = m.layout(Order::DEFAULT, &[255; CAP]);
        for x in r.apps[6].x..r.apps[2].right() {
            let mut extra = magnify(&r, Order::DEFAULT, x, 7);
            assert_eq!(extra.iter().sum::<i32>(), 26);
            normalize(&mut extra, 19);
            assert_eq!(extra.iter().sum::<i32>(), 19);
        }
    }
    #[test]
    fn cross_every_gap_without_collisions() {
        for edge in 0..4 {
            let m = Metrics {
                screen: Rect::new(0, 0, 1024, 768),
                style: Style::DEFAULT,
                details: Details {
                    edge,
                    ..Details::DEFAULT
                },
                cfg: Config::DEFAULT,
                spacing: 0,
            };
            let row = Order::DEFAULT;
            let r = m.layout(row, &[255; CAP]);
            for x in 0..1024 {
                let mut p = r;
                let extra = magnify(&p, row, x, 16);
                spread(&mut p, row, &extra, m.screen);
                let mut last = p.start;
                for &id in row.ids() {
                    let cell = p.apps[id as usize];
                    assert!(cell.intersection(last).is_none());
                    assert_eq!(cell.intersection(m.screen), Some(cell));
                    last = cell;
                }
                assert!(last.intersection(p.tray).is_none());
            }
        }
    }
}
