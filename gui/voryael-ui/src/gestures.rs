//! Type-B contact frames, normalized to 0..32767. One action per contact
//! sequence, with a fresh origin on any change of tracking ID.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Gesture {
    Column(bool),
    Workspace(bool),
    Overview,
    Zoom(bool),
}

#[derive(Clone, Copy, Default)]
struct Contact {
    id: Option<i32>,
    x: Option<i32>,
    y: Option<i32>,
}

#[derive(Default)]
pub struct Contacts {
    slots: [Contact; 16],
    current: usize,
    origin: Option<(i32, i32, i32)>,
    consumed: bool,
}

impl Contacts {
    /// Only a complete, stationary single contact can activate a dialog.
    /// Track it until lift; a second finger or a swipe consumes the sequence.
    pub fn tap(&mut self, kind: u16, code: u16, value: i32) -> Option<(i32, i32)> {
        let previous = self.origin;
        // VirtIO can repeat ABS_MT_TRACKING_ID on each position update.
        // Only a new contact or replacement cancels an existing tap.
        if kind == 3
            && code == 57
            && value >= 0
            && previous.is_some()
            && self.slots.get(self.current).and_then(|s| s.id) != Some(value)
        {
            self.consumed = true;
        }
        let rejected = self.consumed;
        self.event(kind, code, value);
        if kind == 3 && code == 57 && value < 0 && !rejected {
            self.origin = previous;
        }
        if (kind, code) != (0, 0) {
            return None;
        }
        let mut active = self.slots.iter().filter(|s| s.id.is_some());
        let Some(slot) = active.next() else {
            return previous.filter(|_| !rejected).map(|(x, y, _)| (x, y));
        };
        if active.next().is_some() || self.consumed {
            self.consumed = true;
            return None;
        }
        let (x, y) = (slot.x?, slot.y?);
        let (ox, oy, _) = *self.origin.get_or_insert((x, y, 0));
        if (x - ox).abs() > 600 || (y - oy).abs() > 600 {
            self.consumed = true;
        }
        None
    }

    /// Accept complete reports only; never infer contacts from mouse deltas.
    pub fn event(&mut self, kind: u16, code: u16, value: i32) -> Option<Gesture> {
        if kind == 3 && code == 47 {
            self.current = value as usize;
            if self.current >= self.slots.len() {
                self.consumed = true;
            }
        } else if kind == 3 {
            let slot = self.slots.get_mut(self.current)?;
            match code {
                57 if slot.id != (value >= 0).then_some(value) => {
                    *slot = Contact {
                        id: (value >= 0).then_some(value),
                        ..Contact::default()
                    };
                    self.origin = None;
                }
                53 | 54 if !(0..=32767).contains(&value) => self.consumed = true,
                53 => slot.x = Some(value),
                54 => slot.y = Some(value),
                _ => {}
            }
        } else if kind == 0 && code == 3 {
            *self = Self::default();
        } else if kind == 0 && code == 0 {
            let mut x = 0;
            let mut y = 0;
            let mut count = 0;
            let (mut left, mut right, mut top, mut bottom) = (32767, 0, 32767, 0);
            for (i, s) in self
                .slots
                .iter()
                .enumerate()
                .filter(|(_, s)| s.id.is_some())
            {
                if self.slots[..i].iter().any(|c| c.id == s.id) {
                    self.consumed = true;
                }
                let (u, v) = (s.x?, s.y?);
                x += u;
                y += v;
                count += 1;
                left = left.min(u);
                right = right.max(u);
                top = top.min(v);
                bottom = bottom.max(v);
            }
            if count == 0 {
                self.consumed = false;
                self.origin = None;
            }
            if self.consumed || !(2..=4).contains(&count) {
                return None;
            }
            let span = right - left + bottom - top;
            let (ox, oy, start) = *self.origin.get_or_insert((x / count, y / count, span));
            let (dx, dy) = (x / count - ox, y / count - oy);
            let gesture = match count {
                2 if (span - start).abs() >= 5000 => Gesture::Zoom(span > start),
                3 if dx.abs() >= 4000 && dx.abs() > dy.abs() * 2 => Gesture::Column(dx < 0),
                3 if dy.abs() >= 4000 && dy.abs() > dx.abs() * 2 => Gesture::Workspace(dy < 0),
                4 if dy.abs() >= 4000 && dy.abs() > dx.abs() * 2 => Gesture::Overview,
                _ => return None,
            };
            self.consumed = true;
            return Some(gesture);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tap_requires_lift_and_rejects_swipes_and_extra_contacts() {
        for (movement, second, expected) in [
            (0, false, Some((8000, 4000))),
            (1000, false, None),
            (0, true, None),
        ] {
            let mut c = Contacts::default();
            for (code, value) in [(57, 1), (53, 8000), (54, 4000)] {
                c.tap(3, code, value);
            }
            assert_eq!(c.tap(0, 0, 0), None);
            c.tap(3, 47, 0);
            c.tap(3, 57, 1);
            c.tap(3, 53, 8000 + movement);
            if second {
                c.tap(3, 47, 1);
                c.tap(3, 57, 2);
                c.tap(3, 57, -1);
                c.tap(3, 47, 0);
            }
            assert_eq!(c.tap(0, 0, 0), None);
            c.tap(3, 57, -1);
            assert_eq!(c.tap(0, 0, 0), expected);
            assert_eq!(c.tap(0, 0, 0), None);
        }
    }
    #[test]
    fn swipe_latches_and_replacement_rebases() {
        let mut c = Contacts::default();
        let mut frame = |x, id| {
            for i in 0..3 {
                c.event(3, 47, i);
                c.event(3, 57, if i == 0 { id } else { i });
                c.event(3, 53, x + i * 500);
                c.event(3, 54, 6000);
            }
            c.event(0, 0, 0)
        };
        assert_eq!(frame(22000, 0), None);
        assert_eq!(frame(11000, 4), None);
        assert_eq!(frame(9000, 4), None);
        assert_eq!(frame(5000, 4), Some(Gesture::Column(true)));
        assert_eq!(frame(20000, 4), None);
    }
}
