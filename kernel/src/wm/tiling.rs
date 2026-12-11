//! Session-local grid. A window owns its pre-tile state until released.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Saved {
    bounds: Rect,
    maximized: bool,
    restore: (i32, i32, usize, usize),
}

impl Window {
    fn release_tile(&mut self, width: usize, height: usize) {
        let Some(saved) = self.tile.take() else {
            return;
        };
        let fit = |r: Rect| {
            let w = r.w.min(width);
            let h = r.h.min(height);
            Rect::new(
                r.x.clamp(0, (width - w) as i32),
                r.y.clamp(0, (height - h) as i32),
                w,
                h,
            )
        };
        self.motion = None;
        self.set_bounds(fit(saved.bounds));
        self.maximized = saved.maximized;
        let (x, y, w, h) = saved.restore;
        let r = fit(Rect::new(x, y, w, h));
        self.restore = (r.x, r.y, r.w, r.h);
    }
}

impl Wm {
    fn layout_region(&mut self, area: Rect, slots: &[usize]) {
        // Keep applications usable on a small head. Excess windows float.
        let gap = self.tile_gap;
        let cols = ((area.w.saturating_sub(gap)) / (360 + gap))
            .min(slots.len())
            .min(3);
        let rows = area.h.saturating_sub(gap) / (240 + gap);
        let count = slots.len().min(cols * rows);
        let duration = self.motion_duration();
        for (i, &id) in slots.iter().enumerate() {
            let w = self.windows[id].as_mut().unwrap();
            if i >= count {
                w.release_tile(self.width, self.height.saturating_sub(TASKBAR_H));
                continue;
            }
            if w.tile.is_none() {
                w.settle();
                w.tile = Some(Saved {
                    bounds: w.bounds(),
                    maximized: w.maximized,
                    restore: w.restore,
                });
                w.maximized = false;
            }
            let lines = count.div_ceil(cols);
            let row = i / cols;
            let n = cols.min(count - row * cols);
            let col = i % cols;
            let width = area.w - (n + 1) * gap;
            let height = area.h - (lines + 1) * gap;
            let target = Rect::new(
                area.x + (gap * (col + 1) + width * col / n) as i32,
                (gap * (row + 1) + height * row / lines) as i32,
                width * (col + 1) / n - width * col / n,
                height * (row + 1) / lines - height * row / lines,
            );
            if w.motion.map_or(w.bounds(), |m| m.to) != target {
                w.animate_to(target, duration);
            }
        }
    }

    pub(super) fn retile(&mut self) {
        let h = self.height.saturating_sub(TASKBAR_H);
        if !self.tiling {
            for w in self.windows.iter_mut().flatten() {
                w.release_tile(self.width, h);
            }
            return;
        }
        let split = display::gpu::split().unwrap_or(self.width);
        for (x, end) in [(0, split), (split, self.width)] {
            if end <= x {
                continue;
            }
            let mut slots = [0; MAX_WINDOWS];
            let mut n = 0;
            for (id, slot) in self.windows.iter().enumerate() {
                let Some(w) = slot else { continue };
                if w.floating || w.minimized {
                    continue;
                }
                let r = w.tile.map_or(w.bounds(), |s| s.bounds);
                let center = (r.x + (r.w / 2) as i32).clamp(0, self.width as i32 - 1) as usize;
                if (x..end).contains(&center) {
                    slots[n] = id;
                    n += 1;
                }
            }
            self.layout_region(Rect::new(x as i32, 0, end - x, h), &slots[..n]);
        }
    }
}

pub fn command(arg: &str) -> alloc::string::String {
    let mut wm = WM.lock();
    match arg {
        "on" => wm.tiling = true,
        "off" => wm.tiling = false,
        "toggle" => wm.tiling = !wm.tiling,
        "float" if wm.tiling => {
            let (width, height) = (wm.width, wm.height.saturating_sub(TASKBAR_H));
            if let Some(i) = wm.top_visible() {
                let w = wm.windows[i].as_mut().unwrap();
                w.floating = !w.floating;
                if w.floating {
                    w.release_tile(width, height);
                }
            }
        }
        "status" => (),
        _ => match arg
            .strip_prefix("gap ")
            .and_then(|v| v.parse::<usize>().ok())
        {
            Some(gap @ 0..=48) => wm.tile_gap = gap,
            _ => return "tile on|off|float|gap 0..48|status".into(),
        },
    }
    wm.retile();
    invalidate();
    let tiled = wm
        .windows
        .iter()
        .flatten()
        .filter(|w| !w.minimized && w.tile.is_some())
        .count();
    alloc::format!(
        "Tiling {}, gap {}, {} tiled",
        if wm.tiling { "on" } else { "off" },
        wm.tile_gap,
        tiled
    )
}
