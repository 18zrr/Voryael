//! Optional modern VirtIO multitouch input. Setup releases the queue before the shell starts.
use crate::{
    display::queue::Queue,
    pci::{self, device::Function},
};
use voryael_ui::gestures::{Contacts, Gesture};

pub(crate) struct Touch {
    queue: Queue,
    contacts: Contacts,
    enabled: bool,
}

impl Touch {
    pub fn discover() -> Option<Self> {
        if !crate::wm::initialized() || crate::wm::safe_mode() {
            return None;
        }
        Self::open()
    }
    pub(crate) fn open() -> Option<Self> {
        let mut found = None;
        pci::enumerate(|b, s, f, id, _| {
            if id != 0x1052_1af4 || found.is_some() {
                return;
            }
            let Ok(mut queue) = Queue::open(Function(b, s, f)) else {
                return;
            };
            let cfg = queue.device;
            // Only claim MT devices with zero-based normalized axes. Avoid
            // resetting unrelated VirtIO keyboards, tablets and mice.
            if !cfg.contains(0, 28) {
                return;
            }
            for axis in [47, 53, 54, 57] {
                cfg.set_byte(0, 0x12);
                cfg.set_byte(1, axis);
                if cfg.byte(2) < 20 || cfg.get(8) != 0 {
                    return;
                }
                let max = cfg.get(12);
                if (axis == 47 && max >= 16) || (matches!(axis, 53 | 54) && max != 32767) {
                    return;
                }
            }
            if queue.start_input().is_err() {
                let _ = queue.reset();
                return;
            }
            crate::diagnostics::serial_puts("[touch] VirtIO contacts ready\n");
            found = Some(Self {
                queue,
                contacts: Contacts::default(),
                enabled: true,
            });
        });
        found
    }
    pub fn poll(&mut self) -> Option<Gesture> {
        self.receive(Contacts::event)
    }
    #[cfg(any(feature = "installer-media", feature = "installed-system"))]
    pub fn tap(&mut self) -> Option<(i32, i32)> {
        self.receive(Contacts::tap)
    }
    fn receive<T>(&mut self, process: fn(&mut Contacts, u16, u16, i32) -> Option<T>) -> Option<T> {
        if !self.enabled {
            return None;
        }
        let mut action = None;
        if self
            .queue
            .input(|kind, code, value| {
                if let Some(g) = process(&mut self.contacts, kind, code, value) {
                    action = Some(g);
                }
            })
            .is_err()
        {
            self.enabled = false;
            let _ = self.queue.reset();
            return None;
        }
        action
    }
    pub fn discard(&mut self) {
        let _ = self.poll();
        self.contacts = Contacts::default();
    }
}
impl Drop for Touch {
    fn drop(&mut self) {
        let _ = self.queue.reset();
    }
}
