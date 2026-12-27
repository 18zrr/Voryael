// SPDX-License-Identifier: GPL-2.0-or-later
// Ported from RustOS 13da151; see LICENSES/RustOS.md.
//! Intel Wi-Fi 6/6E (AX210 family, "iwlwifi" MVM firmware) station driver.
//!
//! The transport (`trans`) boots the firmware and moves packets; the
//! firmware does the 802.11 MAC work (scanning, channel switching, ACKs,
//! CCMP/GCMP encryption, rate scaling). Authentication, association and
//! the WPA2/WPA3 handshakes run in the host on top of `wlan::sta`.
//!
//! One BSP owner drives the transport from the network poll loop.
macro_rules! log {
    ($($arg:tt)*) => { crate::diagnostics::record(format_args!("{}\n",format_args!($($arg)*)), false) }
}
mod control;
mod ownership;
mod time;
mod trans;
use crate::{
    net,
    pci::device::{Bar, Function, Identity},
    sync::SpinLock as Mutex,
};
use alloc::collections::VecDeque;
pub(crate) use control::*;
use wlan::profile::Credentials;
use wlan::{fw, mvm};
use zeroize::Zeroizing;
type KResult<T> = Result<T, i32>;
const EINVAL: i32 = -22;
const ENOMEM: i32 = -12;
const ENETDOWN: i32 = -100;
const EIO: i32 = -5;
const ETIMEDOUT: i32 = -110;
const EAGAIN: i32 = -11;
const EMSGSIZE: i32 = -90;
fn param(name: &str) -> Option<&'static str> {
    crate::limine::cmdline()
        .split_ascii_whitespace()
        .find_map(|s| s.strip_prefix(name)?.strip_prefix('='))
}
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::{AtomicU8, Ordering};
use fw::Firmware;
use mvm::*;
use trans::{Packet, Trans, TxQueue};
use triomphe::Arc;
use wlan::ba::{self, Action, Reorder, Replay, Verdict};
use wlan::caps::{self, Ac, Mode, Profile, Width};
use wlan::chan::{self, Band};
use wlan::frame::BssInfo;
use wlan::ie::{self, Cipher, Security};
use wlan::sta::{Output, State, Station};

/// Explicit power-save policy; no platform battery service is available.
const PS_ON: u8 = 1;
const PS_OFF: u8 = 2;

/// AX210-family minimums: 128 regular descriptors, 1024 for HE BA.
const BA_QUEUE_SIZE: usize = 1024;
const AC_QUEUE_SIZE: usize = 128;
const MGMT_QUEUE_SIZE: usize = 128;
/// Frames on a TID before a TX block-ack session is requested.
const BA_TRIGGER_FRAMES: u32 = 16;
/// The firmware aggregates only with a peer buffer of at least 64 frames.
const BA_MIN_BUF: u16 = 64;
const TX_SLOT: usize = 2560;
const SCAN_TIMEOUT_MS: u64 = 12_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Off,
    Starting,
    Idle,
    Scanning,
    Connecting,
    Connected,
    Failed,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Off => "off",
            Phase::Starting => "starting",
            Phase::Idle => "disconnected",
            Phase::Scanning => "scanning",
            Phase::Connecting => "connecting",
            Phase::Connected => "connected",
            Phase::Failed => "failed",
        }
    }
}

#[derive(Clone)]
struct ScanEntry {
    bss: BssInfo,
    signal: i8,
    seen: u64,
}

/// State shared with the transmit path.
struct Link {
    connected: bool,
    bssid: [u8; 6],
    qos: bool,
    band_5g: bool,
    ptk: bool,
    tx_ant: u32,
    /// TX rate_n_flags format v2 (TX_CMD version 9+).
    rate_v2: bool,
    /// Data queues per access category (index `caps::Ac`).
    txq: [Option<TxQueue>; 4],
    mgmt_q: Option<TxQueue>,
    /// Next sequence number per TID (8 = non-QoS data).
    seq: [u16; 9],
    mgmt_seq: u16,
    /// Frames sent per TID (to start aggregation on busy TIDs).
    tid_frames: [u32; 8],
    tx_errors: u64,
}

impl Link {
    fn clear_queues(&mut self) {
        self.txq = [None, None, None, None];
        self.mgmt_q = None;
    }
    fn queues(&mut self) -> impl Iterator<Item = &mut TxQueue> {
        self.txq
            .iter_mut()
            .chain(core::iter::once(&mut self.mgmt_q))
            .flatten()
    }
    /// Build the data frame for `eth` on the queue of its access category:
    /// (frame, access category index).
    fn data_frame(&mut self, eth: &[u8]) -> Option<(Vec<u8>, usize)> {
        let (tid, ac) = if self.qos {
            let ac = Ac::from_tid(wlan::frame::tid_for_ethernet(eth));
            let ac = if self.txq[ac as usize].is_some() {
                ac
            } else {
                Ac::Be
            };
            (Some(ac.tid()), ac as usize)
        } else {
            (None, Ac::Be as usize)
        };
        let si = tid.map_or(8, |t| t as usize);
        let seq = self.seq[si];
        let mut frame = wlan::frame::data_frame(eth, self.bssid, tid, seq)?;
        self.seq[si] = wlan::ba::sn_inc(seq);
        if let Some(t) = tid {
            self.tid_frames[t as usize] = self.tid_frames[t as usize].saturating_add(1);
        }
        if self.ptk {
            // The firmware inserts the CCMP/GCMP header and encrypts frames
            // marked Protected (as mac80211 marks them).
            frame[1] |= 0x40;
        }
        Some((frame, ac))
    }
}

#[derive(Default)]
struct Requests {
    scan: bool,
    connect: Option<Credentials>,
    disconnect: bool,
    /// The power-save policy changed.
    power: bool,
}

struct Status {
    phase: Phase,
    ssid: Vec<u8>,
    bssid: [u8; 6],
    channel: u8,
    band: Band,
    signal: i8,
    security: &'static str,
    message: String,
    firmware: String,
    results: Vec<ScanEntry>,
    /// Negotiated mode ("802.11ax 80 MHz 2x2") and last TX rate.
    link_info: caps::Description,
    rate: caps::Description,
    /// Regulatory domain from the firmware.
    country: String,
    /// Power save as applied ("on", "off"), with the reason.
    power: &'static str,
}

pub struct Iwl {
    endpoint: Identity,
    mac: [u8; 6],
    mmio: u64,
    link: Mutex<Link>,
    rxq: Mutex<VecDeque<Vec<u8>>>,
    req: Mutex<Requests>,
    status: Mutex<Status>,

    /// PS_ON / PS_OFF.
    power_mode: AtomicU8,
}

fn prepare(endpoint: Identity, bar: Bar, platform: fw::Platform) -> KResult<Driver> {
    if !endpoint.memory_enabled() || !bar.contains(0, 0x280c) {
        return Err(EINVAL);
    }
    let mmio = bar.base() as u64;
    let rev = bar.get(trans::CSR_HW_REV as usize);
    let rf = bar.get(trans::CSR_HW_RF_ID as usize);
    let family = fw::family(platform.integrated(), rev, rf).ok_or_else(|| {
        log!("[iwlwifi] unsupported MAC/RF combination rev={rev:x} rf={rf:x}");
        EINVAL
    })?;
    let t = Trans::new(mmio, platform, rev, rf).ok_or(ENOMEM)?;
    let mac = t.mac_address();
    if !net::valid_mac(mac) {
        return Err(EINVAL);
    }
    log!(
        "[iwlwifi] rev={:x} rf={:x} family={family}",
        t.hw_rev,
        t.hw_rf_id
    );
    let iwl = Arc::try_new(Iwl {
        endpoint,
        mac,
        mmio,
        link: Mutex::new(Link {
            connected: false,
            bssid: [0; 6],
            qos: false,
            band_5g: false,
            ptk: false,
            tx_ant: 3,
            rate_v2: true,
            txq: [None, None, None, None],
            mgmt_q: None,
            seq: [0; 9],
            mgmt_seq: 0,
            tid_frames: [0; 8],
            tx_errors: 0,
        }),
        rxq: Mutex::new(VecDeque::new()),
        req: Mutex::new(Requests::default()),
        status: Mutex::new(Status {
            phase: Phase::Off,
            ssid: Vec::new(),
            bssid: [0; 6],
            channel: 0,
            band: Band::B2G,
            signal: 0,
            security: "",
            message: String::new(),
            firmware: String::new(),
            results: Vec::new(),
            link_info: caps::Description::new(),
            rate: caps::Description::new(),
            country: String::new(),
            power: "",
        }),
        power_mode: AtomicU8::new(PS_OFF),
    })
    .map_err(|_| ENOMEM)?;
    Ok(Driver {
        dma: ownership::Ownership::Stopped,
        enabled: false,
        retry_at: 0,
        reconnect: ownership::Reconnect::default(),
        registered: false,
        dev: iwl,
        trans: t,
        fw: None,
        family,

        sta: None,
        channel: 0,
        bound: false,
        sta_added: false,
        pmf: false,
        want: None,
        scan_started: 0,
        scanning: false,
        nvm_sku: 0,
        scan_for_connect: false,
        last_tick: 0,
        fw_attempts: 0,
        igtk: false,
        antennas: (0, 0),
        profile: Profile::AX210,
        agg: true,
        link: None,
        tid_disable: 0xFFFF,
        tx_ba: [TxBa::Off; 8],
        rx_ba: Vec::new(),
        dialog: 0,
        replay: Replay::new(0),
        group_replay: core::array::from_fn(|_| Replay::new(0)),
        group_keys: Default::default(),
        channels: Vec::new(),
        band: Band::B2G,
        he_ctxt_ver: 0,
        tlc_v2: false,
        baid_ver: 0,
        ps_applied: None,
        bss_timing: (100, 1),
    })
}

struct Mac<'a>(&'a [u8; 6]);
impl core::fmt::Display for Mac<'_> {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let m = self.0;
        write!(
            out,
            "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            m[0], m[1], m[2], m[3], m[4], m[5]
        )
    }
}

struct Ssid<'a>(&'a [u8]);
impl core::fmt::Display for Ssid<'_> {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        // utf8_chunks has the same replacement boundaries as from_utf8_lossy
        // without allocating an intermediate string for malformed beacons.
        for chunk in self.0.utf8_chunks() {
            for c in chunk.valid().chars() {
                let hide =
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}');
                out.write_char(if hide { '�' } else { c })?;
            }
            if !chunk.invalid().is_empty() {
                out.write_char('�')?;
            }
        }
        Ok(())
    }
}

pub(crate) fn ssid_str(s: &[u8]) -> String {
    crate::allocator::try_format(format_args!("{}", Ssid(s))).unwrap_or_default()
}

impl Iwl {
    fn set_phase(&self, p: Phase, msg: &str) {
        let mut s = self.status.lock();
        if s.phase == p && s.message == msg {
            return;
        }
        s.phase = p;
        s.message.clear();
        if s.message.try_reserve(msg.len()).is_ok() {
            s.message.push_str(msg);
        }
        control::changed();
        match p {
            Phase::Connected => crate::notifications::post("Settings", "Wi-Fi associated"),
            Phase::Failed => crate::notifications::post("Settings", msg),
            _ => {}
        }
    }

    fn scan_results_text(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let s = self.status.lock();
        for e in ordered(&s.results).ok_or(core::fmt::Error)? {
            let sec = ie::security(e.bss.capability, &e.bss.ies);
            writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}",
                Mac(&e.bss.bssid),
                chan_str(e.bss.band, e.bss.channel.unwrap_or(0)),
                e.signal,
                sec.name(),
                Ssid(&e.bss.ssid)
            )?;
        }
        Ok(())
    }
}

fn ordered(entries: &[ScanEntry]) -> Option<impl Iterator<Item = &ScanEntry>> {
    let mut order = Vec::new();
    order.try_reserve_exact(entries.len()).ok()?;
    order.extend(0..entries.len());
    order.sort_unstable_by_key(|&i| (core::cmp::Reverse(entries[i].signal), i));
    Some(order.into_iter().map(|i| &entries[i]))
}

/// Channel for display: "36", or "37/6G" on 6 GHz.
fn chan_str(band: Band, ch: u8) -> impl core::fmt::Display {
    struct Channel(u8, bool);
    impl core::fmt::Display for Channel {
        fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            write!(out, "{}{}", self.0, if self.1 { "/6G" } else { "" })
        }
    }
    Channel(ch, band == Band::B6G)
}

impl Iwl {
    fn transmit(&self, eth: &[u8]) -> KResult<()> {
        let mut l = self.link.lock();
        if !l.connected || !self.endpoint.memory_mastering() {
            return Err(ENETDOWN);
        }
        let Some((frame, ac)) = l.data_frame(eth) else {
            return Err(EINVAL);
        };
        let encrypt = l.ptk;
        let (mut cmd, tb1) =
            tx_command(&frame, hdr_len(&frame), None, encrypt, false).ok_or(ENOMEM)?;
        let mmio = self.mmio;
        let q = l.txq[ac].as_mut().ok_or(ENETDOWN)?;
        match Trans::tx(q, mmio, &mut cmd, tb1, frame.len() as u16) {
            Ok(()) => Ok(()),
            Err(e) => {
                l.tx_errors += 1;
                Err(e)
            }
        }
    }

    fn status(&self, out: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let s = self.status.lock();
        write!(out, "state={}", s.phase.name())?;
        if matches!(s.phase, Phase::Connecting | Phase::Connected) {
            write!(
                out,
                " ssid=\"{}\" bssid={} channel={} signal={}dBm security={}",
                Ssid(&s.ssid),
                Mac(&s.bssid),
                chan_str(s.band, s.channel),
                s.signal,
                s.security
            )?;
        }
        if s.phase == Phase::Connected && !s.link_info.is_empty() {
            write!(out, " mode=\"{}\"", s.link_info)?;
            if !s.rate.is_empty() {
                write!(out, " rate=\"{}\"", s.rate)?;
            }
        }
        if !s.country.is_empty() {
            write!(out, " country={}", s.country)?;
        }
        if !s.firmware.is_empty() {
            write!(out, " firmware={}", s.firmware)?;
        }
        if !s.power.is_empty() {
            write!(out, " power=\"{}\"", s.power)?;
        }
        if !s.message.is_empty() {
            write!(out, " msg=\"{}\"", s.message)?;
        }
        write!(
            out,
            " irq={} tx_errors={}",
            crate::interrupt::DEVICE_IRQS[2].load(Ordering::Relaxed),
            self.link.lock().tx_errors
        )
    }
}

struct Driver {
    dev: Arc<Iwl>,
    trans: Trans,
    fw: Option<Firmware<'static>>,
    family: &'static str,
    dma: ownership::Ownership<TxQueue>,
    enabled: bool,
    retry_at: u64,
    reconnect: ownership::Reconnect,
    registered: bool,
    sta: Option<Station>,
    channel: u8,
    bound: bool,
    sta_added: bool,
    pmf: bool,
    igtk: bool,
    /// Network we are trying to join (SSID, passphrase).
    want: Option<Credentials>,
    scan_started: u64,
    scanning: bool,
    nvm_sku: u32,
    scan_for_connect: bool,
    last_tick: u64,
    fw_attempts: u32,
    /// Valid TX/RX chains shared by the module, runtime and Gen3 transport.
    antennas: (u32, u32),
    /// What we advertise (limited by the boot parameters and firmware).
    profile: Profile,
    /// Aggregation (block ack) enabled.
    agg: bool,
    /// Link parameters negotiated with the current AP.
    link: Option<caps::Link>,
    /// TIDs without TX aggregation (ADD_STA tid_disable_tx).
    tid_disable: u16,
    tx_ba: [TxBa; 8],
    rx_ba: Vec<RxBa>,
    dialog: u8,
    /// Replay counters per TID, independently for each installed key.
    replay: Replay,
    group_replay: [Replay; 4],
    group_keys: [Option<wlan::eapol::Key>; 4],
    /// Regulatory channel flags from MCC_UPDATE (empty: unknown).
    channels: Vec<(Band, u8, u32)>,
    /// STA_HE_CTXT_CMD version (0: HE unsupported by the driver).
    he_ctxt_ver: u8,
    /// TLC notifications use rate_n_flags v2.
    tlc_v2: bool,
    /// RX_BAID_ALLOCATION_CONFIG version (0: RX block ack via ADD_STA).
    baid_ver: u8,
    /// Power save as last sent to the firmware (None: resend).
    ps_applied: Option<(bool, bool)>,
    /// Beacon interval and DTIM period of the current BSS.
    bss_timing: (u16, u8),
    /// Band of `channel`.
    band: Band,
}

/// Block-ack session we originate (TX aggregation) on one TID.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TxBa {
    Off,
    Pending {
        token: u8,
        since: u64,
    },
    On,
    /// Refused or failed; try again after `until`.
    Refused {
        until: u64,
    },
}

/// Receive block-ack session (the AP aggregates frames to us).
struct RxBa {
    tid: u8,
    baid: u8,
    reorder: Reorder<RxFrame>,
}

/// A received data frame on its way through reordering and replay
/// checks: the 802.11 frame (decrypted, security header removed).
struct RxFrame {
    f: Vec<u8>,
    protected: bool,
    pn: Option<u64>,
    keyidx: u8,
    /// MPDU sequence and hardware-split A-MSDU index/LAST marker.
    amsdu: Option<(u16, u8)>,
}

fn now() -> u64 {
    crate::timer::ticks() * 10
}

impl Driver {
    /// Once the transport has faulted only the checked retirement path
    /// may touch the device. Boot commands precede publication of `fw`.
    fn check_transport(&self) -> KResult<()> {
        if self.trans.fault {
            return Err(EIO);
        }
        if !self.dma.active() || !self.dev.endpoint.memory_mastering() {
            return Err(ENETDOWN);
        }
        Ok(())
    }

    fn cmd(&mut self, group: u8, id: u8, data: &[u8]) -> KResult<Vec<u8>> {
        self.check_transport()?;
        let reply = self.trans.send_cmd(group, id, data, 2000)?;
        if group == LEGACY
            && matches!(id, ADD_STA | ADD_STA_KEY)
            && (reply.len() < 4 || reply[0] != 1)
        {
            log!("[iwlwifi] station command {id:02x} failed");
            return Err(EIO);
        }
        Ok(reply)
    }

    fn boot(&mut self) -> KResult<()> {
        self.dev.set_phase(Phase::Starting, "");
        let data = fw::runtime(self.family).ok_or(EINVAL)?;
        let fw = Firmware::parse(data).map_err(|why| {
            log!("[iwlwifi] {why}");
            EINVAL
        })?;
        log!(
            "[iwlwifi] firmware {} ({} lmac, {} umac, {} paging sections)",
            fw.version,
            fw.lmac.len(),
            fw.umac.len(),
            fw.paging.len()
        );
        if !fw.compatible() {
            return Err(EINVAL);
        }
        self.dev.link.lock().rate_v2 = fw.cmd_version(LEGACY, TX_CMD).is_none_or(|v| v > 8);
        self.tlc_v2 = fw
            .notif_version(DATA_PATH, TLC_MNG_UPDATE_NOTIF)
            .is_some_and(|v| v >= 3);
        self.baid_ver = match param("iwlwifi.baid").as_deref() {
            Some("sta" | "0") => 0,
            _ => fw
                .cmd_version(DATA_PATH, RX_BAID_ALLOCATION_CONFIG)
                .filter(|v| (1..=2).contains(v))
                .unwrap_or(0),
        };
        self.he_ctxt_ver = match fw.cmd_version(DATA_PATH, STA_HE_CTXT).unwrap_or(2) {
            v @ (2 | 3) => v,
            v => {
                log!(
                    "[iwlwifi] STA_HE_CTXT v{} unsupported: 802.11ax disabled",
                    v
                );
                0
            }
        };
        self.dev.status.lock().firmware =
            crate::allocator::try_format(format_args!("{}-72", self.family)).map_err(|_| ENOMEM)?;
        let endpoint = self.dev.endpoint;
        if !endpoint.memory_enabled() || self.trans.rfkill() {
            log!("[iwlwifi] RF-kill active");
            return Err(ENETDOWN);
        }

        if !self.trans.prepare_card_hw() || !endpoint.memory_enabled() || !self.dma.start() {
            log!("[iwlwifi] cannot claim device");
            return Err(EIO);
        }
        endpoint.start().map_err(|_| EIO)?;
        let mode = endpoint.function.msi(82).unwrap_or("poll");
        log!("[iwlwifi] {mode}");
        self.trans.start_fw(&fw)?;
        let alive = self
            .trans
            .wait_notif(LEGACY, ALIVE, 1000)
            .inspect_err(|_| {
                log!("[iwlwifi] no ALIVE notification");
            })?;
        if alive.len() < 144 {
            return Err(EIO);
        }
        let status = u16::from_le_bytes([alive[0], alive[1]]);
        if status != 0xCAFE {
            log!("[iwlwifi] firmware ALIVE status {:#x}", status);
            return Err(EIO);
        }
        let le = |o: usize| {
            alive
                .get(o..o + 4)
                .map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()))
        };
        // iwl_alive_ntf_v6: status, flags, lmac_data[2] (48 bytes each,
        // error_event_table_ptr at +16), umac_data (error_info_addr at +8).
        let sku = [le(116), le(120), le(124)];
        if self.family != "so-a0-hr-b0" {
            if sku == [0; 3] {
                return Err(EINVAL);
            }
            self.load_pnvm(sku)?;
        }
        self.trans.fw_alive()?;

        // Unified init: NVM access window, then INIT_COMPLETE.
        self.trans.expect_new(LEGACY, INIT_COMPLETE)?;
        self.cmd(SYSTEM, INIT_EXTENDED_CFG, &2u32.to_le_bytes())?;
        self.cmd(REGULATORY_NVM, NVM_ACCESS_COMPLETE, &0u32.to_le_bytes())?;
        self.trans
            .wait_notif(LEGACY, INIT_COMPLETE, 2000)
            .inspect_err(|_| {
                log!("[iwlwifi] no INIT_COMPLETE");
            })?;

        // The module's own antennas (Linux iwl_get_nvm): a laptop module
        // may have fewer than the firmware allows.
        match self.cmd(REGULATORY_NVM, NVM_GET_INFO, &0u32.to_le_bytes())? {
            r if r.len() == 28 + 4 * 110 => {
                let le = |o: usize| u32::from_le_bytes(r[o..o + 4].try_into().unwrap());
                self.nvm_sku = le(8);
                if le(0) & 1 != 0
                    || self.nvm_sku & 3 == 0
                    || le(20) != 1
                    || !(1..=110).contains(&le(24))
                {
                    return Err(EINVAL);
                }
                let (tx, rx) = (le(12), le(16));
                self.antennas = (tx & fw.valid_tx_ant() & 3, rx & fw.valid_rx_ant() & 3);
                log!(
                    "[iwlwifi] NVM: version {:#x}, antennas tx {:#x} rx {:#x} (firmware tx {:#x} rx {:#x})",
                    u16::from_le_bytes([r[4], r[5]]),
                    tx,
                    rx,
                    fw.valid_tx_ant(),
                    fw.valid_rx_ant()
                );
            }
            _ => return Err(EIO),
        }
        // Firmware debug assertions off, as Linux does once the firmware
        // runs (iwl_fw_disable_dbg_asserts): otherwise some builds stop on
        // conditions that are not errors.
        self.cmd(LONG, LDBG_CONFIG, &[0x2b, 0, 0, 0, 1, 0, 1, 0])?;

        let (tx_ant, rx_ant) = self.antennas;
        if tx_ant == 0 || rx_ant == 0 {
            return Err(EINVAL);
        }
        self.dev.link.lock().tx_ant = tx_ant;
        self.cmd(LEGACY, TX_ANT_CONFIG, &tx_ant.to_le_bytes())?;
        self.cmd(
            SYSTEM,
            SOC_CONFIGURATION,
            &soc_configuration(self.trans.platform),
        )?;
        self.cmd(
            LEGACY,
            BT_CONFIG,
            &bt_coex(!param("iwlwifi.btcoex").is_some_and(|v| v == "0" || v == "off")),
        )?;
        self.cmd(LEGACY, POWER_TABLE, &device_power(false))?;
        if fw.has_capa(1) {
            let mut mcc = [0; 28];
            mcc[..3].copy_from_slice(&[0x5a, 0x5a, 0x10]);
            let r = self.cmd(LEGACY, MCC_UPDATE, &mcc)?;
            match parse_mcc_response(&r, fw.notif_version(LONG, MCC_UPDATE).ok_or(EINVAL)?) {
                Some((mcc, mut valid, he)) => {
                    if !he {
                        self.nvm_sku &= !16
                    }
                    valid.retain(|&(b, _, f)| {
                        f & NVM_CHANNEL_VALID != 0
                            && match b {
                                Band::B2G => self.nvm_sku & 1 != 0,
                                Band::B5G => self.nvm_sku & 2 != 0,
                                Band::B6G => {
                                    self.nvm_sku & 0x12 == 0x12 && self.family != "so-a0-hr-b0"
                                }
                            }
                    });
                    let country = crate::allocator::try_format(format_args!("{}", Ssid(&mcc)))
                        .map_err(|_| ENOMEM)?;
                    log!(
                        "[iwlwifi] regulatory domain {}: {} channels ({} passive-only)",
                        country,
                        valid.len(),
                        valid
                            .iter()
                            .filter(|(_, _, f)| f & NVM_CHANNEL_ACTIVE == 0)
                            .count()
                    );
                    let n6 = valid.iter().filter(|c| c.0 == Band::B6G).count();
                    if n6 > 0 {
                        log!("[iwlwifi] 6 GHz: {} channels allowed", n6);
                    }
                    self.dev.status.lock().country = country;
                    if !valid.is_empty() {
                        self.channels = valid;
                    }
                }
                None => log!(
                    "[iwlwifi] unrecognised MCC_UPDATE response ({} bytes)",
                    r.len()
                ),
            }
        }
        let Some(&(band, channel, _)) = self
            .channels
            .iter()
            .find(|&&(b, _, flags)| b != Band::B6G && active_channel(b, flags))
        else {
            log!("[iwlwifi] no active regulatory channels");
            return Err(EINVAL);
        };
        self.cmd(
            LEGACY,
            PHY_CONTEXT,
            &phy_context(FW_CTXT_ACTION_ADD, band, channel, 0, 0, rx_ant),
        )?;
        self.channel = channel;
        self.band = band;
        self.cmd(LEGACY, SCAN_CFG, &scan_config(tx_ant, rx_ant))?;
        self.cmd(
            LEGACY,
            MAC_CONTEXT,
            &self.mac_cmd(FW_CTXT_ACTION_ADD, [0; 6], None, false),
        )?;
        self.fw = Some(fw);
        self.dev.set_phase(Phase::Idle, "");
        log!("[iwlwifi] ready");
        Ok(())
    }

    fn load_pnvm(&mut self, sku: [u32; 3]) -> KResult<()> {
        let data = fw::pnvm(self.family).ok_or(EINVAL)?;
        let mac_type = ((self.trans.hw_rev & 0xFFF0) >> 4) as u16;
        let rf = ((self.trans.hw_rf_id & 0x0FF_F000) >> 12) as u16;
        let Some((ver, payload)) = fw::pnvm_payload(&data, sku, mac_type, rf) else {
            log!("[iwlwifi] no PNVM for SKU");
            return Err(EINVAL);
        };
        self.trans.expect_new(REGULATORY_NVM, PNVM_INIT_COMPLETE)?;
        self.trans.load_pnvm(&payload)?;
        let response = self
            .trans
            .wait_notif(REGULATORY_NVM, PNVM_INIT_COMPLETE, 1000)?;
        if response.get(..4) != Some(&[0; 4]) {
            return Err(EIO);
        }
        log!("[iwlwifi] PNVM accepted {ver:#x}");
        Ok(())
    }

    fn mac_cmd(
        &self,
        action: u32,
        bssid: [u8; 6],
        assoc: Option<(u16, u16, u8)>,
        qos: bool,
    ) -> Command {
        let (short_slot, short_pre) = self
            .sta
            .as_ref()
            .map(|s| {
                (
                    s.bss.capability & (1 << 10) != 0,
                    s.bss.capability & (1 << 5) != 0,
                )
            })
            .unwrap_or((false, false));
        // HT/HE settings and the AP's EDCA parameters apply once associated.
        let link = self.link.as_ref().filter(|_| assoc.is_some());
        let edca = link.map_or(caps::DEFAULT_EDCA, |l| l.edca);
        mac_context(&MacParams {
            action,
            own: self.dev.mac,
            bssid,
            assoc,
            qos,
            band_5g: self.band != Band::B2G,
            short_slot,
            short_preamble: short_pre,
            ht: link.filter(|l| l.mode >= Mode::Ht).map(|l| l.ht_protection),
            wide: link.is_some_and(|l| l.width > Width::W20),
            erp_protection: link.is_some_and(|l| l.erp_protection),
            he: link.is_some_and(|l| l.mode == Mode::He),
            edca: &edca,
        })
    }

    /// Capabilities to advertise: the AX210 profile limited by the
    /// firmware and by `iwlwifi.mode` / `iwlwifi.width` on the command line.
    fn profile(&mut self) -> Profile {
        let mut p = Profile::AX210;
        if trans::rb_size() < 12288 {
            p.max_mpdu = 3895;
        }
        let (tx, rx) = self.antennas;
        p.nss = tx.count_ones().min(rx.count_ones()) as u8;
        if self.nvm_sku & (1 << 5) != 0 {
            p.nss = 1
        }
        if self.he_ctxt_ver == 0 || self.nvm_sku & 16 == 0 {
            p.max_mode = Mode::Vht;
        }
        if self.nvm_sku & 8 == 0 {
            p.max_mode = p.max_mode.min(Mode::Ht)
        }
        if self.nvm_sku & 4 == 0 {
            p.max_mode = Mode::Legacy
        }
        match param("iwlwifi.mode").as_deref() {
            Some("legacy" | "abg") => p.max_mode = Mode::Legacy,
            Some("ht" | "n") => p.max_mode = p.max_mode.min(Mode::Ht),
            Some("vht" | "ac") => p.max_mode = p.max_mode.min(Mode::Vht),
            _ => {}
        }
        if let Some(w) = param("iwlwifi.width").and_then(|w| w.parse::<u32>().ok()) {
            p.max_width = p.max_width.min(Width::from_mhz(w));
        }
        if p.max_mode == Mode::Legacy {
            p.max_width = Width::W20;
        }
        self.agg = p.max_mode >= Mode::Ht
            && !matches!(param("iwlwifi.agg").as_deref(), Some("0" | "off" | "no"));
        self.profile = p;
        p
    }

    /// One round of work: interrupts, received packets, requests, timers.
    fn service(&mut self) -> KResult<()> {
        self.check_transport()?;
        {
            let ints = self.trans.ack_interrupts();
            if ints & (trans::INT_SW_ERR | trans::INT_HW_ERR) != 0 {
                log!("[iwlwifi] firmware error (CSR_INT {:#x})", ints);

                return Err(EIO);
            }
            if ints & trans::INT_RF_KILL != 0 {
                let off = self.trans.rfkill();
                log!(
                    "[iwlwifi] RF-kill switch {}",
                    if off { "on" } else { "off" }
                );
                if off {
                    return Err(ENETDOWN);
                }
            }
            self.trans.unmask();
        }
        self.trans.rx();
        if self.trans.fault {
            return Err(EIO);
        }
        // A pending user operation takes precedence over completions from
        // the previous association. RX transport errors were checked above.
        let Requests {
            scan,
            connect,
            disconnect,
            power,
        } = core::mem::take(&mut *self.dev.req.lock());
        if disconnect {
            self.want = None;
            self.reconnect = Default::default();
            self.scan_for_connect = false;
            if self.scanning {
                if !self.halt() {
                    return Err(EIO);
                }
                self.dev.set_phase(Phase::Idle, "disconnected by user");
                return Ok(());
            }
            self.disconnect("disconnected by user")?;
            self.dev.set_phase(Phase::Idle, "disconnected by user");
            return Ok(());
        }
        if let Some(w) = connect {
            // Replace the intent first. Recovery must never reconnect to
            // the old network after an explicit switch, including on error.
            self.want = Some(w);
            self.reconnect.explicit(now());
            self.disconnect("switching networks")?;
            if self.fw.is_none() {
                // A bound station was retired. Reboot before scanning; an
                // explicit request does not consume an automatic retry.
                self.dev.set_phase(Phase::Starting, "");
                return Ok(());
            }
        }
        self.drain()?;
        if self.fw.is_none() {
            return Ok(());
        }
        if power {
            self.power_tick()?;
        }
        let t = now();
        if !self.scanning && self.want.is_some() && self.reconnect.take_due(t) {
            self.start_scan(true)?;
        } else if scan && !self.scanning {
            self.start_scan(false)?;
        }
        if t.saturating_sub(self.last_tick) >= 100 {
            self.last_tick = t;
            if self.dev.link.lock().queues().any(|q| q.stalled(t)) {
                log!("[iwlwifi] TX completion timeout");
                return Err(ETIMEDOUT);
            }
            self.power_tick()?;
            if self.scanning && t.saturating_sub(self.scan_started) > SCAN_TIMEOUT_MS {
                log!("[iwlwifi] scan timed out");
                self.cmd(LEGACY, SCAN_ABORT_UMAC, &[0; 8])?;
                return Err(ETIMEDOUT);
            }
            if let Some(s) = self.sta.as_mut() {
                let out = s.tick(t);
                self.outputs(out)?;
            }
            if self.fw.is_none() {
                return Ok(());
            }
            self.tx_ba_tick(t)?;
            self.expire_results();
        }
        Ok(())
    }

    fn drain(&mut self) -> KResult<()> {
        for _ in 0..96 {
            let Some(p) = self.trans.pending.pop_front() else {
                break;
            };
            self.packet(p)?;
            if self.fw.is_none() {
                break;
            }
        }
        Ok(())
    }

    fn packet(&mut self, p: Packet) -> KResult<()> {
        match (p.group, p.cmd) {
            (0 | 1, RX_MPDU) => self.rx_mpdu(p.data)?,
            (0 | 1, TX_CMD) => self.tx_status(&p),
            (0 | 1, BA_NOTIF) => self.ba_notif(&p.data),
            (0 | 1, FRAME_RELEASE) if p.data.len() >= 4 => {
                let nssn = u16::from_le_bytes([p.data[2], p.data[3]]);
                self.release_frames(p.data[0], nssn)?;
            }
            (0 | 1, BAR_FRAME_RELEASE) if p.data.len() >= 8 => {
                let info = u32::from_le_bytes(p.data[4..8].try_into().unwrap());
                self.release_frames(((info >> 24) & 0x3F) as u8, (info & 0xFFF) as u16)?;
            }
            (DATA_PATH, TLC_MNG_UPDATE_NOTIF) if p.data.len() >= 12 => {
                let flags = u32::from_le_bytes(p.data[4..8].try_into().unwrap());
                if flags & 1 != 0 {
                    let rate = u32::from_le_bytes(p.data[8..12].try_into().unwrap());
                    self.dev.status.lock().rate = describe_rate(rate, self.tlc_v2);
                }
            }
            (0 | 1, SCAN_COMPLETE_UMAC) if self.scanning => {
                if p.data.len() < 16 || p.data[..4] != [0; 4] || p.data[6] != 1 {
                    return Err(EIO);
                }
                self.scan_done()?;
            }
            // Re-read the current MCC before any further transmissions.
            (0 | 1, 0xc9) => return Err(ENETDOWN),
            (0 | 1, MISSED_BEACONS) => {
                let missed = p
                    .data
                    .get(8..12)
                    .map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
                if missed >= 16 && self.sta.is_some() {
                    self.disconnect("lost the access point (missed beacons)")?;
                    self.dev.set_phase(Phase::Failed, "Access point lost");
                    self.reconnect_later();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn tx_status(&mut self, p: &Packet) {
        // iwl_mvm_tx_resp: frame_count at 0, tx_queue at 36, per-frame
        // status from 40, then the scheduler SSN (next index to reclaim).
        let d = &p.data;
        if d.len() < 48 || d[0] == 0 {
            return;
        }
        let count = d[0] as usize;
        let queue = u16::from_le_bytes([d[36], d[37]]);
        let status = u16::from_le_bytes([d[40], d[41]]);
        let mut l = self.dev.link.lock();
        if count == 1 && status & 0xFF != 1 && status & 0xFF != 2 {
            l.tx_errors += 1;
        }
        if count > 1 {
            return; // aggregated: reclaimed by the block-ack notification
        }
        let ssn = u16::from_le_bytes([d[44], d[45]]) as u32;
        for q in l.queues() {
            if q.id == queue {
                q.reclaim_to(ssn);
            }
        }
    }

    /// Compressed block-ack notification: reclaim the acknowledged frames
    /// (iwl_mvm_compressed_ba_notif, TFD entries from offset 32).
    fn ba_notif(&mut self, d: &[u8]) {
        if d.len() < 32 {
            return;
        }
        let n = u16::from_le_bytes([d[28], d[29]]) as usize;
        if n > 32 || d.len() < 32 + 8 * n {
            return;
        }
        let mut l = self.dev.link.lock();
        for i in 0..n {
            let Some(e) = d.get(32 + 8 * i..40 + 8 * i) else {
                break;
            };
            let queue = u16::from_le_bytes([e[0], e[1]]);
            let index = u16::from_le_bytes([e[2], e[3]]) as u32;
            for q in l.queues() {
                if q.id == queue {
                    q.reclaim_to(index);
                }
            }
        }
    }

    fn rx_mpdu(&mut self, mut d: Vec<u8>) -> KResult<()> {
        // iwl_rx_mpdu_desc (v3, 64 bytes): mpdu_len 0, mac_flags1 2,
        // mac_flags2 3, amsdu_info 4, status 12, reorder_data 16,
        // energy 40/41, channel 42.
        const DESC: usize = 64;
        if d.len() < DESC + 24 {
            return Ok(());
        }
        let mpdu_len = u16::from_le_bytes([d[0], d[1]]) as usize;
        let flags1 = d[2];
        let flags2 = d[3];
        let amsdu_info = d[4];
        let status = u32::from_le_bytes(d[12..16].try_into().unwrap());
        let reorder = u32::from_le_bytes(d[16..20].try_into().unwrap());
        // CRC and overrun OK.
        if status & 3 != 3 || status & (1 << 22) != 0 {
            return Ok(());
        }
        let energy = [d[40], d[41]]
            .into_iter()
            .filter(|&e| e != 0)
            .min()
            .map_or(-100, |e| -(e as i32));
        let Some((band, channel)) = rx_channel(&d) else {
            return Ok(());
        };
        if !self
            .channels
            .iter()
            .any(|&(b, c, flags)| b == band && c == channel && active_channel(b, flags))
        {
            return Ok(());
        }
        if mpdu_len < 24 || mpdu_len > d.len() - DESC {
            return Ok(());
        }
        // The transport already owns this copy. Keep its allocation for
        // reordering and delivery instead of allocating a second packet.
        d.copy_within(DESC..DESC + mpdu_len, 0);
        d.truncate(mpdu_len);
        let mut f = d;
        let mut len = f.len();
        let hdrlen = hdr_len(&f);
        let sec = status & (7 << 8);
        let protected = u16::from_le_bytes([f[0], f[1]]) & 0x4000 != 0;
        let decrypted = protected && status & (1 << 11) != 0 && (sec == 2 << 8 || sec == 5 << 8);
        if protected && !decrypted {
            return Ok(()); // unsupported cipher
        }
        if decrypted && status & ((1 << 6) | (1 << 7)) != 1 << 6 {
            return Ok(()); // MIC failure
        }
        let crypt = if decrypted { 8 } else { 0 };
        if flags2 & 0x20 != 0 {
            if len < hdrlen + crypt + 2 {
                return Ok(());
            }
            f.drain(hdrlen + crypt..hdrlen + crypt + 2);
            len -= 2;
        }
        let mic = (((flags1 & 0xF0) >> 4) as usize) * 2;
        if len < mic + hdrlen + crypt {
            return Ok(());
        }
        len -= mic;
        f.truncate(len);
        let (mut pn, mut keyidx) = (None, 0);
        if decrypted && f.len() >= hdrlen + 8 {
            pn = ba::ccmp_pn(&f[hdrlen..hdrlen + 8]);
            keyidx = f[hdrlen + 3] >> 6;
            f.drain(hdrlen..hdrlen + 8);
            f[1] &= !0x40;
        }
        if f.len() < hdrlen || f.len() < 24 || (decrypted && pn.is_none()) {
            return Ok(());
        }
        let fc = u16::from_le_bytes([f[0], f[1]]);
        // Fragment reassembly is unsupported. Never offer an incomplete
        // frame as an independent LLC packet or management response.
        if fc & 0x0403 != 0 || f[22] & 0x0f != 0 {
            return Ok(());
        }
        // Validate the peer before updating any per-key replay counters
        // or handing frames to the block-ack reorder buffer.
        let frame_type = (fc >> 2) & 3;
        if (frame_type == 2 && fc & 0x0300 != 0x0200) || (frame_type == 0 && fc & 0x0300 != 0) {
            return Ok(());
        }
        if frame_type != 0 || !matches!((fc >> 4) & 15, 5 | 8) {
            let Some(s) = self.sta.as_ref() else {
                return Ok(());
            };
            if band != self.band
                || channel != self.channel
                || f[10..16] != s.bss.bssid
                || (f[4] & 1 == 0 && f[4..10] != self.dev.mac)
            {
                return Ok(());
            }
        }
        match frame_type {
            0 if self.pmf
                && self.dev.link.lock().ptk
                && matches!(fc >> 4 & 15, 10 | 12 | 13)
                && (!decrypted
                    || keyidx != 0
                    || f[4] & 1 != 0
                    || !self.replay.check(ba::MANAGEMENT, pn.unwrap_or(0), None)) =>
            {
                Ok(())
            }
            0 => self.rx_mgmt(&f, band, channel, energy.clamp(-127, 0) as i8),
            2 => {
                // The hardware splits A-MSDUs: each subframe arrives as an
                // MPDU of its own with the A-MSDU flag still set.
                let hw_amsdu = flags2 & 0x40 != 0;
                let seq = u16::from_le_bytes([f[22], f[23]]) >> 4;
                if hw_amsdu {
                    if amsdu_info & 0x7f == 0 || wlan::frame::qos_tid(&f).is_none() {
                        return Ok(());
                    }
                    wlan::frame::clear_amsdu(&mut f);
                }
                let sub = (fc >> 4) & 0xF;
                let reorderable = sub & 0x8 != 0 && sub & 0x4 == 0 && f[4] & 1 == 0;
                let frame = RxFrame {
                    f,
                    protected,
                    pn,
                    keyidx,
                    amsdu: hw_amsdu.then_some((seq, amsdu_info)),
                };
                let baid = ((reorder >> 24) & 0x7F) as u8;
                if reorderable && baid != INVALID_BAID {
                    let Some(b) = self
                        .rx_ba
                        .iter_mut()
                        .find(|b| b.baid == baid && Some(b.tid) == wlan::frame::qos_tid(&frame.f))
                    else {
                        return Ok(());
                    };
                    let sn = ((reorder >> 12) & 0xFFF) as u16;
                    if sn != seq {
                        return Ok(());
                    }
                    let nssn = (reorder & 0xFFF) as u16;
                    let old = reorder & 0x8000_0000 != 0;
                    let last = amsdu_info & 0x80 != 0;
                    match b.reorder.rx(frame, sn, nssn, old, false, hw_amsdu, last) {
                        Verdict::Pass(fr) => self.deliver(fr)?,
                        Verdict::Held(v) => {
                            for fr in v {
                                self.deliver(fr)?;
                                if self.sta.is_none() {
                                    break;
                                }
                            }
                        }
                    }
                    return Ok(());
                }
                self.deliver(frame)
            }
            _ => Ok(()),
        }
    }

    /// Frames the reorder buffer may now release (firmware frame release
    /// and block-ack-request notifications).
    fn release_frames(&mut self, baid: u8, nssn: u16) -> KResult<()> {
        let Some(b) = self.rx_ba.iter_mut().find(|b| b.baid == baid) else {
            return Ok(());
        };
        for fr in b.reorder.release(nssn) {
            self.deliver(fr)?;
            if self.sta.is_none() {
                break;
            }
        }
        Ok(())
    }

    /// Replay check, then hand the frame to the network stack.
    fn deliver(&mut self, fr: RxFrame) -> KResult<()> {
        if let Some(pn) = fr.pn {
            let tid = wlan::frame::qos_tid(&fr.f).map_or(ba::NON_QOS, |t| t as usize);
            let ok = if fr.f[4] & 1 != 0 {
                self.group_keys[fr.keyidx as usize].is_some()
                    && self.group_replay[fr.keyidx as usize].check(tid, pn, fr.amsdu)
            } else {
                fr.keyidx == 0 && self.replay.check(tid, pn, fr.amsdu)
            };
            if !ok {
                return Ok(()); // replayed
            }
        }
        self.rx_data(&fr.f, fr.protected)
    }

    fn rx_mgmt(&mut self, f: &[u8], band: Band, channel: u8, signal: i8) -> KResult<()> {
        let sub = (f[0] >> 4) & 0xF;
        if sub == wlan::frame::ST_ACTION && f.len() > 24 {
            let from_ap = self
                .sta
                .as_ref()
                .is_some_and(|s| f[10..16] == s.bss.bssid && f[4..10] == self.dev.mac);
            if let Some(a) =
                Action::parse(&f[24..]).filter(|_| from_ap && self.dev.link.lock().connected)
            {
                return self.rx_block_ack(a);
            }
        }
        if sub == 8 || sub == 5 {
            // Beacon / probe response.
            if let Some(mut bss) = wlan::frame::parse_beacon(f) {
                if channel != 0 && channel <= 233 {
                    bss.channel = Some(channel);
                    bss.band = band;
                }
                let mut st = self.dev.status.lock();
                if st.bssid == bss.bssid && st.phase == Phase::Connected {
                    st.signal = signal;
                }
                if !self.scanning
                    || !net::valid_mac(bss.bssid)
                    || bss.ssid.len() > 32
                    || ie::security(bss.capability, &bss.ies) == Security::Invalid
                {
                    return Ok(());
                }
                let t = now();
                let full = st.results.len() >= 128;
                match st.results.iter_mut().find(|e| e.bss.bssid == bss.bssid) {
                    Some(e) => {
                        if !bss.ssid.is_empty() || e.bss.ssid.is_empty() {
                            e.bss = bss;
                        }
                        e.signal = signal;
                        e.seen = t;
                    }
                    None if !full => {
                        if st.results.try_reserve(1).is_ok() {
                            st.results.push(ScanEntry {
                                bss,
                                signal,
                                seen: t,
                            });
                        }
                    }
                    None => {}
                }
            }
            return Ok(());
        }
        if let Some(s) = self.sta.as_mut() {
            let mut rng = random_stream()?;
            let out = s.rx_mgmt(f, now(), &mut rng);
            self.outputs(out)?;
        }
        Ok(())
    }

    fn rx_data(&mut self, f: &[u8], was_protected: bool) -> KResult<()> {
        let Some(sta) = self.sta.as_ref() else {
            return Ok(());
        };
        let bssid = sta.bss.bssid;
        let secured = sta.security == Security::Open || was_protected;
        let (frames, single) = if wlan::frame::is_amsdu(f) {
            (wlan::frame::amsdu_to_ethernet(f), None)
        } else {
            (Vec::new(), wlan::frame::ethernet_from_data(f))
        };
        for eth in frames.into_iter().chain(single) {
            if eth.len() < 14 || (eth[0] & 1 == 0 && eth[..6] != self.dev.mac) {
                continue;
            }
            if eth[12..14] == [0x88, 0x8E] {
                // FromDS alone does not establish the EAPOL source:
                // addr3 or a split subframe may name another station.
                if eth[6..12] != bssid || eth[0..6] != self.dev.mac {
                    continue;
                }
                if let Some(s) = self.sta.as_mut() {
                    let out = s.rx_eapol(&eth[14..], now());
                    self.outputs(out)?;
                    if self.sta.is_none() {
                        break;
                    }
                }
                continue;
            }
            if self.dev.link.lock().connected && secured {
                let mut queue = self.dev.rxq.lock();
                if queue.len() < 128
                    && (14..=1514).contains(&eth.len())
                    && queue.try_reserve(1).is_ok()
                {
                    queue.push_back(eth)
                }
            }
        }
        Ok(())
    }

    /// Block Ack action frames from the AP.
    fn rx_block_ack(&mut self, a: Action) -> KResult<()> {
        match a {
            Action::AddbaRequest {
                token,
                params,
                timeout,
                ssn,
            } => {
                if params.tid > 7 {
                    return Ok(());
                }
                let tid = params.tid;
                self.stop_rx_ba(tid)?;
                if self.sta.is_none() {
                    return Ok(());
                }
                // Bound host reordering memory across all eight TIDs, even
                // when a peer negotiates HE with maximum-length MPDUs.
                let max = 64;
                let win = if params.buf_size == 0 {
                    max
                } else {
                    params.buf_size.min(max)
                };
                let usable = self.agg
                    && params.immediate
                    && self.link.as_ref().is_some_and(|l| l.mode >= Mode::Ht);
                let mut status = ba::STATUS_DECLINED;
                if usable {
                    self.rx_ba.try_reserve(1).map_err(|_| ENOMEM)?;
                    let reorder = Reorder::try_new(ssn, win).ok_or(ENOMEM)?;
                    let (got, st) = self.alloc_rx_ba(tid, ssn, win)?;
                    match got {
                        Some(baid) => {
                            if baid == INVALID_BAID || self.rx_ba.iter().any(|b| b.baid == baid) {
                                return Err(EIO);
                            }
                            self.rx_ba.push(RxBa { tid, baid, reorder });
                            status = ba::STATUS_SUCCESS;
                        }
                        None => {
                            log!("[iwlwifi] RX block ack for TID {} refused ({:#x})", tid, st);
                            if self.baid_ver == 0 && st & 0xFF == 1 {
                                self.cmd(LEGACY, ADD_STA, &add_sta_rx_ba(false, tid, 0, 0))?;
                            }
                        }
                    }
                }
                self.send_action(Action::AddbaResponse {
                    token,
                    status,
                    params: ba::Params {
                        amsdu: params.amsdu,
                        immediate: true,
                        tid,
                        buf_size: if status == ba::STATUS_SUCCESS {
                            win
                        } else {
                            params.buf_size
                        },
                    },
                    timeout,
                })?;
            }
            Action::AddbaResponse {
                token,
                status,
                params,
                ..
            } => {
                if params.tid > 7 {
                    return Ok(());
                }
                let tid = params.tid as usize;
                let TxBa::Pending { token: t, .. } = self.tx_ba[tid] else {
                    return Ok(());
                };
                if t != token {
                    return Ok(());
                }
                if status != ba::STATUS_SUCCESS || params.buf_size < BA_MIN_BUF {
                    if status == ba::STATUS_SUCCESS {
                        // A window below 64 frames: the firmware cannot use it.
                        self.send_action(Action::Delba {
                            tid: tid as u8,
                            initiator: true,
                            reason: ba::REASON_END_BA,
                        })?;
                    }
                    self.tx_ba[tid] = TxBa::Refused {
                        until: now() + 60_000,
                    };
                    return Ok(());
                }
                self.tid_disable &= !(1 << tid);
                self.cmd(LEGACY, ADD_STA, &add_sta_tid_disable(self.tid_disable))?;
                self.tx_ba[tid] = TxBa::On;
                log!(
                    "[iwlwifi] TX aggregation on TID {} (window {})",
                    tid,
                    params.buf_size
                );
            }
            Action::Delba { tid, initiator, .. } => {
                if tid > 7 {
                    return Ok(());
                }
                if initiator {
                    self.stop_rx_ba(tid & 7)?;
                } else {
                    let tid = (tid & 7) as usize;
                    if self.tx_ba[tid] == TxBa::On {
                        self.tid_disable |= 1 << tid;
                        self.cmd(LEGACY, ADD_STA, &add_sta_tid_disable(self.tid_disable))?;
                    }
                    self.tx_ba[tid] = TxBa::Refused {
                        until: now() + 60_000,
                    };
                }
            }
        }
        Ok(())
    }

    /// End the receive block-ack session on `tid` (delivering what the
    /// reorder buffer still holds).
    fn stop_rx_ba(&mut self, tid: u8) -> KResult<()> {
        let Some(i) = self.rx_ba.iter().position(|b| b.tid == tid) else {
            return Ok(());
        };
        let mut b = self.rx_ba.remove(i);
        for fr in b.reorder.flush() {
            self.deliver(fr)?;
            if self.sta.is_none() {
                return Ok(());
            }
        }
        if self.sta_added {
            if self.baid_ver > 0 {
                let c = rx_baid_remove(self.baid_ver, b.baid, tid);
                self.cmd(DATA_PATH, RX_BAID_ALLOCATION_CONFIG, &c)?;
            } else {
                self.cmd(LEGACY, ADD_STA, &add_sta_rx_ba(false, tid, 0, 0))?;
            }
        }
        Ok(())
    }

    /// Ask the firmware for a receive BA session: RX_BAID_ALLOCATION_CONFIG
    /// when the firmware has it, ADD_STA otherwise. Transport failure
    /// leaves command ownership uncertain and requires a reset.
    fn alloc_rx_ba(&mut self, tid: u8, ssn: u16, win: u16) -> KResult<(Option<u8>, u32)> {
        if self.baid_ver > 0 {
            let reply = self.cmd(
                DATA_PATH,
                RX_BAID_ALLOCATION_CONFIG,
                &rx_baid_alloc(tid, ssn, win),
            )?;
            return Ok((rx_baid_resp(&reply), 0));
        }
        let r = self.cmd(LEGACY, ADD_STA, &add_sta_rx_ba(true, tid, ssn, win))?;
        let st = r
            .get(0..4)
            .map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
        Ok((add_sta_baid(st), st))
    }

    /// Start TX block-ack sessions on busy TIDs; expire stale requests.
    fn tx_ba_tick(&mut self, t: u64) -> KResult<()> {
        let (connected, qos, frames) = {
            let l = self.dev.link.lock();
            (l.connected, l.qos, l.tid_frames)
        };
        let ht = self.link.as_ref().is_some_and(|l| l.mode >= Mode::Ht);
        if !self.agg || !connected || !qos || !ht {
            return Ok(());
        }
        let he = self.link.as_ref().is_some_and(|l| l.mode == Mode::He);
        for ac in Ac::ALL {
            let tid = ac.tid() as usize;
            match self.tx_ba[tid] {
                TxBa::Off if frames[tid] >= BA_TRIGGER_FRAMES => {
                    self.dialog = self.dialog.wrapping_add(1).max(1);
                    let token = self.dialog;
                    let ssn = self.dev.link.lock().seq[tid];
                    self.send_action(Action::AddbaRequest {
                        token,
                        params: ba::Params {
                            amsdu: false,
                            immediate: true,
                            tid: tid as u8,
                            buf_size: if he { 256 } else { 64 },
                        },
                        timeout: 0,
                        ssn,
                    })?;
                    self.tx_ba[tid] = TxBa::Pending { token, since: t };
                }
                TxBa::Pending { since, .. } if t - since > 1000 => {
                    self.tx_ba[tid] = TxBa::Refused { until: t + 30_000 };
                }
                TxBa::Refused { until } if t >= until => {
                    self.dev.link.lock().tid_frames[tid] = 0;
                    self.tx_ba[tid] = TxBa::Off;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Forget the link parameters and block-ack sessions.
    fn reset_link_state(&mut self) {
        self.link = None;
        self.tid_disable = 0xFFFF;
        self.tx_ba = [TxBa::Off; 8];
        self.rx_ba.clear();
        self.replay = Replay::new(0);
        self.group_replay = core::array::from_fn(|_| Replay::new(0));
        self.group_keys = Default::default();
        let mut st = self.dev.status.lock();
        st.link_info.clear();
        st.rate.clear();
    }

    fn start_scan(&mut self, for_connect: bool) -> KResult<()> {
        self.check_transport()?;
        if self.fw.is_none() || self.trans.rfkill() {
            return Err(ENETDOWN);
        }
        let connected = self.dev.status.lock().phase == Phase::Connected;
        let mut chans = Vec::new();
        chans.try_reserve_exact(67).map_err(|_| ENOMEM)?;
        chans.extend(
            self.channels
                .iter()
                .filter(|(b, _, flags)| *b != Band::B6G && active_channel(*b, *flags))
                .map(|&(b, c, _)| (b, c))
                .take(67),
        );
        // 6 GHz: the preferred scanning channels plus channels that
        // 2.4/5 GHz APs reported in Reduced Neighbor Reports, probing for
        // the reported BSSIDs and short SSIDs.
        let p = self.profile();
        let mut bssids6: Vec<(u8, [u8; 6])> = Vec::new();
        let mut shorts6: Vec<(u8, u32)> = Vec::new();
        let six_ok = p.max_mode >= Mode::He
            && self.channels.iter().any(|c| c.0 == Band::B6G)
            && !matches!(param("iwlwifi.6ghz").as_deref(), Some("0" | "off"));
        if six_ok {
            bssids6.try_reserve_exact(16).map_err(|_| ENOMEM)?;
            shorts6.try_reserve_exact(8).map_err(|_| ENOMEM)?;
            let mut reported = Vec::new();
            reported.try_reserve_exact(256).map_err(|_| ENOMEM)?;
            {
                let st = self.dev.status.lock();
                for e in &st.results {
                    chan::append_neighbors(&e.bss.ies, &mut reported, 256);
                    if reported.len() == 256 {
                        break;
                    }
                }
            }
            let allowed = |c: u8| {
                self.channels
                    .iter()
                    .any(|&(b, ch, flags)| b == Band::B6G && ch == c && active_channel(b, flags))
            };
            for n in reported.iter().filter(|n| n.band == Band::B6G) {
                if let Some(b) = n.bssid.filter(|&b| {
                    allowed(n.channel) && bssids6.len() < 16 && !bssids6.iter().any(|x| x.1 == b)
                }) {
                    bssids6.push((n.channel, b));
                }
                if let Some(s) = n.short_ssid.filter(|&s| {
                    allowed(n.channel) && shorts6.len() < 8 && !shorts6.contains(&(n.channel, s))
                }) {
                    shorts6.push((n.channel, s));
                }
            }
            for c in chan::scan_list_6g(&reported) {
                if allowed(c) && chans.len() < 67 {
                    chans.push((Band::B6G, c));
                }
            }
        }
        if chans.is_empty() {
            return Err(EINVAL);
        }
        let ssid = if for_connect {
            self.want.as_ref().ok_or(EINVAL)?.ssid.as_slice()
        } else {
            &[]
        };
        let caps6 = caps::probe_elements_6g(&p);
        let req = scan_request(
            self.dev.mac,
            &chans,
            ssid,
            connected,
            &caps::probe_elements(&p, true),
            &caps::probe_elements(&p, false),
            &Scan6g {
                bssids: &bssids6,
                short_ssids: &shorts6,
                caps: if six_ok { &caps6 } else { &[] },
            },
        )
        .ok_or(ENOMEM)?;
        self.trans.expect_new(LEGACY, SCAN_COMPLETE_UMAC)?;
        self.cmd(LEGACY, SCAN_REQ_UMAC, &req)?;
        self.scanning = true;
        self.dev.status.lock().results.clear();
        self.scan_started = now();
        self.scan_for_connect = for_connect;
        if !connected {
            self.dev.set_phase(Phase::Scanning, "");
        } else {
            control::changed();
        }
        Ok(())
    }

    fn scan_done(&mut self) -> KResult<()> {
        self.scanning = false;
        let phase = self.dev.status.lock().phase;
        if phase == Phase::Scanning {
            self.dev.set_phase(Phase::Idle, "");
        }
        control::changed();
        if self.scan_for_connect {
            self.scan_for_connect = false;
            self.join()?;
        }
        Ok(())
    }

    fn expire_results(&mut self) {
        let t = now();
        let mut st = self.dev.status.lock();
        let size = st.results.len();
        st.results.retain(|e| t - e.seen < 120_000);
        if size != st.results.len() {
            control::changed()
        }
    }

    fn reconnect_later(&mut self) {
        if self.want.is_some() {
            self.reconnect.later(now());
        }
    }

    /// Pick the best BSS for the wanted SSID and start joining it.
    fn join(&mut self) -> KResult<()> {
        let Some(Credentials {
            ssid,
            pass,
            security: required,
        }) = self.want.as_ref()
        else {
            return Ok(());
        };
        let best = {
            let st = self.dev.status.lock();
            st.results
                .iter()
                .filter(|e| {
                    &e.bss.ssid == ssid
                        && e.bss.channel.is_some_and(|ch| {
                            e.bss.band != Band::B6G
                                || (*required == Security::Wpa3Sae
                                    && self.profile.max_mode == Mode::He
                                    && caps::vlp_6ghz_ap(&e.bss.ies, ch))
                        })
                        && e.seen >= self.scan_started
                        && ie::security(e.bss.capability, &e.bss.ies) == *required
                })
                .max_by_key(|e| {
                    // Prefer the wider, less crowded bands a little.
                    e.signal as i32
                        + match e.bss.band {
                            Band::B2G => 0,
                            Band::B5G => 8,
                            Band::B6G => 12,
                        }
                })
                .map(|e| e.bss.try_copy().map(|bss| (bss, e.signal)).ok_or(ENOMEM))
                .transpose()?
        };
        let Some((bss, signal)) = best else {
            self.dev.set_phase(
                Phase::Failed,
                &crate::allocator::try_format(format_args!("network \"{}\" not found", Ssid(ssid)))
                    .map_err(|_| ENOMEM)?,
            );
            self.reconnect_later();
            return Ok(());
        };
        let channel = bss.channel.unwrap_or(1);
        let band = bss.band;
        if !self
            .channels
            .iter()
            .any(|&(b, c, flags)| b == band && c == channel && active_channel(b, flags))
        {
            self.dev.set_phase(
                Phase::Failed,
                &crate::allocator::try_format(format_args!(
                    "channel {} is not allowed in this regulatory domain",
                    chan_str(band, channel)
                ))
                .map_err(|_| ENOMEM)?,
            );
            return Ok(());
        }
        let security = ie::security(bss.capability, &bss.ies);
        if matches!(security, Security::Wep | Security::Enterprise)
            || (band == Band::B6G && security != Security::Wpa3Sae)
        {
            self.dev.set_phase(
                Phase::Failed,
                &crate::allocator::try_format(format_args!(
                    "{} networks are not supported",
                    security.name()
                ))
                .map_err(|_| ENOMEM)?,
            );
            return Ok(());
        }
        log!(
            "[iwlwifi] joining channel {} ({}, {} dBm)",
            chan_str(band, channel),
            security.name(),
            signal
        );
        {
            let mut st = self.dev.status.lock();
            st.phase = Phase::Connecting;
            st.ssid.clear();
            st.ssid.try_reserve_exact(ssid.len()).map_err(|_| ENOMEM)?;
            st.ssid.extend_from_slice(ssid);
            st.bssid = bss.bssid;
            st.channel = channel;
            st.band = band;
            st.signal = signal;
            st.security = security.name();
            st.message.clear();
        }
        let mut rng = random_stream()?;
        let bssid = bss.bssid;
        let (sta, out) = match Station::connect(self.dev.mac, bss, pass, now(), &mut rng) {
            Ok(x) => x,
            Err(e) => {
                self.dev.set_phase(Phase::Failed, e);
                return Ok(());
            }
        };
        let mut sta = sta;
        self.pmf = sta.pmf();
        sta.profile = self.profile();
        let mut link = caps::negotiate_band(&sta.profile, &sta.bss.ies, band, channel);
        if !permitted_width(
            &self.channels,
            band,
            channel,
            link.center,
            link.width.code(),
        ) {
            sta.profile.max_width = Width::W20;
            self.profile = sta.profile;
            link = caps::negotiate_band(&sta.profile, &sta.bss.ies, band, channel);
        }
        if !permitted_width(
            &self.channels,
            band,
            channel,
            link.center,
            link.width.code(),
        ) {
            return Err(EINVAL);
        }

        // Tune to the channel (at the AP's width), bind the MAC to it, add
        // the AP station.
        self.channel = channel;
        self.band = band;
        let rx_ant = self.antennas.1;
        self.cmd(
            LEGACY,
            PHY_CONTEXT,
            &phy_context(
                FW_CTXT_ACTION_MODIFY,
                band,
                channel,
                link.width.code(),
                caps::ctrl_pos(&link),
                rx_ant,
            ),
        )?;
        if !self.bound {
            let reply = self.cmd(LEGACY, BINDING, &binding(FW_CTXT_ACTION_ADD))?;
            if reply.get(..4) != Some(&[0; 4]) {
                return Err(EIO);
            }
            self.bound = true;
        }
        self.sta = Some(sta);
        self.link = Some(link);
        self.cmd(
            LEGACY,
            MAC_CONTEXT,
            &self.mac_cmd(FW_CTXT_ACTION_MODIFY, bssid, None, false),
        )?;
        self.add_station(bssid)?;
        {
            let mut l = self.dev.link.lock();
            l.bssid = bssid;
            l.band_5g = band != Band::B2G;
            l.ptk = false;
            l.qos = false;
            l.seq = [0; 9];
            l.tid_frames = [0; 8];
        }
        self.trans.expect_new(MAC_CONF, SESSION_PROTECTION_NOTIF)?;
        self.cmd(
            MAC_CONF,
            SESSION_PROTECTION,
            &session_protection(FW_CTXT_ACTION_ADD, 900),
        )?;
        let protection = self
            .trans
            .wait_notif(MAC_CONF, SESSION_PROTECTION_NOTIF, 300)?;
        if !association_started(&protection) {
            log!("[iwlwifi] association session not granted");
            return Err(EIO);
        }
        self.outputs(out)
    }

    fn add_station(&mut self, bssid: [u8; 6]) -> KResult<()> {
        // Never overwrite an earlier station's live queues.
        if self.dev.link.lock().queues().next().is_some() {
            return Err(EIO);
        }
        self.tid_disable = 0xFFFF;
        let legacy = sta_flags(&caps::negotiate(&Profile::LEGACY, &[], self.channel), 1);
        self.cmd(
            LEGACY,
            ADD_STA,
            &add_sta(false, bssid, 0, legacy, self.tid_disable, false),
        )?;
        self.sta_added = true;
        for ac in [Ac::Be, Ac::Bk, Ac::Vi, Ac::Vo] {
            let q = self.alloc_queue(
                ac.tid(),
                if self.agg {
                    BA_QUEUE_SIZE
                } else {
                    AC_QUEUE_SIZE
                },
            )?;
            self.dev.link.lock().txq[ac as usize] = Some(q);
        }
        let mgmt = self.alloc_queue(MGMT_TID, MGMT_QUEUE_SIZE)?;
        self.dev.link.lock().mgmt_q = Some(mgmt);
        Ok(())
    }

    fn alloc_queue(&mut self, tid: u8, size: usize) -> KResult<TxQueue> {
        let q = TxQueue::new(size, TX_SLOT).ok_or(ENOMEM)?;
        let cfg = tx_queue_cfg(AP_STA_ID, tid, q.cb_size(), q.bc_phys(), q.tfd_phys());
        // Leave the queue with the owner on *every* error. The caller
        // propagates to recover(), which fences the device exactly once.
        if !self.dma.stage(q) {
            return Err(EIO);
        }
        let r = self.cmd(LEGACY, SCD_QUEUE_CFG, &cfg)?;
        if r.len() != 8 || r[2..4] != [0; 2] {
            return Err(EIO);
        }
        let id = u16::from_le_bytes([r[0], r[1]]);
        if !(1..512).contains(&id) || self.dev.link.lock().queues().any(|old| old.id == id) {
            return Err(EIO);
        }
        let mut q = self.dma.accept().ok_or(EIO)?;
        q.id = id;
        q.set_start(u16::from_le_bytes([r[4], r[5]]) as u32);
        Ok(q)
    }

    /// Send a management frame through the AP station's management queue.
    /// `protect`: encrypt it (robust action frames with PMF).
    fn send_mgmt(&mut self, f: &[u8], protect: bool) -> KResult<()> {
        self.check_transport()?;
        if f.len() < 24 || f.len() > TX_SLOT - 32 {
            return Err(EMSGSIZE);
        }
        let mut l = self.dev.link.lock();
        let rate = basic_rate(l.band_5g, l.tx_ant, l.rate_v2);
        let encrypt = protect && l.ptk;
        let (mut cmd, tb1) = tx_command(f, 24, Some(rate), encrypt, true).ok_or(ENOMEM)?;
        // The header ends at TB1 with no padding for a 24-byte management frame.
        let header = &mut cmd[tb1 - 24..tb1];
        wlan::frame::set_seq(header, l.mgmt_seq);
        l.mgmt_seq = ba::sn_inc(l.mgmt_seq);
        if encrypt {
            header[1] |= 0x40;
        }
        let q = l.mgmt_q.as_mut().ok_or(ENETDOWN)?;
        Trans::tx(q, self.dev.mmio, &mut cmd, tb1, f.len() as u16)
    }

    /// Send a Block Ack action frame to the AP.
    fn send_action(&mut self, a: Action) -> KResult<()> {
        let bssid = self.dev.link.lock().bssid;
        let f = a.frame(self.dev.mac, bssid);
        self.send_mgmt(&f, self.pmf)
    }

    fn send_eapol(&mut self, body: &[u8]) -> KResult<()> {
        self.check_transport()?;
        let mut l = self.dev.link.lock();
        let mut eth = Vec::new();
        eth.try_reserve_exact(14 + body.len()).map_err(|_| ENOMEM)?;
        eth.extend_from_slice(&l.bssid);
        eth.extend_from_slice(&self.dev.mac);
        eth.extend_from_slice(&[0x88, 0x8E]);
        eth.extend_from_slice(body);
        let (frame, ac) = l.data_frame(&eth).ok_or(EINVAL)?;
        let rate = basic_rate(l.band_5g, l.tx_ant, l.rate_v2);
        let encrypt = l.ptk;
        let (mut cmd, tb1) =
            tx_command(&frame, hdr_len(&frame), Some(rate), encrypt, true).ok_or(ENOMEM)?;
        let q = l.txq[ac].as_mut().ok_or(ENETDOWN)?;
        Trans::tx(q, self.dev.mmio, &mut cmd, tb1, frame.len() as u16)
    }

    fn outputs(&mut self, out: wlan::sta::Outputs) -> KResult<()> {
        for o in out {
            match o {
                Output::TxMgmt(f) => {
                    self.send_mgmt(&f, false)?;
                }
                Output::TxEapol(b) => {
                    self.send_eapol(&b)?;
                }
                Output::Associated { aid, qos, ies } => self.associated(aid, qos, &ies)?,
                Output::InstallPairwise { cipher, key } => {
                    if key.len() != cipher.key_len() {
                        return Err(EINVAL);
                    }
                    let gcmp = matches!(cipher, Cipher::Gcmp128 | Cipher::Gcmp256);
                    self.cmd(
                        LEGACY,
                        ADD_STA_KEY,
                        &Zeroizing::new(add_sta_key(&key, 0, 0, gcmp, false, self.pmf, [0; 6])),
                    )?;
                    self.dev.link.lock().ptk = true;
                    self.replay = Replay::new(0);
                }
                Output::InstallGroup {
                    idx,
                    cipher,
                    key,
                    rsc,
                } => {
                    if idx > 3 || key.len() != cipher.key_len() {
                        return Err(EINVAL);
                    }
                    let mut pn = [0u8; 8];
                    pn[..6].copy_from_slice(&rsc[..6]);
                    let start = u64::from_le_bytes(pn);
                    // A retransmitted GTK must not reset a live replay window.
                    if self
                        .group_keys
                        .iter()
                        .flatten()
                        .any(|old| old.as_slice() == key.as_slice())
                    {
                        continue;
                    }
                    let gcmp = matches!(cipher, Cipher::Gcmp128 | Cipher::Gcmp256);
                    let offset = idx + 1; // slot zero belongs to the PTK
                    self.cmd(
                        LEGACY,
                        ADD_STA_KEY,
                        &Zeroizing::new(add_sta_key(
                            &key,
                            idx,
                            offset,
                            gcmp,
                            true,
                            self.pmf,
                            rsc[..6].try_into().unwrap(),
                        )),
                    )?;
                    self.group_keys[idx as usize] = Some(key);
                    self.group_replay[idx as usize] = Replay::new(start);
                }
                Output::InstallIgtk { idx, key, ipn } => {
                    if key.len() != 16 || !matches!(idx, 4 | 5) {
                        return Err(EINVAL);
                    }
                    self.cmd(
                        LEGACY,
                        MGMT_MCAST_KEY,
                        &Zeroizing::new(igtk(&key, idx, ipn)),
                    )?;
                    self.igtk = true;
                }
                Output::Connected => {
                    self.cmd(
                        MAC_CONF,
                        SESSION_PROTECTION,
                        &session_protection(FW_CTXT_ACTION_REMOVE, 0),
                    )?;
                    if self.pmf && !self.igtk {
                        return Err(EIO);
                    }
                    if self
                        .sta
                        .as_ref()
                        .is_none_or(|s| s.security != Security::Open && !self.dev.link.lock().ptk)
                    {
                        return Err(EIO);
                    }
                    self.fw_attempts = 0;
                    self.reconnect = Default::default();
                    self.dev.link.lock().connected = true;
                    self.dev.set_phase(Phase::Connected, "");
                    if let Some(l) = &self.link {
                        self.dev.status.lock().link_info =
                            caps::describe(l, self.band == Band::B2G);
                    }
                    log!("[iwlwifi] station connected");
                    crate::wm::invalidate();
                }
                Output::Disconnected(why) => {
                    log!("[iwlwifi] {}", why);
                    let was_connected = self.dev.link.lock().connected;
                    self.teardown()?;
                    self.dev.set_phase(Phase::Failed, why);
                    if was_connected {
                        self.reconnect_later();
                    } else {
                        self.want = None;
                        self.reconnect = Default::default();
                        self.enabled = false;
                        if self.fw.is_some() {
                            self.halt();
                        }
                    }
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    fn associated(&mut self, aid: u16, qos: bool, resp_ies: &[u8]) -> KResult<()> {
        let (bssid, bi, beacon_ies) = {
            let s = self.sta.as_ref().ok_or(EIO)?;
            (s.bss.bssid, s.bss.beacon_interval, s.bss.ies.as_slice())
        };
        let dtim = ie::find(beacon_ies, 5)
            .and_then(|t| t.get(1).copied())
            .unwrap_or(1);
        self.bss_timing = (bi, dtim);
        // The association response carries the AP's capabilities for us;
        // the beacon fills in what it leaves out (e.g. WMM parameters).
        let mut ies = Vec::new();
        ies.try_reserve_exact(resp_ies.len() + beacon_ies.len())
            .map_err(|_| ENOMEM)?;
        ies.extend_from_slice(resp_ies);
        ies.extend_from_slice(beacon_ies);
        if self.band == Band::B6G && !caps::vlp_6ghz_ap(&ies, self.channel) {
            return Err(EINVAL);
        }
        let link = caps::negotiate_band(&self.profile, &ies, self.band, self.channel);
        if !permitted_width(
            &self.channels,
            self.band,
            self.channel,
            link.center,
            link.width.code(),
        ) {
            return Err(EINVAL);
        }
        let qos = qos || link.qos;
        let name = caps::describe(&link, self.band == Band::B2G);
        if link.mode >= Mode::Ht {
            log!(
                "[iwlwifi] associated (aid {aid}): {name}, A-MPDU up to {} KiB",
                8u32 << link.ampdu_exp
            );
        } else {
            log!("[iwlwifi] associated (aid {aid}): {name}");
        }
        let rx_ant = self.antennas.1;
        if self
            .link
            .as_ref()
            .is_none_or(|l| l.width != link.width || l.center != link.center)
        {
            self.cmd(
                LEGACY,
                PHY_CONTEXT,
                &phy_context(
                    FW_CTXT_ACTION_MODIFY,
                    self.band,
                    self.channel,
                    link.width.code(),
                    caps::ctrl_pos(&link),
                    rx_ant,
                ),
            )?;
        }
        self.link = Some(link.clone());
        self.cmd(
            LEGACY,
            MAC_CONTEXT,
            &self.mac_cmd(FW_CTXT_ACTION_MODIFY, bssid, Some((aid, bi, dtim)), qos),
        )?;
        let chains = self.antennas.0 as u8;
        let flags = sta_flags(&link, chains.count_ones() as u8);
        self.cmd(
            LEGACY,
            ADD_STA,
            &add_sta(true, bssid, aid, flags, self.tid_disable, false),
        )?;
        if let Some(he) = link.he.as_ref().filter(|_| self.he_ctxt_ver != 0) {
            self.cmd(
                DATA_PATH,
                STA_HE_CTXT,
                &he_sta_context(self.he_ctxt_ver, he),
            )?;
        }
        self.cmd(
            DATA_PATH,
            TLC_MNG_CONFIG,
            &tlc_config(&link, self.band != Band::B2G, chains),
        )?;
        self.dev.link.lock().qos = qos;
        Ok(())
    }

    /// Leave the current network (sending deauthentication if associated).
    fn disconnect(&mut self, why: &'static str) -> KResult<()> {
        if let Some(mut s) = self.sta.take() {
            if matches!(
                s.state,
                State::Connected | State::Handshake | State::Associating
            ) {
                for o in s.disconnect() {
                    if let Output::TxMgmt(f) = o {
                        match self.send_mgmt(&f, self.pmf) {
                            Ok(()) => time::sleep_ms(20),
                            // A full queue need not block an explicit disconnect.
                            Err(EAGAIN) => log!("[iwlwifi] deauthentication queue full"),
                            Err(e) => return Err(e),
                        }
                    }
                }
            }
            log!("[iwlwifi] {}", why);
        }
        self.teardown()
    }

    /// Apply the power-save policy: device power save follows the policy;
    /// MAC power save and beacon filtering only while associated. The
    /// firmware leaves power save by itself on traffic (100 ms timeouts).
    fn power_tick(&mut self) -> KResult<()> {
        if self.fw.is_none() {
            return Ok(());
        }
        let want = self.dev.power_mode.load(Ordering::Relaxed) == PS_ON;
        let assoc = self.dev.link.lock().connected;
        if self.ps_applied == Some((want, assoc)) {
            return Ok(());
        }
        self.cmd(LEGACY, POWER_TABLE, &device_power(want))?;
        if assoc {
            let (bi, dtim) = self.bss_timing;
            self.cmd(LEGACY, MAC_PM_POWER_TABLE, &mac_power(want, bi, dtim))?;
            let ver = self
                .fw
                .as_ref()
                .and_then(|f| f.cmd_version(LEGACY, BEACON_FILTER_CONFIG))
                .unwrap_or(3);
            self.cmd(LEGACY, BEACON_FILTER_CONFIG, &beacon_filter(ver, want))?;
        }
        self.ps_applied = Some((want, assoc));
        self.dev.status.lock().power = if want { "on" } else { "off" };
        crate::wm::invalidate();
        Ok(())
    }

    fn teardown(&mut self) -> KResult<()> {
        // Removing a station alone is not a DMA fence. Firmware may still
        // own its TFDs (including the deauthentication frame). Quiesce and
        // reset before freeing the queues; poll boots the next association.
        if self.sta_added || self.bound {
            return if self.halt() { Ok(()) } else { Err(EIO) };
        }
        self.igtk = false;
        self.dev.rxq.lock().clear();
        self.ps_applied = None;
        self.sta = None;
        self.reset_link_state();
        {
            let mut l = self.dev.link.lock();
            l.connected = false;
            l.ptk = false;
        }
        crate::wm::invalidate();
        Ok(())
    }
}
