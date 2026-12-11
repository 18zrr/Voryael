//! Integer-only transitions sampled against a monotonic 100 Hz clock.

/// Software compositor quality budget, independent of the display refresh rate.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Preset {
    Balanced,
    Economy,
    Fluid,
}

impl Preset {
    /// Next user-selectable budget.
    pub fn next(self) -> Self {
        match self {
            Self::Balanced => Self::Economy,
            Self::Economy => Self::Fluid,
            Self::Fluid => Self::Balanced,
        }
    }

    /// Name used by Settings and Control Center.
    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::Economy => "Economy",
            Self::Fluid => "Fluid",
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
            Self::Fluid => 20,
        }
    }
}

/// A retargetable ease-out from one coverage value to another.
#[derive(Clone, Copy)]
pub struct Transition {
    from: u8,
    to: u8,
    start: u64,
    duration: u64,
    value: u8,
}

impl Transition {
    /// Initially inactive (zero coverage).
    pub const OFF: Self = Self {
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
        let weight = remaining * remaining;
        let total = self.duration * self.duration;
        ((u64::from(self.from) * weight + u64::from(self.to) * (total - weight)) / total) as u8
    }

    /// Update the target at the current time. Returns whether another sample is needed.
    pub fn advance(&mut self, on: bool, now: u64, duration: u64) -> bool {
        let target = if on { 255 } else { 0 };
        if self.to != target || self.duration != duration {
            self.from = self.sample(now);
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
