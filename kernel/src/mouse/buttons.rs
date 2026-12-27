//! The desktop sees a single pointer, but a release belongs to the device
//! which sent it. In particular an idle report from another device cannot
//! re-arm a button that was held while the session was locked.
pub(crate) struct Buttons<const N: usize> {
    down: [u8; N],
    ignored: [u8; N],
    pub(crate) visible: u8,
}

impl<const N: usize> Buttons<N> {
    pub(crate) const fn new() -> Self {
        Self { down: [0; N], ignored: [0; N], visible: 0 }
    }

    pub(crate) fn isolate(&mut self) {
        self.ignored = self.down;
        self.visible = 0;
    }

    pub(crate) fn report(&mut self, device: usize, down: u8, inherited: bool) -> (u8, u8) {
        self.down[device] = down;
        if inherited {
            self.ignored[device] = down;
        } else {
            self.ignored[device] &= down;
        }
        let previous = self.visible;
        self.visible = self.down.iter().zip(&self.ignored)
            .fold(0, |mask, (&buttons, &ignore)| mask | (buttons & !ignore));
        (self.visible & !previous, previous & !self.visible)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_buttons_rearm_only_on_their_own_device() {
        let mut b = Buttons::<3>::new();
        assert_eq!(b.report(1, 3, false), (3, 0));
        b.isolate();
        b.isolate();
        assert_eq!(b.visible, 0);
        assert_eq!(b.report(0, 0, false), (0, 0));
        assert_eq!(b.report(1, 3, false), (0, 0));
        assert_eq!(b.report(2, 1, false), (1, 0));
        assert_eq!(b.report(1, 1, false), (0, 0));
        assert_eq!(b.report(1, 3, false), (2, 0));
        assert_eq!(b.report(2, 0, false), (0, 1));
        assert_eq!(b.report(1, 0, false), (0, 2));
        assert_eq!(b.report(1, 3, false), (3, 0));
        assert_eq!(b.report(0, 2, false), (0, 0));
        assert_eq!(b.report(1, 0, false), (0, 1));
        assert_eq!(b.report(0, 0, false), (0, 2));
    }

    #[test]
    fn packet_straddling_transition_cannot_start_a_click() {
        let mut b = Buttons::<2>::new();
        b.isolate();
        assert_eq!(b.report(0, 1, true), (0, 0));
        assert_eq!(b.report(0, 1, false), (0, 0));
        assert_eq!(b.report(0, 0, false), (0, 0));
        assert_eq!(b.report(0, 1, false), (1, 0));
    }
}
