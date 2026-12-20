//! Voryael station owner. The ISR only wakes the BSP; firmware and station
//! work, including recovery, runs outside the socket lock.
use super::*;
use alloc::boxed::Box;

struct Candidate {
    func: Function,
    platform: fw::Platform,
    bar: Option<Bar>,
}
static PCI: Mutex<Option<Candidate>> = Mutex::new(None);
static RADIO: Mutex<Option<Driver>> = Mutex::new(None);
static CHANGE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
pub(super) fn changed() {
    CHANGE.fetch_add(1, Ordering::Relaxed);
    crate::wm::invalidate();
}
#[cfg(any(feature = "installer-media", feature = "installed-system"))]
pub(crate) fn revision() -> usize {
    CHANGE.load(Ordering::Relaxed)
}
#[cfg(any(feature = "installer-media", feature = "installed-system"))]
pub(crate) fn enabled() -> bool {
    RADIO.lock().as_ref().is_some_and(|d| d.enabled)
}
pub(crate) fn power_saving() -> bool {
    RADIO
        .lock()
        .as_ref()
        .is_some_and(|d| d.enabled && d.ps_applied.is_some_and(|p| p.0))
}
pub(crate) fn summary() -> String {
    let slot = RADIO.lock();
    let Some(d) = slot.as_ref() else {
        return if PCI.lock().is_some() {
            "Radio off".into()
        } else {
            "No supported radio".into()
        };
    };
    let s = d.dev.status.lock();
    if d.scanning {
        return "Scanning…".into();
    }
    if matches!(s.phase, Phase::Connected | Phase::Connecting) {
        return format!("{} · {} dBm · {}", ssid_str(&s.ssid), s.signal, s.security);
    }
    if !s.message.is_empty() {
        return s.message.clone();
    }
    s.phase.name().into()
}
pub(crate) fn network_count() -> usize {
    RADIO
        .lock()
        .as_ref()
        .filter(|d| !d.scanning)
        .map_or(0, |d| d.dev.status.lock().results.len())
}
type Reply = Result<(), &'static str>;

pub(crate) fn candidate(func: Function, platform: fw::Platform, preferred: bool, bar: Option<Bar>) {
    let mut slot = PCI.lock();
    if preferred || slot.is_none() {
        *slot = Some(Candidate {
            func,
            platform,
            bar,
        })
    }
}

// Station callbacks cannot return entropy errors. Seed before entering
// the state machine, so a failed RDRAND never produces a weak nonce.
pub(super) fn random_stream() -> KResult<impl FnMut(&mut [u8])> {
    use chacha20::cipher::{KeyIvInit, StreamCipher};
    let mut seed = Zeroizing::new([0; 32]);
    crate::native::fill_random(&mut *seed).map_err(|_| EIO)?;
    let mut stream = chacha20::ChaCha20::new((&*seed).into(), &Default::default());
    Ok(move |bytes: &mut [u8]| {
        bytes.fill(0);
        stream.apply_keystream(bytes)
    })
}

pub(crate) fn radio(on: bool) -> Reply {
    let mut slot = RADIO.lock();
    if slot.is_none() && on {
        // MMIO mappings last for the lifetime of the kernel. A rejected
        // RF variant or failed allocation must not consume a BAR per retry.
        let mut pci = PCI.lock();
        let c = pci.as_mut().ok_or("No supported Intel Gen3 adapter")?;
        c.func.power_up()?;
        let bar = match c.bar {
            Some(bar) => bar,
            None => *c.bar.insert(c.func.bar0()?),
        };
        *slot = Some(
            prepare(c.func, bar, c.platform)
                .map_err(|_| "Unsupported RF, MAC, BAR or DMA allocation")?,
        );
    }
    if let Some(d) = slot.as_mut() {
        if on && !d.enabled {
            d.enabled = true;
            d.fw_attempts = 0;
            d.retry_at = 0;
            d.dev.set_phase(Phase::Starting, "");
        } else if !on {
            if d.enabled {
                d.halt();
            }
            d.enabled = false;
            d.want = None;
            *d.dev.req.lock() = Requests::default();
            d.dev.status.lock().results.clear();
            d.dev.set_phase(Phase::Off, "");
        }
    }
    Ok(())
}
pub(crate) fn shutdown() {
    let _ = radio(false);
}
pub(crate) fn scan() -> Reply {
    radio(true)?;
    let owner = RADIO.lock();
    let d = owner.as_ref().ok_or("Radio disabled")?;
    if d.scanning
        || matches!(
            d.dev.status.lock().phase,
            Phase::Connecting | Phase::Scanning
        )
    {
        return Err("Radio busy");
    }
    d.dev.req.lock().scan = true;
    Ok(())
}
pub(crate) fn connect(profile: Credentials) -> Reply {
    radio(true)?;
    let owner = RADIO.lock();
    let d = owner.as_ref().ok_or("Radio disabled")?;
    if d.scanning {
        return Err("Wait for scan to finish");
    }
    *d.dev.req.lock() = Requests {
        connect: Some(profile),
        ..Default::default()
    };
    Ok(())
}
pub(crate) fn current() -> Option<Credentials> {
    let owner = RADIO.lock();
    let d = owner.as_ref()?;
    if !d.dev.link.lock().connected {
        return None;
    }
    d.want.clone()
}
pub(crate) fn networks() -> Vec<(String, Vec<u8>, Security)> {
    let slot = RADIO.lock();
    let Some(d) = slot.as_ref().filter(|d| !d.scanning) else {
        return Vec::new();
    };
    let st = d.dev.status.lock();
    let mut rows: Vec<_> = st.results.iter().collect();
    rows.sort_by_key(|e| -(e.signal as i16));
    rows.into_iter()
        .map(|e| {
            let mode = ie::security(e.bss.capability, &e.bss.ies);
            let name = if e.bss.ssid.is_empty() {
                "Hidden".into()
            } else {
                ssid_str(&e.bss.ssid)
            };
            (
                format!("{name}  {} dBm  {}", e.signal, mode.name()),
                e.bss.ssid.clone(),
                mode,
            )
        })
        .collect()
}
pub(crate) fn disconnect() {
    if let Some(d) = RADIO.lock().as_mut() {
        d.want = None;
        d.reconnect_at = 0;
        *d.dev.req.lock() = Requests {
            disconnect: true,
            ..Default::default()
        };
    }
}
#[cfg(feature = "installed-system")]
pub(crate) fn forget(ssid: &[u8]) {
    let matches = RADIO.lock().as_ref().is_some_and(|d| {
        d.want.as_ref().is_some_and(|p| p.ssid == ssid)
            || d.dev
                .req
                .lock()
                .connect
                .as_ref()
                .is_some_and(|p| p.ssid == ssid)
    });
    if matches {
        disconnect()
    }
}
pub(crate) fn power(save: bool) -> Reply {
    let owner = RADIO.lock();
    let d = owner
        .as_ref()
        .filter(|d| d.enabled)
        .ok_or("Radio disabled")?;
    d.dev
        .power_mode
        .store(if save { PS_ON } else { PS_OFF }, Ordering::Relaxed);
    d.dev.req.lock().power = true;
    Ok(())
}
pub(crate) fn results() -> String {
    RADIO
        .lock()
        .as_ref()
        .map(|d| d.dev.scan_results_text())
        .unwrap_or_default()
}
pub(crate) fn status() -> String {
    RADIO.lock().as_ref().map_or_else(
        || {
            if PCI.lock().is_some() {
                "Radio off".into()
            } else {
                "No supported radio".into()
            }
        },
        |d| d.dev.status(),
    )
}
pub(crate) fn poll() {
    let mut slot = RADIO.lock();
    let Some(d) = slot.as_mut().filter(|d| d.enabled && now() >= d.retry_at) else {
        return;
    };
    if d.fw.is_none() {
        if d.trans.rfkill() {
            d.dev.set_phase(Phase::Failed, "RF-kill switch active");
            d.retry_at = now() + 1000;
            return;
        }
        d.func.enable();
        let mode = d.func.msi(82).unwrap_or("poll");
        log!("[iwlwifi] {mode}");
        if let Err(e) = d.boot() {
            d.recover(e);
            return;
        }
        if !d.registered {
            net::register(Box::new(Radio(d.dev.clone())));
            d.registered = true;
        }
        if d.want.is_some() && d.reconnect_at == 0 {
            d.reconnect_later()
        }
    }
    if let Err(e) = d.service() {
        d.recover(e)
    }
}
impl Driver {
    pub(super) fn halt(&mut self) {
        self.func.stop_dma();
        self.trans.stop();
        self.fw = None;
        self.channels.clear();
        self.sta = None;
        self.bound = false;
        self.igtk = false;
        self.sta_added = false;
        self.scan_for_connect = false;
        self.scanning = false;
        {
            let mut s = self.dev.status.lock();
            s.power.clear();
            s.country.clear();
            s.results.clear();
            s.ssid.clear();
            s.bssid = [0; 6];
        }
        self.reconnect_at = 0;
        self.ps_applied = None;
        self.reset_link_state();
        let mut l = self.dev.link.lock();
        l.connected = false;
        l.ptk = false;
        l.clear_queues();
        self.dev.rxq.lock().clear();
    }
    pub(super) fn recover(&mut self, e: i32) {
        self.halt();
        self.fw_attempts += 1;
        self.retry_at = now() + 1000 * self.fw_attempts as u64;
        if self.fw_attempts >= 3 || e == EINVAL {
            self.enabled = false;
            self.want = None;
            *self.dev.req.lock() = Requests::default();
        }
        let reason = match e {
            EINVAL => "firmware, SKU or regulatory mismatch",
            ETIMEDOUT => "firmware timeout",
            ENETDOWN => "radio blocked",
            ENOMEM => "DMA allocation failed",
            _ => "device or command error",
        };
        self.dev.set_phase(Phase::Failed, reason);
        log!("[iwlwifi] {reason} ({e})");
    }
}

struct Radio(Arc<Iwl>);
impl net::NetDevice for Radio {
    fn driver(&self) -> &'static str {
        "iwlwifi"
    }
    fn wireless(&self) -> bool {
        true
    }
    fn mac(&self) -> [u8; 6] {
        self.0.mac
    }
    fn link_up(&self) -> bool {
        self.0.link.lock().connected
    }
    fn tx_ready(&mut self) -> bool {
        let l = self.0.link.lock();
        l.connected && l.txq.iter().flatten().all(|q| q.space() >= 2)
    }
    fn transmit(&mut self, frame: &[u8]) -> bool {
        self.0.transmit(frame).is_ok()
    }
    fn receive(&mut self, out: &mut [u8]) -> Option<usize> {
        let frame = self.0.rxq.lock().pop_front()?;
        out.get_mut(..frame.len())?.copy_from_slice(&frame);
        Some(frame.len())
    }
    fn shutdown(&mut self) {} // Owner stopped before the socket registry.
}
