//! Polled guest Ethernet stack. DHCP supplies the address, route and DNS servers.
#[cfg(feature = "native-run")]
pub(crate) mod streams;
use alloc::{vec, vec::Vec};
use crate::{e1000, sync::SpinLock, timer};
use smoltcp::{iface::{Config, Interface, SocketHandle, SocketSet}, phy, socket::{dhcpv4,dns,tcp,udp},
    time::Instant, wire::{DnsQueryType, EthernetAddress, IpAddress, IpCidr, Ipv4Address}};

struct Nic([u8; 2048]);
struct Rx<'a>(&'a [u8]);
struct Tx;
impl phy::RxToken for Rx<'_> {
    fn consume<R,F: FnOnce(&[u8])->R>(self, f:F)->R { f(self.0) }
}
impl phy::TxToken for Tx {
    fn consume<R,F: FnOnce(&mut [u8])->R>(self,n:usize,f:F)->R {
        let mut frame = [0; 1514];
        let result = f(&mut frame[..n]);
        let _ = e1000::send_frame(&frame[..n]);
        result
    }
}
impl phy::Device for Nic {
    type RxToken<'a> = Rx<'a>;
    type TxToken<'a> = Tx;
    fn receive(&mut self, _:Instant)->Option<(Rx<'_>,Tx)> {
        if !e1000::tx_ready() { return None; }
        let n = e1000::receive(&mut self.0)?;
        Some((Rx(&self.0[..n]),Tx))
    }
    fn transmit(&mut self,_:Instant)->Option<Tx> { e1000::tx_ready().then_some(Tx) }
    fn capabilities(&self)->phy::DeviceCapabilities {
        let mut caps = phy::DeviceCapabilities::default();
        caps.max_transmission_unit = 1514;
        caps.medium = phy::Medium::Ethernet;
        caps.max_burst_size = Some(6);
        caps
    }
}

fn tcp_socket() -> tcp::Socket<'static> {
    tcp::Socket::new(tcp::SocketBuffer::new(vec![0; 32768]),tcp::SocketBuffer::new(vec![0; 16384]))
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
        self.sockets.get_mut::<tcp::Socket>(socket)
            .connect(self.iface.context(), (ip, port), local).map_err(|_| ())
    }
}
fn timestamp() -> Instant { Instant::from_millis((timer::ticks()*10) as i64) }
struct Network {
    nic: Nic,
    iface: Interface,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    dns: SocketHandle,
    stream: SocketHandle,
    echo: [(u16, SocketHandle, SocketHandle); 2],
    gateway: [u8;4],
    primary_dns: Option<[u8; 4]>,
    query: Option<dns::QueryHandle>,
    connecting: bool,
    next_port: u16,
}
static NETWORK: SpinLock<Option<Network>> = SpinLock::new(None);

/// Initialize the interface when a supported Ethernet controller is present.
pub fn init(mac:[u8;6]) {
    if mac == [0;6] || mac[0] & 1 != 0 { return; }
    let mut nic = Nic([0;2048]);
    let mut config = Config::new(EthernetAddress(mac).into());
    config.random_seed = unsafe { core::arch::x86_64::_rdtsc() };
    let iface = Interface::new(config,&mut nic,timestamp());
    let mut sockets = SocketSet::new(Vec::new());
    let dhcp = sockets.add(dhcpv4::Socket::new());
    let dns = sockets.add(dns::Socket::new(&[],Vec::new()));
    let stream = sockets.add(tcp_socket());
    let echo = [7,9999].map(|port| {
        let buffer = || udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY;4], vec![0;4096]);
        let mut datagram = udp::Socket::new(buffer(),buffer());
        datagram.bind(port).unwrap();
        (port,sockets.add(datagram),sockets.add(tcp_socket()))
    });
    *NETWORK.lock() = Some(Network {nic,iface,sockets,dhcp,dns,stream,echo,gateway:[0;4],
        primary_dns:None,query:None,connecting:false,next_port:49152});
    poll();
}

/// Service link traffic, DHCP leases, DNS and retransmission timers.
pub fn poll() {
    let mut slot = NETWORK.lock();
    let Some(n) = slot.as_mut() else { return };
    n.iface.poll(timestamp(),&mut n.nic,&mut n.sockets);
    if let Some(event) = n.sockets.get_mut::<dhcpv4::Socket>(n.dhcp).poll() {
        n.iface.update_ip_addrs(|ips|ips.clear());
        n.iface.routes_mut().remove_default_ipv4_route();
        n.gateway = [0;4];
        n.primary_dns = None;
        let mut servers = Vec::new();
        if let dhcpv4::Event::Configured(c) = event {
            n.iface.update_ip_addrs(|ips| { let _ = ips.push(IpCidr::Ipv4(c.address)); });
            if let Some(router) = c.router {
                let _ = n.iface.routes_mut().add_default_ipv4_route(router);
                n.gateway = router.octets();
            }
            servers.extend(c.dns_servers.iter().copied().map(IpAddress::Ipv4));
            n.primary_dns = c.dns_servers.first().map(|ip| ip.octets());
            crate::diagnostics::serial_puts("[net] DHCP lease acquired\n");
        }
        n.sockets.get_mut::<dns::Socket>(n.dns).update_servers(&servers);
    }
    for (port,udp,tcp) in n.echo {
        let socket = n.sockets.get_mut::<udp::Socket>(udp);
        let mut data = [0;1500];
        if let Ok((len,remote)) = socket.recv_slice(&mut data) { let _ = socket.send_slice(&data[..len], remote.endpoint); }
        let socket = n.sockets.get_mut::<tcp::Socket>(tcp);
        if !socket.is_open() { let _ = socket.listen(port); }
        if socket.can_recv() && socket.can_send() {
            let room = (socket.send_capacity()-socket.send_queue()).min(data.len());
            if let Ok(n) = socket.recv_slice(&mut data[..room]) { let _ = socket.send_slice(&data[..n]); }
        } else if socket.state() == tcp::State::CloseWait && !socket.can_recv() { socket.close(); }
    }
}

pub fn our_ip() -> [u8;4] { NETWORK.lock().as_ref().and_then(|n| n.iface.ipv4_addr()).map_or([0;4],|ip|ip.octets()) }
pub fn gateway() -> [u8;4] { NETWORK.lock().as_ref().map_or([0;4], |n|n.gateway) }

/// First IPv4 resolver advertised by the current DHCP lease.
pub fn primary_dns() -> Option<[u8; 4]> {
    NETWORK.lock().as_ref().and_then(|n| n.primary_dns)
}

pub fn disconnect() {
    if let Some(n) = NETWORK.lock().as_mut() {
        if let Some(q) = n.query.take() { n.sockets.get_mut::<dns::Socket>(n.dns).cancel_query(q); }
        n.sockets.get_mut::<tcp::Socket>(n.stream).abort();
        n.connecting = false;
    }
}

/// Poll connection establishment. -11 means the worker should yield.
pub fn connect(host:&str, port:u16) -> i64 {
    let mut slot = NETWORK.lock();
    let Some(n) = slot.as_mut() else { return -19 };
    if n.iface.ipv4_addr().is_none() { return -11; }
    if !n.connecting {
        let ip = if let Ok(ip) = host.parse::<Ipv4Address>() { IpAddress::Ipv4(ip) } else {
            let dns = n.sockets.get_mut::<dns::Socket>(n.dns);
            if n.query.is_none() {
                let Ok(query) = dns.start_query(n.iface.context(),host,DnsQueryType::A) else { return -2 };
                n.query = Some(query);
            }
            match dns.get_query_result(n.query.unwrap()) {
                Ok(ips) => { n.query = None; let Some(ip) = ips.first() else { return -2 }; *ip }
                Err(dns::GetQueryResultError::Pending) => return -11,
                Err(_) => { n.query = None; return -2; }
            }
        };
        if n.connect_tcp(n.stream, ip, port).is_err() { return -1; }
        n.connecting = true;
    }
    match n.sockets.get::<tcp::Socket>(n.stream).state() {
        tcp::State::Established => 0, tcp::State::SynSent => -11, _ => -1,
    }
}

pub fn recv(bytes:&mut [u8]) -> i64 {
    let mut slot = NETWORK.lock();
    let Some(n) = slot.as_mut() else { return -19 };
    recv_from(n.sockets.get_mut::<tcp::Socket>(n.stream), bytes)
}
fn recv_from(s: &mut tcp::Socket, bytes: &mut [u8]) -> i64 {
    if s.can_recv() { s.recv_slice(bytes).map_or(-1,|len|len as i64) }
    else if s.may_recv() { -11 } else { 0 }
}
pub fn send(bytes:&[u8]) -> i64 {
    let mut slot = NETWORK.lock();
    let Some(n) = slot.as_mut() else { return -19 };
    send_to(n.sockets.get_mut::<tcp::Socket>(n.stream), bytes)
}
fn send_to(s: &mut tcp::Socket, bytes: &[u8]) -> i64 {
    if s.can_send() { s.send_slice(bytes).map_or(-1,|len|len as i64) }
    else if s.may_send() { -11 } else { -1 }
}
