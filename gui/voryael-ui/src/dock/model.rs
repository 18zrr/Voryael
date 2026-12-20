//! Adapted from pinned_apps.cpp, dock_model.cpp and Dock::endDrag.
//! IDs are stable launcher IDs, never window slots, display labels or commands.
pub const CAP: usize = 9;
pub const EMPTY: u8 = 255;
pub const LEGACY: [u8; 5] = [0, 6, 1, 2, 3];

/// Packed prefix of application IDs followed by EMPTY sentinels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Order(pub [u8; CAP]);

impl Order {
    pub const NONE: Self = Self([EMPTY; CAP]);
    pub const DEFAULT: Self = Self([0, 6, 1, 2, 3, EMPTY, EMPTY, EMPTY, EMPTY]);
    /// Translate the five old taskbar ordinals to actual application IDs.
    pub fn legacy(pins: [u8; 5]) -> Self {
        let mut order = Self::NONE;
        order.0[..5].copy_from_slice(&pins.map(|i| LEGACY[i as usize]));
        order
    }
    /// Project a five-app permutation into the older theme/profile schema.
    pub fn ordinals(self) -> Option<[u8; 5]> {
        if self.ids().len() != 5 {
            return None;
        }
        let mut out = [0; 5];
        for (slot, id) in out.iter_mut().zip(self.ids()) {
            *slot = LEGACY.iter().position(|v| v == id)? as u8;
        }
        Some(out)
    }
    /// Reject duplicate IDs, unknown IDs and holes.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let list = Self(bytes.try_into().ok()?);
        for (i, &id) in list.0.iter().enumerate() {
            if id != EMPTY
                && (id as usize >= CAP || list.0[..i].contains(&EMPTY) || list.0[..i].contains(&id))
            {
                return None;
            }
        }
        Some(list)
    }
    /// Active prefix, excluding empty slots.
    pub fn ids(&self) -> &[u8] {
        &self.0[..self.0.iter().position(|&i| i == EMPTY).unwrap_or(CAP)]
    }
    /// Remove one pin without disturbing the remaining order.
    pub fn remove(&mut self, id: u8) {
        if let Some(i) = self.ids().iter().position(|&v| v == id) {
            self.0[i..].rotate_left(1);
            self.0[CAP - 1] = EMPTY;
        }
    }
    /// Insert before a rest-position boundary, accounting for removal of the source.
    pub fn insert(&mut self, id: u8, mut boundary: usize) {
        if id as usize >= CAP {
            return;
        }
        if let Some(i) = self.ids().iter().position(|&v| v == id) {
            if boundary > i {
                boundary -= 1;
            }
            self.remove(id);
        }
        let i = boundary.min(self.ids().len());
        self.0[i..].rotate_right(1);
        self.0[i] = id;
    }
    /// buildDockSnapshot + keepRunningItemOrder: append only new running
    /// identities; focus changes must never shuffle a user's targets.
    pub fn snapshot(self, pins: Self, available: usize, apps: &[Group; CAP]) -> Self {
        let mut next = Self::NONE;
        let mut n = 0;
        for id in pins
            .ids()
            .iter()
            .copied()
            .chain(self.ids().iter().copied())
            .chain(0..CAP as u8)
        {
            if (id as usize) < available
                && (pins.ids().contains(&id) || apps[id as usize].running())
                && !next.0.contains(&id)
            {
                next.0[n] = id;
                n += 1;
            }
        }
        next
    }
}

/// Live window membership, broker activity and retained notification count.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group {
    pub windows: u16,
    pub minimized: u16,
    pub active: bool,
    pub foreground: bool,
    pub badges: u8,
}
impl Group {
    /// A broker-owned foreground job has no synthetic window.
    pub fn running(self) -> bool {
        self.windows != 0 || self.foreground
    }
    /// Pick the next real window when cycling, or the most recent on entry.
    pub fn next(self, active: Option<usize>, stack: &[usize]) -> Option<usize> {
        let members = stack
            .iter()
            .copied()
            .filter(|&i| self.windows & (1 << i) != 0);
        // Focusing a member moves it to the back of the MRU queue. Choosing
        // the oldest, rather than the previous, reaches groups larger than two.
        if active.is_some_and(|i| self.windows & (1 << i) != 0) {
            members.into_iter().next()
        } else {
            members.into_iter().next_back()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_pin_identity_and_running_suffix() {
        let mut g = [Group::default(); CAP];
        g[6].windows = 5;
        g[5].windows = 2;
        let mut pins = Order::DEFAULT;
        let ordinal = [4, 1, 3, 2, 0];
        assert_eq!(Order::legacy(ordinal).ordinals(), Some(ordinal));
        pins.remove(6);
        assert_eq!(pins.ordinals(), None);
        let old = Order::DEFAULT.snapshot(pins, 9, &g);
        assert_eq!(old.ids(), &[0, 1, 2, 3, 6, 5]);
        pins.insert(0, 3);
        pins.insert(5, 0);
        assert_eq!(old.snapshot(pins, 9, &g).ids(), &[5, 1, 2, 0, 3, 6]);
        assert_eq!(g[6].next(Some(2), &[0, 1, 2]), Some(0));
        g[6].windows = 7;
        assert_eq!(g[6].next(Some(2), &[0, 1, 2]), Some(0));
        assert_eq!(g[6].next(Some(0), &[1, 2, 0]), Some(1));
        g[6].windows = 0;
        assert_eq!(old.snapshot(Order::NONE, 9, &g).ids(), &[5]);
        for b in [[0; CAP], [42; CAP], [EMPTY, 0, 1, 2, 3, 4, 5, 6, 7]] {
            assert!(Order::decode(&b).is_none());
        }
    }
}
