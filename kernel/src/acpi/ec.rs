//! ACPI embedded controller, read-only RD_EC transactions (ACPI 6.5 §12).
//! The caller must own the verified dedicated EC command/data pair. No
//! writes to EC memory, event acknowledgements, or burst-mode changes.

pub(super) trait Port {
    fn status(&mut self) -> u8;
    fn command_read(&mut self);
    fn index(&mut self, offset: u8);
    fn data(&mut self) -> u8;
    fn expired(&mut self) -> bool;
}

pub(super) struct Reader<P> {
    port: P,
    outstanding: bool,
    remaining: u8,
}

impl<P: Port> Reader<P> {
    pub(super) fn new(port: P) -> Self {
        Self { port, outstanding: false, remaining: 64 }
    }

    fn wait(&mut self, data: bool) -> Option<()> {
        for _ in 0..100_000 {
            if self.port.expired() { break; }
            let status = self.port.status();
            if status & 0x10 != 0 { return None; } // burst mode or missing
            if status & 2 == 0 { // input consumed
                if (status & 1 != 0) == data { return Some(()); }
                if !data { return None; } // unexpected output belongs to firmware
            }
            core::hint::spin_loop();
        }
        None
    }

    pub(super) fn read(&mut self, offset: u8) -> Option<u8> {
        if self.outstanding || self.port.expired() || self.port.status() & 0x73 != 0 {
            return None;
        }
        self.remaining = self.remaining.checked_sub(1)?;
        self.outstanding = true;
        self.port.command_read();
        self.wait(false)?;
        self.port.index(offset);
        self.wait(true)?;
        let value = self.port.data();
        self.outstanding = false;
        Some(value)
    }

    /// Once an issued command times out, a later response cannot be
    /// attributed safely. The owner must disable further reads.
    pub(super) fn uncertain(&self) -> bool { self.outstanding }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Controller {
        state: u8,
        polls: u32,
        commands: u32,
        offset: u8,
        limit: u32,
    }

    impl Port for Controller {
        fn status(&mut self) -> u8 {
            self.polls += 1;
            match self.state {
                1 | 3 => { self.state += 1; 2 }
                4 => 1,
                0 | 2 => 0,
                other => other,
            }
        }
        fn command_read(&mut self) {
            assert_eq!(self.state, 0);
            self.state = 1;
            self.commands += 1;
        }
        fn index(&mut self, offset: u8) {
            assert_eq!(self.state, 2);
            self.state = 3;
            self.offset = offset;
        }
        fn data(&mut self) -> u8 {
            assert_eq!(self.state, 4);
            self.state = 0;
            !self.offset
        }
        fn expired(&mut self) -> bool { self.polls >= self.limit }
    }

    #[test]
    fn controller_refuses_foreign_work_and_late_data() {
        let reader = |state, limit| Reader::new(Controller { state, polls: 0, commands: 0, offset: 0, limit });
        for state in [0x10, 0x20, 0x40, 0xff, 4] {
            let mut r = reader(state, 16);
            assert_eq!(r.read(1), None);
            assert!(!r.uncertain() && r.port.commands == 0);
        }
        for limit in 1..5 {
            let mut r = reader(0, limit);
            assert_eq!(r.read(3), None);
            assert!(r.uncertain());
            r.port.limit = 99;
            assert_eq!(r.read(7), None);
            assert_eq!(r.port.commands, 1);
        }
        let mut r = reader(0, 1000);
        for i in 0..64 { assert_eq!(r.read(i), Some(!i)); }
        assert_eq!(r.read(9), None);
        assert_eq!(r.port.commands, 64);
        assert!(!r.uncertain());
    }
}
