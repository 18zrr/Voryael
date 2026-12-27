//! Voryael station owner. The ISR only wakes the BSP; firmware and station
//! work, including recovery, runs outside the socket lock.
use super::*;

struct Candidate {
    endpoint: Identity,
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
pub(crate) fn enabled() -> bool {
    RADIO.lock().as_ref().is_some_and(|d| d.enabled)
}
pub(crate) fn check_suspend() -> Reply {
    RADIO
        .lock()
        .as_ref()
        .map_or(Ok(()), |d| d.dma.check_suspend(d.enabled))
}
pub(crate) fn power_saving() -> bool {
    RADIO
        .lock()
        .as_ref()
        .is_some_and(|d| d.enabled && d.ps_applied.is_some_and(|p| p.0))
}
pub(crate) fn summary() -> String {
    let slot = RADIO.lock();
    let text = |msg: &str| crate::allocator::try_format(format_args!("{msg}")).unwrap_or_default();
    let Some(d) = slot.as_ref() else {
        return text(inactive());
    };
    let s = d.dev.status.lock();
    if d.scanning {
        return text("Scanning…");
    }
    if matches!(s.phase, Phase::Connected | Phase::Connecting) {
        return crate::allocator::try_format(format_args!(
            "{} · {} dBm · {}",
            Ssid(&s.ssid),
            s.signal,
            s.security
        ))
        .unwrap_or_default();
    }
    if !s.message.is_empty() {
        return text(&s.message);
    }
    text(s.phase.name())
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
    let Some(endpoint) = Identity::read(func) else {
        return;
    };
    if endpoint.class >> 16 != 0x0280
        || fw::Platform::from_pci(endpoint.ids as u16, (endpoint.ids >> 16) as u16)
            != Some(platform)
    {
        return;
    }
    let mut slot = PCI.lock();
    if preferred || slot.is_none() {
        *slot = Some(Candidate {
            endpoint,
            platform,
            bar,
        })
    }
}

// Station callbacks cannot return entropy errors. Seed before entering
// the state machine, so unavailable CPU entropy never produces a weak nonce.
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
        if !c.endpoint.present() {
            return Err("Wi-Fi endpoint changed");
        }
        let func = c.endpoint.function;
        func.power_up()?;
        if !c.endpoint.drain() {
            return Err("Wi-Fi PCI drain failed");
        }
        let bar = match c.bar {
            Some(bar) => bar,
            None => *c.bar.insert(func.bar0()?),
        };
        *slot = Some(
            prepare(c.endpoint, bar, c.platform)
                .map_err(|_| "Unsupported RF, MAC, BAR or DMA allocation")?,
        );
    }
    if let Some(d) = slot.as_mut() {
        if d.dma.quarantined() {
            return Err(ownership::UNCERTAIN);
        }
        if on && !d.enabled {
            if !d.dev.endpoint.memory_enabled() {
                return Err("Wi-Fi endpoint changed");
            }
            d.enabled = true;
            d.fw_attempts = 0;
            d.retry_at = 0;
            d.dev.set_phase(Phase::Starting, "");
        } else if !on {
            if !d.halt() {
                return Err(ownership::UNCERTAIN);
            }
            d.enabled = false;
            d.want = None;
            d.reconnect = Default::default();
            *d.dev.req.lock() = Requests::default();
            d.dev.status.lock().results.clear();
            d.dev.set_phase(Phase::Off, "");
        }
    }
    Ok(())
}
pub(crate) fn shutdown() {
    if let Err(e) = radio(false) {
        log!("[iwlwifi] shutdown: {e}");
    }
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
    d.want.as_ref()?.try_copy()
}
pub(crate) fn networks() -> Vec<(String, Vec<u8>, Security)> {
    let slot = RADIO.lock();
    let Some(d) = slot.as_ref().filter(|d| !d.scanning) else {
        return Vec::new();
    };
    let st = d.dev.status.lock();
    let mut rows = Vec::new();
    let Some(entries) = ordered(&st.results) else {
        return rows;
    };
    if rows.try_reserve_exact(st.results.len()).is_err() {
        return rows;
    }
    for e in entries {
        let mode = ie::security(e.bss.capability, &e.bss.ies);
        let mut ssid = Vec::new();
        if ssid.try_reserve_exact(e.bss.ssid.len()).is_err() {
            break;
        }
        ssid.extend_from_slice(&e.bss.ssid);
        let label = if ssid.is_empty() {
            b"Hidden".as_slice()
        } else {
            &ssid
        };
        let Ok(line) = crate::allocator::try_format(format_args!(
            "{}  {} dBm  {}",
            Ssid(label),
            e.signal,
            mode.name()
        )) else {
            break;
        };
        rows.push((line, ssid, mode));
    }
    rows
}
pub(crate) fn disconnect() {
    if let Some(d) = RADIO.lock().as_mut() {
        d.want = None;
        d.reconnect = Default::default();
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
fn inactive() -> &'static str {
    if PCI.lock().is_some() {
        "Radio off"
    } else {
        "No supported radio"
    }
}

pub(crate) fn report(scan: bool) -> Result<String, &'static str> {
    let owner = RADIO.lock();
    crate::allocator::try_write(|out| {
        match owner.as_ref() {
            Some(d) => d.dev.status(out)?,
            None => out.write_str(inactive())?,
        }
        if scan {
            out.write_str("\n")?;
            if let Some(d) = owner.as_ref() {
                d.dev.scan_results_text(out)?;
            }
        }
        Ok(())
    })
}

pub(crate) fn status() -> alloc::borrow::Cow<'static, str> {
    match report(false) {
        Ok(text) => alloc::borrow::Cow::Owned(text),
        Err(e) => alloc::borrow::Cow::Borrowed(e),
    }
}
pub(crate) fn poll() {
    let mut slot = RADIO.lock();
    let Some(d) = slot.as_mut().filter(|d| d.enabled && now() >= d.retry_at) else {
        return;
    };
    if d.fw.is_none() {
        if !d.dev.endpoint.memory_enabled() {
            d.recover(EINVAL);
            return;
        }
        if d.trans.rfkill() {
            d.dev.set_phase(Phase::Failed, "RF-kill switch active");
            d.retry_at = now() + 1000;
            return;
        }
        if let Err(e) = d.boot() {
            d.recover(e);
            return;
        }
        if !d.registered {
            if net::register_radio(Radio(d.dev.clone())).is_err() {
                d.recover(ENOMEM);
                return;
            }
            d.registered = true;
        }
        d.reconnect_later();
    }
    if let Err(e) = d.service() {
        d.recover(e)
    }
}
impl Driver {
    pub(super) fn halt(&mut self) -> bool {
        if self.dma.quarantined() {
            return false;
        }
        // Close the socket transmitter before touching the hardware. Never
        // reset through a stale BAR or change a replacement function's PCI
        // command word. The static driver retains every uncertain grant.
        {
            let mut l = self.dev.link.lock();
            l.connected = false;
            l.ptk = false;
        }
        let endpoint = self.dev.endpoint;
        let active = self.dma.active();
        let stopped = self.dma.stop(
            || endpoint.memory_enabled() && self.trans.quiesce(),
            || endpoint.drain(),
        );
        if stopped && active {
            self.trans.release();
            self.dev.link.lock().clear_queues();
        }
        self.trans.pending.clear();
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
            s.power = "";
            s.country.clear();
            s.results.clear();
            s.ssid.clear();
            s.bssid = [0; 6];
        }
        self.ps_applied = None;
        self.reset_link_state();
        self.dev.rxq.lock().clear();
        if !stopped {
            self.enabled = false;
            self.want = None;
            self.reconnect = Default::default();
            *self.dev.req.lock() = Requests::default();
            self.dev.set_phase(Phase::Failed, ownership::UNCERTAIN);
            log!("[iwlwifi] reset or PCI drain unconfirmed; DMA retained");
        }
        stopped
    }
    pub(super) fn recover(&mut self, e: i32) {
        if !self.halt() {
            return;
        }
        self.fw_attempts += 1;
        self.retry_at = now() + 1000 * self.fw_attempts as u64;
        if self.fw_attempts >= 3 || e == EINVAL {
            self.enabled = false;
            self.want = None;
            self.reconnect = Default::default();
            *self.dev.req.lock() = Requests::default();
        }
        let reason = match e {
            EINVAL => "firmware, SKU or regulatory mismatch",
            ETIMEDOUT => "firmware timeout",
            ENETDOWN => "radio blocked",
            ENOMEM => "device or network allocation failed",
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
    fn shutdown(&mut self) -> Result<(), &'static str> {
        Ok(())
    } // Stopped by its radio owner.
}
