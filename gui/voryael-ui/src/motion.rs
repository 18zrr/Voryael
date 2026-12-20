//! Integer-only transitions sampled against a monotonic 100 Hz clock.

/// Software compositor quality budget, independent of the display refresh rate.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Preset {
    Balanced,
    Economy,
    Fluid,
    Ultra,
}

impl Preset {
    /// Next user-selectable budget.
    pub fn next(self) -> Self {
        match self {
            Self::Balanced => Self::Economy,
            Self::Economy => Self::Fluid,
            Self::Fluid => Self::Ultra,
            Self::Ultra => Self::Balanced,
        }
    }

    /// Name used by Settings and Control Center.
    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::Economy => "Economy",
            Self::Fluid => "Fluid",
            Self::Ultra => "Ultra",
        }
    }

    /// Maximum scheduled frames per second when there is work to present.
    pub fn fps(self) -> u64 {
        match self {
            Self::Economy => 30,
            _ => 60,
        }
    }

    /// Duration in timer ticks. Zero snaps even an in-flight transition.
    pub fn duration(self, reduce: bool) -> u64 {
        if reduce {
            return 0;
        }
        match self {
            Self::Balanced => 14,
            Self::Economy => 0,
            Self::Fluid | Self::Ultra => 20,
        }
    }
}

/// A retargetable ease-out from one coverage value to another.
#[derive(Clone, Copy)]
pub struct Transition {
    curve: u8,
    from: u8,
    to: u8,
    start: u64,
    duration: u64,
    value: u8,
}

impl Transition {
    /// Initially inactive (zero coverage).
    pub const OFF: Self = Self {
        curve: 0,
        from: 0,
        to: 0,
        start: 0,
        duration: 0,
        value: 0,
    };

    fn sample(&self, now: u64) -> u8 {
        let remaining = self.duration.saturating_sub(now.saturating_sub(self.start));
        if remaining == 0 {
            return self.to;
        }
        let d = self.duration;
        let (weight, total) = match self.curve {
            1 => (remaining, d),
            2 => (remaining * remaining * (3 * d - 2 * remaining), d * d * d),
            _ => (remaining * remaining, d * d),
        };
        ((u64::from(self.from) * weight + u64::from(self.to) * (total - weight)) / total) as u8
    }

    /// Update the target at the current time. Returns whether another sample is needed.
    pub fn advance(&mut self, on: bool, now: u64, duration: u64) -> bool {
        self.ease(on, now, duration, 0)
    }

    /// Retarget from the current sample when changing curve or speed.
    pub fn ease(&mut self, on: bool, now: u64, duration: u64, curve: u8) -> bool {
        let target = if on { 255 } else { 0 };
        if self.to != target || self.duration != duration || self.curve != curve {
            self.from = self.sample(now);
            self.curve = curve;
            self.start = now;
            self.duration = duration.min(100);
            self.to = target;
        }
        self.value = self.sample(now);
        self.value != self.to
    }

    /// Last sampled coverage, suitable for alpha blending.
    pub fn value(self) -> u8 {
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interruption_and_skipped_frames() {
        let mut fade = Transition::OFF;
        assert!(fade.advance(true, 20, 14));
        fade.advance(true, 27, 14);
        let halfway = fade.value();
        assert!(halfway > 128 && halfway < 255);
        assert!(fade.advance(false, 27, 14));
        assert_eq!(fade.value(), halfway);
        assert!(!fade.advance(false, 400, 14));
        assert_eq!(fade.value(), 0);
        fade.advance(true, 401, 14);
        assert!(!fade.advance(true, 403, 0));
        assert_eq!(fade.value(), 255);
    }
}

/// Fixed-step spring in 1/256 logical pixels, sampled at the kernel's 100 Hz.
/// Carry velocity across retargets. Integrate every elapsed tick up to 0.5 s.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    position: i64,
    velocity: i64,
    last: u64,
}
impl Spring {
    /// Start at rest.
    pub const fn new(value: i32, now: u64) -> Self {
        Self {
            position: value as i64 * 256,
            velocity: 0,
            last: now,
        }
    }
    /// A newly arrived input target did not exist during the idle interval.
    pub fn retarget(&mut self, now: u64) {
        self.last = self.last.max(now.saturating_sub(1));
    }
    /// Spring constants are percentages per tick. A zero stiffness snaps.
    pub fn sample(&mut self, goal: i32, now: u64, stiffness: i64, damping: i64) -> (i32, bool) {
        let ticks = now.saturating_sub(self.last);
        self.last = now.max(self.last);
        let target = i64::from(goal) * 256;
        if ticks > 50 || stiffness == 0 {
            self.position = target;
            self.velocity = 0;
        } else {
            for _ in 0..ticks {
                self.velocity = (self.velocity * (100 - damping.clamp(30, 90))
                    + (target - self.position) * stiffness.clamp(3, 30))
                    / 100;
                self.position += self.velocity;
                if (target - self.position).abs() < 96 && self.velocity.abs() < 48 {
                    self.position = target;
                    self.velocity = 0;
                    break;
                }
            }
        }
        (
            (self.position / 256) as i32,
            self.position != target || self.velocity != 0,
        )
    }
}
#[cfg(test)]
mod physics_tests {
    use super::*;
    #[test]
    fn reversal_and_stalls() {
        let mut s = Spring::new(0, 0);
        let (x, _) = s.sample(300, 3, 14, 55);
        assert!(x > 0 && x < 300);
        assert_eq!(s.sample(0, 3, 14, 55).0, x);
        assert_eq!(s.sample(0, 500, 14, 55), (0, false));
        assert_eq!(s.sample(23, 501, 0, 55), (23, false));
    }
    #[test]
    fn skipped_samples_agree() {
        let mut a = Spring::new(-1000, 0);
        let mut b = a;
        for t in 1..13 {
            a.sample(200, t, 15, 53);
        }
        assert_eq!(a.sample(200, 13, 15, 53), b.sample(200, 13, 15, 53));
    }
}
