//! Native BSP network manager. Per-interface ownership adapted from RustOS
//! src/net/mod.rs (GPL-2.0-or-later); Voryael stream ABI and smoltcp 0.12.
#[cfg(feature = "native-run")]
pub(crate) mod streams;
pub(crate) mod tools;
mod resolver;
pub(crate) mod ethernet;
mod virtio;
use resolver::{Answer, Client, Query, Resolver};
use crate::{diagnostics, e1000, pci, sync::SpinLock, timer};
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};
use smoltcp::{
    iface::{Config, Interface, SocketHandle, SocketSet},
    phy,
    socket::{dhcpv4, tcp, udp},
    time::Instant,
    wire::{EthernetAddress, IpAddress, IpCidr, Ipv4Address},
};

pub(crate) const VECTOR: u8 = 83;
static PENDING: AtomicBool = AtomicBool::new(false);

/// Shared interrupt top half: never enter the stack or lock a device here.
pub(crate) fn notify() { PENDING.store(true, Ordering::Release); }

/// Idle CPUs check the deferred work flag with local IRQs masked.
pub(crate) fn pending() -> bool { PENDING.load(Ordering::Acquire) }

pub(crate) trait NetDevice: Send {
    fn driver(&self) -> &'static str;
    fn mac(&self) -> [u8; 6];
    fn link_up(&self) -> bool;
    fn tx_ready(&mut self) -> bool;
    fn transmit(&mut self, frame: &[u8]) -> bool;
    fn receive(&mut self, out: &mut [u8]) -> Option<usize>;
    /// Publish all descriptors prepared by this bounded stack pass before
    /// the broker can idle or another caller can close a socket.
    fn flush_queues(&mut self) {}
    /// Cumulative receive and transmit queue notifications, when applicable.
    fn notifications(&self) -> Option<(u64, u64)> { None }
    /// Success returns all DMA ownership to the driver. On failure retain
    /// the device, its buffers and translations until the machine resets.
    fn shutdown(&mut self) -> Result<(), &'static str>;
    fn acknowledge(&self) {}
}

pub(crate) fn valid_mac(m: [u8; 6]) -> bool {
    m != [0; 6] && m[0] & 1 == 0
}
struct Nic {
    device: Option<Box<dyn NetDevice>>,
    // Quarantined devices are unreachable from the smoltcp data path.
    quarantine: Option<Box<dyn NetDevice>>,
    wired: Option<ethernet::Binding>,
    // Keep indices and application socket ownership stable across eject.
    // A removed adapter has no hardware access or DMA grants.
    removed: bool,
    driver: &'static str,
    mac: [u8; 6],
    buf: Box<[u8; 1514]>,
    budget: u8,
    rx: u64,
    tx: u64,
    drops: u64,
}
impl Nic {
    fn flush(&mut self) {
        if let Some(device) = self.device.as_mut() { device.flush_queues(); }
    }
}
struct Rx<'a>(&'a [u8]);
struct Tx<'a>(&'a mut dyn NetDevice, &'a mut u64, &'a mut u64);
impl phy::RxToken for Rx<'_> {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(self.0)
    }
}
impl phy::TxToken for Tx<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, n: usize, f: F) -> R {
        let mut frame = [0; 1514];
        let result = f(&mut frame[..n]);
        if self.0.transmit(&frame[..n]) {
            *self.1 += n as u64
        } else {
            *self.2 += 1
        }
        result
    }
}
impl phy::Device for Nic {
    type RxToken<'a> = Rx<'a>;
    type TxToken<'a> = Tx<'a>;
    fn receive(&mut self, _: Instant) -> Option<(Rx<'_>, Tx<'_>)> {
        let device = self.device.as_deref_mut()?;
        if self.budget == 0 || !device.tx_ready() {
            return None;
        }
        let n = device.receive(&mut self.buf[..])?;
        self.budget -= 1;
        self.rx += n as u64;
        Some((
            Rx(self.buf.get(..n)?),
            Tx(device, &mut self.tx, &mut self.drops),
        ))
    }
    fn transmit(&mut self, _: Instant) -> Option<Tx<'_>> {
        let device = self.device.as_deref_mut()?;
        if !device.tx_ready() {
            return None;
        }
        Some(Tx(device, &mut self.tx, &mut self.drops))
    }
    fn capabilities(&self) -> phy::DeviceCapabilities {
        let mut caps = phy::DeviceCapabilities::default();
        caps.max_transmission_unit = 1514;
        caps.medium = phy::Medium::Ethernet;
        caps.max_burst_size = Some(32);
        caps
    }
}

fn try_tcp_socket() -> Option<tcp::Socket<'static>> {
    fn buffer(n: usize) -> Option<tcp::SocketBuffer<'static>> {
        Some(tcp::SocketBuffer::new(buffer_storage(n, 0)?))
    }
    let mut socket = tcp::Socket::new(
        buffer(32768)?,
        buffer(16384)?,
    );
    // Bound a lost SYN and unacknowledged sends. smoltcp leaves established
    // idle connections alone while there is no data in flight.
    socket.set_timeout(Some(smoltcp::time::Duration::from_secs(30)));
    Some(socket)
}

fn buffer_storage<T: Clone>(n: usize, value: T) -> Option<Vec<T>> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).ok()?;
    v.resize(n, value);
    Some(v)
}
impl Network {
    fn connect_tcp(&mut self, socket: SocketHandle, ip: IpAddress, port: u16) -> Result<(), ()> {
        // After wrapping the ephemeral range, skip ports still owned by
        // another connection (including the original document stream).
        let local = loop {
            let candidate = self.next_port;
            self.next_port = candidate.checked_add(1).unwrap_or(49152);
            if !self.sockets.iter().any(|(_, s)| matches!(s,
                smoltcp::socket::Socket::Tcp(t) if t.local_endpoint().is_some_and(|e| e.port == candidate))) {
                break candidate;
            }
        };
        self.sockets
            .get_mut::<tcp::Socket>(socket)
            .connect(self.iface.context(), (ip, port), local)
            .map_err(|_| ())
    }
}
fn timestamp() -> Instant {
    Instant::from_millis((timer::ticks() * 10) as i64)
}
struct Network {
    id: usize,
    enabled: bool,
    carrier: bool,
    priority: u8,
    fixed: Option<(smoltcp::wire::Ipv4Cidr, Ipv4Address, Ipv4Address)>,
    nic: Nic,
    iface: Interface,
    sockets: SocketSet<'static>,
    stream_capacity: usize,
    dhcp: Option<SocketHandle>,
    since: u64,
    leases: u64,
    dns: Resolver,
    stream: SocketHandle,
    echo: Vec<(u16, SocketHandle, SocketHandle)>,
    gateway: [u8; 4],
    primary_dns: Option<[u8; 4]>,
    query: Option<(Query, u64)>,
    connecting: bool,
    next_port: u16,
}
struct Manager {
    interfaces: Vec<Network>,
    active: usize,
    legacy: Option<usize>,
    automatic: bool,
    last: Option<(usize, [u8; 4], bool)>,
}
static NETWORK: SpinLock<Manager> = SpinLock::new(Manager {
    interfaces: Vec::new(),
    active: 0,
    legacy: None,
    automatic: false,
    last: None,
});
impl Manager {
    fn as_mut(&mut self) -> Option<&mut Network> {
        self.interfaces.get_mut(self.active)
    }
    fn as_ref(&self) -> Option<&Network> {
        self.interfaces.get(self.active)
    }
    fn legacy(&mut self) -> Option<&mut Network> {
        self.interfaces.get_mut(self.legacy?)
    }
    /// Directly attached networks precede the preferred default route.
    /// Break equal-prefix ties by configured priority and stable NIC order.
    fn route(&self, dst: Ipv4Address) -> usize {
        self.interfaces
            .iter()
            .filter(|n| n.carrier)
            .filter_map(|n| {
                let prefix = n.iface.ip_addrs().iter().find_map(|cidr| match cidr {
                    IpCidr::Ipv4(v4) if v4.contains_addr(&dst) => Some(v4.prefix_len()),
                    _ => None,
                })?;
                Some((prefix, n.priority, core::cmp::Reverse(n.id)))
            })
            .max()
            .map_or(self.active, |(_, _, id)| id.0)
    }
    fn select(&mut self) {
        if let Some(n) = self.interfaces.iter().max_by_key(|n| {
            let configured = n.iface.ipv4_addr().is_some();
            (
                n.enabled && n.carrier,
                !n.nic.removed,
                configured,
                n.gateway != [0; 4],
                n.priority,
                core::cmp::Reverse(n.id),
            )
        }) {
            self.active = n.id
        }
    }
}

/// Enumerate every bus and function. No DHCP until enabled by boot policy.
pub(crate) fn discover() {
    pci::enumerate(|b, s, f, id, class| {
        if class >> 16 != 0x0200 {
            return;
        }
        let func = pci::device::Function(b, s, f);
        if id == 0x07b0_15ad {
            diagnostics::serial_puts("[net] VMXNET3 unsupported; select E1000E or E1000\n");
            return;
        }
        let Some(binding) = ethernet::Binding::identify(func, id, class) else { return };
        if let Err(e) = ethernet::attach(binding) {
            diagnostics::record(format_args!("[net] {b:02x}:{s:02x}.{f} {e}\n"), false);
        }
    });
}

// Three permanent sockets, four diagnostic listeners and two for traceroute.
const SYSTEM_SOCKETS: usize = 9;

pub(crate) fn register_radio<T: NetDevice + 'static>(radio: T) -> Result<(), &'static str> {
    register(None, || Ok(crate::allocator::try_box_with("network allocation failed", || Ok(radio))?))
}

fn register(
    wired: Option<ethernet::Binding>,
    probe: impl FnOnce() -> Result<Box<dyn NetDevice>, &'static str>,
) -> Result<(), &'static str> {
    // Registration belongs to the BSP. Pin it from the reservation through
    // publication without holding the network lock across device startup.
    let _pin = crate::cpu::Pin::new();
    debug_assert_eq!(crate::cpu::slot(), 0);
    const OOM: &str = "network allocation failed";
    NETWORK.lock().interfaces.try_reserve(1).map_err(|_| OOM)?;
    let buf = crate::allocator::try_box_with(OOM, || Ok([0; 1514]))?;
    // SocketSet::add grows its backing Vec infallibly. Reserve metadata
    // before admitting applications. Leave space for DHCP, DNS, the legacy
    // stream, diagnostic listeners and both traceroute sockets. TCP buffers
    // themselves are allocated fallibly only on connect.
    #[cfg(not(feature = "native-run"))]
    let (mut stream_capacity, query_limit) = (0usize, 0);
    #[cfg(feature = "native-run")]
    let (mut stream_capacity, query_limit) = {
        let limits = crate::process::limits();
        // The boot app exits before Browser starts. Only installed systems
        // also run granted foreground pipelines alongside Browser.
        let owners = if cfg!(feature = "installed-system") { limits.stages + 1 } else { 1 };
        ((limits.sockets * owners).min(1024), limits.queries)
    };
    let mut storage = Vec::new();
    while storage.try_reserve_exact(stream_capacity + SYSTEM_SOCKETS).is_err() {
        if stream_capacity == 0 { return Err(OOM); }
        stream_capacity /= 2;
    }
    let mut sockets = SocketSet::new(storage);
    let dhcp = Some(sockets.add(dhcpv4::Socket::new()));
    let dns = Resolver::new(&mut sockets, query_limit);
    let stream = sockets.add(try_tcp_socket().ok_or(OOM)?);
    // Echo is a diagnostic service. A booted desktop must not start a
    // listener or allocate its buffers merely because it acquired a link.
    let diagnostic = !cfg!(feature = "accounts")
        && crate::limine::cmdline().split_ascii_whitespace().any(|arg| arg == "net-echo");
    let mut echo = Vec::new();
    if diagnostic {
        echo.try_reserve_exact(2).map_err(|_| OOM)?;
        for port in [7, 9999] {
            let buffer = || Some(udp::PacketBuffer::new(
                buffer_storage(DATAGRAMS, udp::PacketMetadata::EMPTY)?,
                buffer_storage(1536 * DATAGRAMS, 0)?));
            let mut datagram = udp::Socket::new(buffer().ok_or(OOM)?, buffer().ok_or(OOM)?);
            datagram.bind(port).map_err(|_| "diagnostic bind failed")?;
            echo.push((port, sockets.add(datagram), sockets.add(try_tcp_socket().ok_or(OOM)?)));
        }
    }
    let device = probe()?;
    let mac = device.mac();
    let driver = device.driver();
    let priority = match driver {
        "virtio-net" => 90,
        "e1000e" => 80,
        "e1000" => 70,
        _ => 50,
    };
    let mut nic = Nic { device: Some(device), quarantine: None, wired, removed: false, driver, mac,
                        buf, budget: 0, rx: 0, tx: 0, drops: 0 };
    let mut config = Config::new(EthernetAddress(mac).into());
    config.random_seed = crate::random::layout().unwrap_or_else(|| unsafe { core::arch::x86_64::_rdtsc() });
    let iface = Interface::new(config, &mut nic, timestamp());
    let mut manager = NETWORK.lock();
    let id = manager.interfaces.len();
    let enabled = manager.automatic || wired.is_none();
    diagnostics::record(format_args!("[net] {id} {driver} registered\n"), false);
    manager.interfaces.push(Network {
        id,
        priority,
        enabled,
        carrier: false,
        fixed: None,
        nic,
        iface,
        sockets,
        stream_capacity,
        dhcp,
        dns,
        stream,
        echo,
        gateway: [0; 4],
        since: timer::ticks(),
        leases: 0,
        primary_dns: None,
        query: None,
        connecting: false,
        next_port: 49152,
    });
    manager.select();
    Ok(())
}

/// Activate automatic Ethernet; idempotent across installer and login.
pub fn init() {
    if let Err(e) = ethernet::set_all(true) {
        diagnostics::record(format_args!("[net] startup: {e}\n"), false);
    }
    poll();
}

/// Service link traffic, DHCP leases, DNS and retransmission timers.
pub fn poll() {
    crate::wifi::poll();
    let mut slot = NETWORK.lock();
    // Clear before touching the rings. A later arrival re-arms the next
    // drain even if it races the last descriptor of the present batch.
    PENDING.swap(false, Ordering::AcqRel);
    for n in &mut slot.interfaces {
        let link = n.nic.device.as_ref().is_some_and(|device| {
            device.acknowledge();
            n.enabled && device.link_up()
        });
        if link != n.carrier {
            n.carrier = link;
            n.reset();
            diagnostics::record(format_args!(
                "[net] {} link {}\n",
                n.id,
                if link { "up" } else { "down" }
            ), false);
        }
        if link {
            service(n)
        }
    }
    slot.select();
    let Some(n) = slot.as_ref() else { return };
    let state = (n.id, n.ip(), n.carrier);
    let wifi = n.nic.wired.is_none();
    if slot.last != Some(state) {
        let old = slot.last.replace(state);
        drop(slot);
        crate::wm::invalidate();
        if old.is_some_and(|s| s.1 != state.1 || s.0 != state.0) {
            if state.1 != [0; 4] {
                crate::notifications::post(
                    "Settings",
                    if wifi {
                        "Wi-Fi address configured"
                    } else {
                        "Ethernet address configured"
                    },
                );
            } else if old.is_some_and(|s| s.1 != [0; 4]) {
                crate::notifications::post("Settings", "Network connection lost");
            }
        }
    }
}

impl Network {
    fn ip(&self) -> [u8; 4] {
        self.iface.ipv4_addr().map_or([0; 4], |a| a.octets())
    }
    fn invalidate_address(&mut self) {
        for (_, s) in self.sockets.iter_mut() {
            if let smoltcp::socket::Socket::Tcp(t) = s {
                t.abort()
            }
        }
        self.dns.reset(&mut self.sockets);
        self.query = None;
    }
    fn reset(&mut self) {
        self.since = timer::ticks();
        self.invalidate_address();
        self.iface.update_ip_addrs(|ips| ips.clear());
        self.iface.routes_mut().remove_default_ipv4_route();
        self.gateway = [0; 4];
        self.primary_dns = None;
        if let Some(h) = self.dhcp {
            self.sockets.get_mut::<dhcpv4::Socket>(h).reset();
        }
        if !self.carrier {
            return;
        }
        let [a, b, c, d, e, f] = self.nic.mac;
        let v6 = core::net::Ipv6Addr::from([
            0xfe,
            0x80,
            0,
            0,
            0,
            0,
            0,
            0,
            a ^ 2,
            b,
            c,
            0xff,
            0xfe,
            d,
            e,
            f,
        ]);
        self.iface.update_ip_addrs(|ips| {
            let _ = ips.push(IpCidr::new(v6.into(), 64));
        });
        if let Some((addr, router, resolver)) = self.fixed {
            self.iface.update_ip_addrs(|ips| {
                let _ = ips.push(IpCidr::Ipv4(addr));
            });
            if !router.is_unspecified() {
                let _ = self.iface.routes_mut().add_default_ipv4_route(router);
                self.gateway = router.octets();
            }
            if !resolver.is_unspecified() {
                self.primary_dns = Some(resolver.octets());
                self.dns.update(&mut self.sockets, &[resolver.into()]);
            }
        }
    }
}
const DATAGRAMS: usize = 16;

fn service(n: &mut Network) {
    n.nic.budget = 48;
    n.iface.poll(timestamp(), &mut n.nic, &mut n.sockets);
    if n.nic.budget == 0 { notify(); }
    if let Some(event) = n
        .dhcp
        .and_then(|h| n.sockets.get_mut::<dhcpv4::Socket>(h).poll())
    {
        let next_ip = match &event {
            dhcpv4::Event::Configured(c) => Some(c.address.address()),
            dhcpv4::Event::Deconfigured => None,
        };
        let changed = n.iface.ipv4_addr().is_some() && n.iface.ipv4_addr() != next_ip;
        n.iface
            .update_ip_addrs(|ips| ips.retain(|a| matches!(a, IpCidr::Ipv6(_))));
        n.iface.routes_mut().remove_default_ipv4_route();
        n.gateway = [0; 4];
        n.primary_dns = None;
        let mut servers = [IpAddress::Ipv4(Ipv4Address::UNSPECIFIED); smoltcp::wire::DHCP_MAX_DNS_SERVER_COUNT];
        let mut count = 0;
        if let dhcpv4::Event::Configured(c) = event {
            n.leases += 1;
            n.iface.update_ip_addrs(|ips| {
                let _ = ips.push(IpCidr::Ipv4(c.address));
            });
            if let Some(router) = c.router {
                let _ = n.iface.routes_mut().add_default_ipv4_route(router);
                n.gateway = router.octets();
            }
            for server in &c.dns_servers {
                servers[count] = IpAddress::Ipv4(*server);
                count += 1;
            }
            n.primary_dns = c.dns_servers.first().map(|ip| ip.octets());
            crate::diagnostics::serial_puts("[net] DHCP lease acquired\n");
        }
        if changed {
            n.invalidate_address();
            n.since = timer::ticks();
        }
        n.dns.update(&mut n.sockets, &servers[..count]);
    }
    let mut queued = false;
    for &(port, udp, tcp) in &n.echo {
        let socket = n.sockets.get_mut::<udp::Socket>(udp);
        let mut data = [0; 1500];
        // A 4 KiB queue accepted just three full datagrams before the
        // socket was serviced. Drain a bounded burst during this pass.
        for _ in 0..DATAGRAMS {
            if !socket.can_send() { break; }
            let Ok((len, remote)) = socket.recv_slice(&mut data) else { break };
            queued |= socket.send_slice(&data[..len], remote.endpoint).is_ok();
        }
        let socket = n.sockets.get_mut::<tcp::Socket>(tcp);
        if !socket.is_open() {
            let _ = socket.listen(port);
        }
        // Drain one send window, without imposing a single-MTU limit on
        // each scheduler tick or letting a busy peer monopolize the BSP.
        for _ in 0..12 {
            if !socket.can_recv() || !socket.can_send() {
                break;
            }
            let room = (socket.send_capacity() - socket.send_queue()).min(data.len());
            let Ok(len) = socket.recv_slice(&mut data[..room]) else {
                break;
            };
            queued |= socket.send_slice(&data[..len]).is_ok();
        }
        if socket.state() == tcp::State::CloseWait && !socket.can_recv() {
            socket.close();
        }
    }
    // smoltcp dispatches at most one segment per socket per egress pass.
    // Drain ready data up to one window without spinning on a blocked NIC.
    if queued
        || n.sockets.iter().any(|(_, s)| {
            matches!(s,
        smoltcp::socket::Socket::Tcp(t) if t.send_queue()!=0)
        })
    {
        for _ in 0..DATAGRAMS {
            let before = n.nic.tx;
            n.iface.poll_egress(timestamp(), &mut n.nic, &mut n.sockets);
            if before == n.nic.tx {
                break;
            }
        }
    }
    n.nic.flush();
}

pub(crate) fn shutdown() {
    #[cfg(feature = "installed-system")]
    crate::setup::profiles::lock();
    crate::wifi::shutdown();
    if let Err(e) = ethernet::set_all(false) {
        diagnostics::record(format_args!("[net] shutdown: {e}\n"), false);
    }
}
pub fn mac() -> [u8; 6] {
    NETWORK
        .lock()
        .as_ref()
        .map_or([0; 6], |n| n.nic.mac)
}
pub fn link_up() -> bool {
    NETWORK.lock().as_ref().is_some_and(|n| n.carrier)
}
pub fn driver() -> &'static str {
    NETWORK
        .lock()
        .as_ref()
        .map_or("None", |n| n.nic.driver)
}
pub fn selection() -> (usize, u8) {
    NETWORK
        .lock()
        .as_ref()
        .map_or((0, 0), |n| (n.id, n.priority))
}
pub fn wireless() -> bool {
    NETWORK
        .lock()
        .as_ref()
        .is_some_and(|n| n.nic.wired.is_none())
}
pub fn wired_enabled() -> bool {
    NETWORK
        .lock()
        .interfaces
        .iter()
        .any(|n| n.nic.wired.is_some() && !n.nic.removed && n.enabled)
}
pub fn wired(on: bool) -> Result<(), &'static str> {
    #[cfg(feature = "installed-system")]
    if !crate::setup::session_owner() {
        return Err("Only the owner can change interface policy");
    }
    if on && !NETWORK.lock().interfaces.iter().any(|n| n.nic.wired.is_some()) {
        return Err("No Ethernet adapter");
    }
    let result = ethernet::set_all(on);
    poll();
    result
}
pub fn label() -> &'static str {
    match NETWORK.lock().as_ref() {
        None => "No network adapter",
        Some(n) if n.nic.removed => "No network adapter",
        Some(n) if !n.enabled => "Network disabled",
        Some(n) if !n.carrier => "Disconnected",
        Some(n) if n.ip() == [0; 4] && timer::ticks().saturating_sub(n.since) > 1500 => {
            "DHCP retrying"
        }
        Some(n) if n.ip() == [0; 4] => "Waiting for DHCP",
        Some(n) if n.nic.wired.is_none() => "Wi-Fi connected",
        _ => "Ethernet connected",
    }
}
pub fn our_ip() -> [u8; 4] {
    NETWORK
        .lock()
        .as_ref()
        .and_then(|n| n.iface.ipv4_addr())
        .map_or([0; 4], |ip| ip.octets())
}
pub fn gateway() -> [u8; 4] {
    NETWORK.lock().as_ref().map_or([0; 4], |n| n.gateway)
}

/// First IPv4 resolver advertised by the current DHCP lease.
pub fn primary_dns() -> Option<[u8; 4]> {
    NETWORK.lock().as_ref().and_then(|n| n.primary_dns)
}

pub fn disconnect() {
    let mut slot = NETWORK.lock();
    if let Some(n) = slot.legacy() {
        if let Some((q, _)) = n.query.take() {
            n.dns.poll(&mut n.sockets, q, true);
        }
        n.sockets.get_mut::<tcp::Socket>(n.stream).abort();
        n.connecting = false;
    }
    slot.legacy = None;
}

/// Poll connection establishment. -11 means the worker should yield.
pub fn connect(host: &str, port: u16) -> i64 {
    let mut slot = NETWORK.lock();
    if slot.legacy.is_none() && slot.as_ref().is_some_and(|n| n.ip() != [0; 4]) {
        slot.legacy = Some(host.parse().map_or(slot.active, |ip| slot.route(ip)));
    }
    let Some(n) = slot.legacy() else { return -11 };
    if n.iface.ipv4_addr().is_none() {
        if n.connecting {
            return -1;
        }
        slot.legacy = None;
        return -11;
    }
    if !n.connecting {
        let ip = if let Ok(ip) = host.parse::<Ipv4Address>() {
            IpAddress::Ipv4(ip)
        } else {
            if n.query.is_none() {
                let Ok(query) = n.dns.begin(&mut n.sockets, &mut n.iface, Client::Legacy, host) else {
                    return -2;
                };
                n.query = Some((query, timer::ticks() + 1000));
            }
            let (query, until) = n.query.unwrap();
            match n.dns.poll(&mut n.sockets, query, timer::ticks() >= until) {
                Answer::Address(ip) => {
                    n.query = None;
                    IpAddress::Ipv4(ip)
                }
                Answer::Pending => return -11,
                Answer::Failed | Answer::Stale => {
                    n.query = None;
                    return -2;
                }
            }
        };
        let IpAddress::Ipv4(dst) = ip else { return -2 };
        let route = slot.route(dst);
        slot.legacy = Some(route);
        let n = &mut slot.interfaces[route];
        if n.connect_tcp(n.stream, ip, port).is_err() {
            return -1;
        }
        n.connecting = true;
    }
    let Some(n) = slot.legacy() else { return -19 };
    match n.sockets.get::<tcp::Socket>(n.stream).state() {
        tcp::State::Established => 0,
        tcp::State::SynSent => -11,
        _ => -1,
    }
}

pub fn recv(bytes: &mut [u8]) -> i64 {
    let mut slot = NETWORK.lock();
    let Some(n) = slot.legacy() else { return -19 };
    recv_from(n.sockets.get_mut::<tcp::Socket>(n.stream), bytes)
}
fn recv_from(s: &mut tcp::Socket, bytes: &mut [u8]) -> i64 {
    if s.can_recv() {
        s.recv_slice(bytes).map_or(-1, |len| len as i64)
    } else if s.may_recv() {
        -11
    } else {
        0
    }
}
pub fn send(bytes: &[u8]) -> i64 {
    let mut slot = NETWORK.lock();
    let Some(n) = slot.legacy() else { return -19 };
    send_to(n.sockets.get_mut::<tcp::Socket>(n.stream), bytes)
}
fn send_to(s: &mut tcp::Socket, bytes: &[u8]) -> i64 {
    if s.can_send() {
        s.send_slice(bytes).map_or(-1, |len| len as i64)
    } else if s.may_send() {
        -11
    } else {
        -1
    }
}
