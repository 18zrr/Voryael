//! Geometry exchanged with the installed desktop layout process. Only
//! launcher IDs, strip membership, dimensions and counts cross the boundary.
//! The Live desktop and recovery path use the same allocation-free policy.
use crate::{
    dock::model::{Group, Order, CAP},
    geometry::Rect,
    layout::{arrange, Tile},
};

pub const WINDOWS: usize = 8;
pub const EMPTY: Rect = Rect::new(0, 0, 0, 0);
const SPACES: usize = WINDOWS + 1;
const TAG: u32 = u32::from_le_bytes(*b"VSC1");
pub const BYTES: usize = 640;
pub type Packet = [u8; BYTES];

/// Stable catalog IDs only; the broker retains all real window handles.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Launchers {
    pub previous: Order,
    pub pins: Order,
    pub available: usize,
    pub running: u16,
}

impl Launchers {
    /// Keep surviving running targets in their existing relative order.
    pub fn order(self) -> Order {
        let groups = core::array::from_fn(|i| Group {
            foreground: self.running & (1 << i) != 0,
            ..Group::default()
        });
        self.previous.snapshot(self.pins, self.available, &groups)
    }

    fn accepts(self, order: Order) -> bool {
        let mut ids = order.ids().iter();
        for id in self.pins.ids().iter().filter(|&&id| (id as usize) < self.available) {
            if ids.next() != Some(id) { return false; }
        }
        // A live target must not move underneath the pointer on refresh.
        for &id in self.previous.ids() {
            if (id as usize) < self.available && self.running & (1 << id) != 0
                && !self.pins.ids().contains(&id) && ids.next() != Some(&id) {
                return false;
            }
        }
        // Never allow a process to add a launcher or omit a running one.
        (0..CAP).all(|i| {
            let id = i as u8;
            let wanted = self.pins.ids().contains(&id) || self.running & (1 << i) != 0;
            order.ids().contains(&id) == (wanted && i < self.available)
        })
    }
}

/// A horizontal strip of stacked columns on one logical output.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Strip {
    pub area: Rect,
    pub count: usize,
    pub focus: usize,
    pub gap: usize,
    pub margin: usize,
    // Consecutive group numbers replace private window handles.
    pub columns: [u8; WINDOWS],
    pub widths: [u8; WINDOWS],
}

impl Strip {
    pub const NONE: Self = Self {
        area: EMPTY, count: 0, focus: 0, gap: 0, margin: 0,
        columns: [0; WINDOWS], widths: [0; WINDOWS],
    };

    /// Compute final positions before animation and output clipping.
    pub fn tiles(self) -> [Rect; WINDOWS] {
        let mut tiles: [Tile; WINDOWS] = core::array::from_fn(|i| Tile {
            column: self.columns[i] as usize, width_percent: self.widths[i] as usize, bounds: EMPTY,
        });
        arrange(&mut tiles[..self.count], self.area, self.focus, self.gap, self.margin);
        tiles.map(|t| t.bounds)
    }

    fn valid(self) -> bool {
        if self.count == 0 { return self == Self::NONE; }
        self.count <= WINDOWS && self.focus < self.count && self.gap <= 48 && self.margin <= 48
            && self.area.w > 0 && self.area.h > 0 && self.columns[0] == 0
            && self.columns[..self.count].windows(2).all(|p| p[1].checked_sub(p[0]).is_some_and(|n| n <= 1))
            && self.widths[..self.count].iter().all(|w| (30..=100).contains(w))
            && self.widths[self.count..].iter().chain(&self.columns[self.count..]).all(|&b| b == 0)
    }

    fn accepts(self, tiles: &[Rect; WINDOWS]) -> bool {
        let a = self.area;
        // Only a horizontal scroll may put a tile outside its output.
        let span = ((a.w + self.gap) * self.count) as i32;
        let margin = self.margin.min(a.w / 4).min(a.h / 4);
        let width = a.w - 2 * margin;
        let height = a.h - 2 * margin;
        for (i, &r) in tiles.iter().enumerate() {
            if i >= self.count {
                if r != EMPTY { return false; }
                continue;
            }
            if !(width.min(400)..=width).contains(&r.w) || !(height.min(220)..=height).contains(&r.h)
                || r.x < a.x - span || r.right() > a.right() + span
                || r.y < a.y + margin as i32 || r.bottom() > a.bottom() - margin as i32
                || (i == self.focus && r.intersection(a) != Some(r))
            {
                return false;
            }
            // Stacks may split when a mode change reduces their capacity.
            // Never merge distinct columns, invert rows, or overlap a peer.
            if i != 0 {
                let prev = tiles[i - 1];
                if r.x == prev.x {
                    if self.columns[i - 1] != self.columns[i] || prev.w != r.w
                        || r.y != prev.bottom() + self.gap as i32 { return false; }
                } else if r.x != prev.right() + self.gap as i32 {
                    return false;
                }
            }
        }
        true
    }
}

/// Logical overview output and optional status bar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct View {
    pub screen: Rect,
    pub windows: usize,
    pub spaces: usize,
    pub panel: Rect,
}

impl View {
    /// Compute the workspace button in the overview strip.
    pub fn workspace(self, i: usize) -> Rect {
        let screen = self.screen;
        let pitch = (screen.w.saturating_sub(24) / self.spaces).min(100);
        let x = (screen.w - pitch * self.spaces) / 2 + i * pitch;
        Rect::new(screen.x + x as i32 + 2, screen.y + 52, pitch.saturating_sub(4), 38)
    }

    /// Full-size cell. Apply the overview transition locally after validation.
    pub fn preview(self, i: usize) -> Rect {
        let cols = self.windows.clamp(1, 3);
        let rows = self.windows.div_ceil(cols).max(1);
        let screen = self.screen;
        let dx = (screen.w.saturating_sub(20) / cols).min(348);
        let dy = (screen.h.saturating_sub(168) / rows).min(224);
        let x = (screen.w - cols * dx) / 2 + i % cols * dx;
        let y = 104 + screen.h.saturating_sub(168 + rows * dy) / 2 + i / cols * dy;
        Rect::new(screen.x + (x + 6) as i32, screen.y + (y + 6) as i32,
                  dx.saturating_sub(12), dy.saturating_sub(12))
    }
}

/// Status module used for both paint and hit testing.
pub fn module(r: Rect, i: usize) -> Rect {
    if r.h > r.w {
        Rect::new(r.x, r.y + (r.h * i / 4) as i32, r.w, r.h / 4)
    } else {
        Rect::new(r.x + (r.w * i / 4) as i32, r.y, r.w / 4, r.h)
    }
}

/// Public layout inputs for one desktop revision.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Request {
    pub dock: Launchers,
    pub view: View,
    pub strips: [Strip; 2],
}

/// Complete layout, published atomically after validation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Plan {
    pub order: Order,
    pub previews: [Rect; WINDOWS],
    pub workspaces: [Rect; SPACES],
    pub modules: [Rect; 4],
    pub tiles: [[Rect; WINDOWS]; 2],
}

// Fixed little-endian records, zero-padded. Never copy a Rust struct (or
// any padding, kernel address or reference) into the layout process.
struct Wire<'a>(&'a mut Packet, usize);

impl Wire<'_> {
    fn field<const N: usize>(&mut self) -> &mut [u8; N] {
        let at = self.1;
        self.1 += N;
        (&mut self.0[at..self.1]).try_into().unwrap()
    }
    fn put(&mut self, n: usize) { *self.field() = (n as u32).to_le_bytes(); }
    fn get(&mut self) -> usize { u32::from_le_bytes(*self.field()) as usize }
    fn put_rect(&mut self, r: Rect) {
        self.put(r.x as usize);
        self.put(r.y as usize);
        self.put(r.w);
        self.put(r.h);
    }
    fn rect(&mut self) -> Rect {
        Rect::new(self.get() as i32, self.get() as i32, self.get(), self.get())
    }
    fn tail_zero(&self) -> bool { self.0[self.1..].iter().all(|&b| b == 0) }
}

impl Request {
    /// Serialize just the public fields, clearing every unused byte.
    pub fn encode(&self, sequence: u32) -> Packet {
        let mut packet = [0; BYTES];
        let mut w = Wire(&mut packet, 0);
        w.put(TAG as usize);
        w.put(sequence as usize);
        *w.field() = self.dock.previous.0;
        *w.field() = self.dock.pins.0;
        w.put(self.dock.available);
        w.put(self.dock.running as usize);
        w.put_rect(self.view.screen);
        w.put(self.view.windows);
        w.put(self.view.spaces);
        w.put_rect(self.view.panel);
        for s in self.strips {
            w.put_rect(s.area);
            w.put(s.count);
            w.put(s.focus);
            w.put(s.gap);
            w.put(s.margin);
            *w.field() = s.columns;
            *w.field() = s.widths;
        }
        packet
    }

    /// Called in the statically linked layout process.
    pub fn reply(packet: &mut Packet) -> Option<Packet> {
        let mut w = Wire(packet, 0);
        if w.get() != TAG as usize { return None; }
        let sequence = w.get();
        let dock = Launchers {
            previous: Order::decode(w.field::<CAP>())?, pins: Order::decode(w.field::<CAP>())?,
            available: w.get(), running: w.get().try_into().ok()?,
        };
        let view = View { screen: w.rect(), windows: w.get(), spaces: w.get(), panel: w.rect() };
        let bounded = |r: Rect| (0..=16384).contains(&r.x) && (0..=16384).contains(&r.y)
            && r.w <= 16384 && r.h <= 16384;
        if sequence == 0 || !bounded(view.screen) || !bounded(view.panel)
            || dock.available > CAP || dock.running >> CAP != 0
            || view.windows > WINDOWS || !(1..=SPACES).contains(&view.spaces) { return None; }
        let mut strips = [Strip::NONE; 2];
        for s in &mut strips {
            s.area = w.rect();
            s.count = w.get();
            s.focus = w.get();
            s.gap = w.get();
            s.margin = w.get();
            s.columns = *w.field();
            s.widths = *w.field();
            if !bounded(s.area) || !s.valid() { return None; }
        }
        if strips[0].count + strips[1].count > view.windows || !w.tail_zero() { return None; }
        let mut result = [0; BYTES];
        let mut out = Wire(&mut result, 0);
        out.put(TAG as usize);
        out.put(sequence);
        *out.field() = dock.order().0;
        for i in 0..WINDOWS {
            out.put_rect(if i < view.windows { view.preview(i) } else { EMPTY });
        }
        for i in 0..SPACES {
            out.put_rect(if i < view.spaces { view.workspace(i) } else { EMPTY });
        }
        for i in 0..4 { out.put_rect(module(view.panel, i)); }
        for strip in strips {
            for tile in strip.tiles() { out.put_rect(tile); }
        }
        Some(result)
    }

    /// Validate the complete untrusted response before publishing any part.
    pub fn accept(&self, sequence: u32, packet: &mut Packet) -> Option<Plan> {
        let mut w = Wire(packet, 0);
        if sequence == 0 || w.get() != TAG as usize || w.get() != sequence as usize { return None; }
        let order = Order::decode(w.field::<CAP>())?;
        if !self.dock.accepts(order) { return None; }
        let plan = Plan {
            order,
            previews: core::array::from_fn(|_| w.rect()),
            workspaces: core::array::from_fn(|_| w.rect()),
            modules: core::array::from_fn(|_| w.rect()),
            tiles: core::array::from_fn(|_| core::array::from_fn(|_| w.rect())),
        };
        if !w.tail_zero() { return None; }
        let v = self.view;
        // Preview rasterization uses a fixed 348-column lookup table.
        for (cells, count, widths, heights, y) in [
            (&plan.previews[..], v.windows, 56..=348, 32..=224, 104),
            (&plan.workspaces[..], v.spaces, 16..=100, 38..=38, 52),
        ] {
            for (i, &r) in cells.iter().enumerate() {
                if i >= count {
                    if r != EMPTY { return None; }
                } else if !widths.contains(&r.w) || !heights.contains(&r.h)
                    || r.y < v.screen.y + y || (y == 52 && r.y != v.screen.y + 52)
                    || v.screen.intersection(r) != Some(r)
                    || cells[..i].iter().any(|&p| p.intersection(r).is_some()) {
                    return None;
                }
            }
        }
        for (i, &r) in plan.modules.iter().enumerate() {
            if v.panel == EMPTY {
                if r != EMPTY { return None; }
            } else if v.panel.intersection(r) != Some(r) {
                return None;
            } else if v.panel.h > v.panel.w {
                if r.w != v.panel.w || r.h != v.panel.h / 4
                    || i > 0 && plan.modules[i - 1].bottom() > r.y { return None; }
            } else if r.h != v.panel.h || r.w != v.panel.w / 4
                || i > 0 && plan.modules[i - 1].right() > r.x {
                return None;
            }
        }
        for (strip, cells) in self.strips.iter().zip(&plan.tiles) {
            if !strip.accepts(cells) { return None; }
        }
        Some(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Request {
        let strip = Strip {
            area: Rect::new(0, 0, 640, 480), count: 4, focus: 3, gap: 12, margin: 8,
            columns: [0, 0, 1, 2, 0, 0, 0, 0],
            widths: [54, 54, 100, 54, 0, 0, 0, 0],
        };
        Request {
            dock: Launchers {
                previous: Order([8, 7, 255, 255, 255, 255, 255, 255, 255]),
                pins: Order::DEFAULT, available: CAP, running: (1 << 8) | (1 << 7),
            },
            view: View {
                screen: Rect::new(640, 0, 1024, 480), windows: 8, spaces: 9,
                panel: Rect::new(712, 4, 537, 44),
            },
            strips: [strip, Strip { area: Rect::new(640, 56, 1024, 424), focus: 0, ..strip }],
        }
    }

    fn reply(req: Request) -> Packet {
        Request::reply(&mut req.encode(77)).unwrap()
    }

    #[test]
    fn dual_output_and_scale_changes_match_local_policy() {
        let mut req = example();
        for size in [(640, 480), (1024, 768), (3840, 2160), (8192, 8192)] {
            req.view.screen = Rect::new(640, 0, size.0, size.1);
            req.strips[1].area = req.view.screen;
            for gap in [0, 12, 48] {
                for focus in 0..4 {
                    for s in &mut req.strips {
                        s.focus = focus;
                        s.margin = gap;
                        s.gap = gap;
                    }
                    let plan = req.accept(77, &mut reply(req)).unwrap();
                    assert_eq!(plan.order.ids(), &[0, 6, 1, 2, 3, 8, 7]);
                    assert_eq!(plan.tiles, req.strips.map(Strip::tiles));
                    assert_eq!(plan.previews, core::array::from_fn(|i| req.view.preview(i)));
                    assert_eq!(plan.workspaces, core::array::from_fn(|i| req.view.workspace(i)));
                    assert_eq!(plan.modules, core::array::from_fn(|i| module(req.view.panel, i)));
                }
            }
        }
    }

    #[test]
    fn empty_desktop_and_vertical_panel() {
        let mut req = example();
        req.strips = [Strip::NONE; 2];
        req.view.windows = 0;
        req.view.spaces = 1;
        for panel in [EMPTY, Rect::new(16, 16, 36, 355)] {
            req.view.panel = panel;
            let plan = req.accept(77, &mut reply(req)).unwrap();
            assert_eq!(plan.previews, [EMPTY; WINDOWS]);
            assert_eq!(plan.workspaces[1..], [EMPTY; 8]);
            assert_eq!(plan.modules, core::array::from_fn(|i| module(panel, i)));
            let mut bytes = reply(req);
            Wire(&mut bytes, 8 + CAP).put_rect(Rect::new(700, 200, 80, 80));
            assert!(req.accept(77, &mut bytes).is_none());
        }
    }

    #[test]
    fn reject_invalid_request_before_layout() {
        for mutate in [
            (|r: &mut Request| r.view.windows = 9) as fn(&mut Request),
            |r| r.view.spaces = 0,
            |r| r.view.screen.x = -1,
            |r| r.view.screen.h = u32::MAX as usize,
            |r| r.dock.pins.0[1] = 0,
            |r| r.dock.running = 1 << CAP,
            |r| r.strips[1].focus = 4,
            |r| r.strips[1].count = 9,
            |r| r.strips[0].margin = 49,
            |r| r.strips[0].columns[1] = 3,
            |r| r.strips[0].widths[6] = 1,
            |r| r.strips[0].widths[0] = 255,
        ] {
            let mut req = example();
            mutate(&mut req);
            assert!(Request::reply(&mut req.encode(77)).is_none());
        }
    }

    #[test]
    fn reject_stale_malformed_or_ambiguous_packets() {
        let req = example();
        assert!(req.accept(78, &mut reply(req)).is_none());
        assert!(Request::reply(&mut req.encode(0)).is_none());
        for byte in [0, 3, BYTES - 1] {
            let mut request = req.encode(77);
            let mut response = reply(req);
            request[byte] ^= 128;
            response[byte] ^= 128;
            assert!(Request::reply(&mut request).is_none());
            assert!(req.accept(77, &mut response).is_none());
        }
        for (index, id) in [(0, 255), (1, 0), (6, 255), (6, 5), (7, 4)] {
            let mut bytes = reply(req);
            bytes[8 + index] = id;
            assert!(req.accept(77, &mut bytes).is_none());
        }
        let mut bytes = reply(req);
        bytes.swap(8 + 5, 8 + 6);
        assert!(req.accept(77, &mut bytes).is_none());
    }

    #[test]
    fn reject_overlaps_and_unsafe_geometry_for_every_region() {
        let req = example();
        let valid = reply(req);
        let start = 8 + CAP;
        for index in 0..WINDOWS + SPACES + 4 + 2 * WINDOWS {
            for rect in [Rect::new(i32::MAX, 0, 200, 200), Rect::new(0, 0, u32::MAX as usize, 1)] {
                let mut packet = valid;
                Wire(&mut packet, start + 16 * index).put_rect(rect);
                assert!(req.accept(77, &mut packet).is_none());
            }
        }
        for index in [0, WINDOWS, WINDOWS + SPACES, WINDOWS + SPACES + 4, 2 * WINDOWS + SPACES + 4] {
            let mut packet = valid;
            let pos = start + 16 * index;
            packet.copy_within(pos..pos + 16, pos + 16);
            assert!(req.accept(77, &mut packet).is_none());
        }
    }
}
