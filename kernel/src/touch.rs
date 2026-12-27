//! Optional modern VirtIO multitouch input. Setup releases the queue before the shell starts.
use crate::{
    display::queue::Queue,
    pci::{self, device::{Function, Identity, Result}},
};
use voryael_ui::gestures::{Contacts, Gesture};

pub(crate) struct Touch {
    queue: Option<Queue>,
    contacts: Contacts,
}

// A failed reset cannot return DMA pages to the allocator. There is only
// one touch owner; do not probe again until reboot if it could still write.
static QUARANTINE: crate::sync::SpinLock<Option<Queue>> = crate::sync::SpinLock::new(None);

impl Touch {
    pub fn discover() -> Option<Self> {
        if !crate::wm::initialized() || crate::wm::safe_mode() {
            return None;
        }
        Self::open()
    }
    pub(crate) fn open() -> Option<Self> {
        if QUARANTINE.lock().is_some() { return None; }
        let mut found = None;
        pci::enumerate(|b, s, f, id, class| {
            if id != 0x1052_1af4 || class >> 16 != 0x0980 || found.is_some() {
                return;
            }
            if let Some(device) = Identity::read(Function(b, s, f)) {
                if let Err(e) = Self::resume(&mut found, Some(device)) {
                    crate::diagnostics::record(format_args!("[touch] {e}\n"), false);
                }
            }
        });
        found
    }

    pub(crate) fn check_suspend() -> Result<()> {
        if QUARANTINE.lock().is_some() { return Err("touch DMA ownership uncertain; restart required"); }
        Ok(())
    }

    pub(crate) fn suspend(slot: &mut Option<Self>) -> Result<Option<Identity>> {
        let device = slot.as_ref().and_then(|t| t.queue.as_ref()).map(|q| q.identity);
        *slot = None; // Drop stops the controller before releasing queue ownership.
        Self::check_suspend()?;
        Ok(device)
    }

    pub(crate) fn resume(slot: &mut Option<Self>, device: Option<Identity>) -> Result<()> {
        let Some(device) = device else { return Ok(()) };
        if slot.is_some() || QUARANTINE.lock().is_some() || device.ids != 0x1052_1af4
            || device.class >> 16 != 0x0980 || !device.present() {
            return Err("touch endpoint unavailable");
        }
        // Inspect the axes before stopping the device or granting DMA.
        // Other VirtIO input functions include keyboards and mice.
        let (_, _, cfg, _) = Queue::regions(device.function, 28)?;
        for axis in [47, 53, 54, 57] {
            cfg.set_byte(0, 0x12);
            cfg.set_byte(1, axis);
            if cfg.byte(2) < 20 || cfg.get(8) != 0 { return Ok(()); }
            let max = cfg.get(12);
            if (axis == 47 && max >= 16) || (matches!(axis, 53 | 54) && max != 32767) {
                return Ok(());
            }
        }
        let mut queue = Queue::open(device)?;
        if let Err(e) = queue.start_input() {
            // configure() cannot fail after enabling this ring.
            let _ = queue.reset();
            return Err(e);
        }
        crate::diagnostics::serial_puts("[touch] VirtIO contacts ready\n");
        *slot = Some(Self { queue: Some(queue), contacts: Contacts::default() });
        Ok(())
    }
    pub fn poll(&mut self) -> Option<Gesture> {
        self.receive(Contacts::event)
    }
    #[cfg(any(feature = "installer-media", feature = "installed-system"))]
    pub fn tap(&mut self) -> Option<(i32, i32)> {
        self.receive(Contacts::tap)
    }
    fn receive<T>(&mut self, process: fn(&mut Contacts, u16, u16, i32) -> Option<T>) -> Option<T> {
        let mut action = None;
        if self
            .queue
            .as_mut()?
            .input(|kind, code, value| {
                if let Some(g) = process(&mut self.contacts, kind, code, value) {
                    action = Some(g);
                }
            })
            .is_err()
        {
            self.stop();
            return None;
        }
        action
    }
    pub fn discard(&mut self) {
        let _ = self.poll();
        self.contacts = Contacts::default();
    }
    fn stop(&mut self) {
        if let Some(queue) = self.queue.take() {
            if queue.reset().is_err() {
                *QUARANTINE.lock() = Some(queue);
                crate::diagnostics::serial_puts("[touch] reset uncertain; DMA retained\n");
            }
        }
    }
}
impl Drop for Touch {
    fn drop(&mut self) {
        self.stop();
    }
}
