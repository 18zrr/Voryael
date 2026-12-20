//! Bounded, process-owned outbound IPv4 streams. All calls run on the kernel
//! page table; the app only sees descriptor numbers and byte copies.
use super::{
    dns, recv_from, send_to, tcp, tcp_socket, DnsQueryType, IpAddress, Ipv4Address, SocketHandle,
    NETWORK,
};

#[derive(Default)]
pub(crate) struct Streams {
    handles: [Option<(usize, SocketHandle)>; 8],
    // Mio needs a registrable descriptor even if DHCP is still negotiating.
    pending: [Option<(Ipv4Address, u16, u64)>; 8],
    // A graceful close retires the descriptor immediately, but the stack
    // must keep its transmit buffer until queued data and FIN are sent.
    retiring: [Option<u64>; 8],
    queries: [Option<(usize, u64, dns::QueryHandle, u64)>; 8],
}

impl Streams {
    /// Begin an independent DNS A query using the DHCP-supplied resolver.
    pub(crate) fn resolve(&mut self, host: &str) -> i64 {
        let Some(slot) = self.queries.iter().position(Option::is_none) else {
            return -24;
        };
        let mut network = NETWORK.lock();
        let Some(n) = network.as_mut() else {
            return -19;
        };
        if n.iface.ipv4_addr().is_none() {
            return -11;
        }
        let socket = n.sockets.get_mut::<dns::Socket>(n.dns);
        match socket.start_query(n.iface.context(), host, DnsQueryType::A) {
            Ok(handle) => {
                self.queries[slot] =
                    Some((n.id, n.dns_generation, handle, crate::timer::ticks() + 1000));
                slot as i64
            }
            Err(dns::StartQueryError::NoFreeSlot) => -24,
            Err(_) => -22,
        }
    }

    /// Poll or cancel an owned query. A terminal result releases its slot.
    pub(crate) fn query(&mut self, id: u64, cancel: bool) -> i64 {
        let Some(slot) = self.queries.get_mut(id as usize) else {
            return -9;
        };
        let Some((index, generation, handle, until)) = *slot else {
            return -9;
        };
        let mut network = NETWORK.lock();
        let Some(n) = network.interfaces.get_mut(index) else {
            return -19;
        };
        if generation != n.dns_generation {
            *slot = None;
            return if cancel { 0 } else { -2 };
        }
        let socket = n.sockets.get_mut::<dns::Socket>(n.dns);
        if cancel || !n.carrier || crate::timer::ticks() >= until {
            socket.cancel_query(handle);
            *slot = None;
            return if cancel { 0 } else { -2 };
        }
        let result = match socket.get_query_result(handle) {
            Ok(ips) => ips
                .iter()
                .find_map(|addr| match addr {
                    IpAddress::Ipv4(ip) => Some(u32::from_be_bytes(ip.octets()) as i64),
                    _ => None,
                })
                .unwrap_or(-2),
            Err(dns::GetQueryResultError::Pending) => return -11,
            Err(dns::GetQueryResultError::Failed) => -2,
        };
        *slot = None;
        result
    }

    /// Begin a nonblocking connection, retaining its destination until DHCP
    /// supplies a source address if the application started early in boot.
    pub(crate) fn connect(&mut self, ip: [u8; 4], port: u16) -> i64 {
        self.reap();
        let Some(fd) = self.handles.iter().position(Option::is_none) else {
            return -24;
        };
        let mut network = NETWORK.lock();
        let ip = Ipv4Address::from(ip);
        let route = network.route(ip);
        let Some(n) = network.interfaces.get_mut(route) else {
            return -19;
        };
        let handle = n.sockets.add(tcp_socket());
        if n.iface.ipv4_addr().is_none() {
            self.pending[fd] = Some((ip, port, crate::timer::ticks() + 1500));
        } else if n.connect_tcp(handle, IpAddress::Ipv4(ip), port).is_err() {
            n.sockets.remove(handle);
            return -22;
        }
        self.handles[fd] = Some((n.id, handle));
        fd as i64
    }

    pub(crate) fn poll(&mut self) {
        super::poll();
        if self.pending.iter().all(Option::is_none) {
            return;
        }
        let mut network = NETWORK.lock();
        for (fd, pending) in self.pending.iter_mut().enumerate() {
            let Some((ip, port, until)) = *pending else {
                continue;
            };
            let Some((index, mut handle)) = self.handles[fd] else {
                continue;
            };
            if crate::timer::ticks() >= until {
                *pending = None;
                continue;
            }
            let active = network.route(ip);
            if network.interfaces[active].ip() == [0; 4] {
                continue;
            }
            // Until SYN, a pending socket has no local endpoint. Move it
            // once if DHCP completed on a different NIC; then pin it.
            if index != active {
                network.interfaces[index].sockets.remove(handle);
                handle = network.interfaces[active].sockets.add(tcp_socket());
                self.handles[fd] = Some((active, handle));
            }
            *pending = None;
            let _ = network.interfaces[active].connect_tcp(handle, IpAddress::Ipv4(ip), port);
        }
    }

    fn pending(&self, fd: u64) -> bool {
        self.pending.get(fd as usize).is_some_and(Option::is_some)
    }

    fn with_socket(&self, fd: u64, op: impl FnOnce(&mut tcp::Socket) -> i64) -> i64 {
        let Some(&Some((index, handle))) = self.handles.get(fd as usize) else {
            return -9;
        };
        if self.retiring[fd as usize].is_some() {
            return -9;
        }
        let mut network = NETWORK.lock();
        let Some(n) = network.interfaces.get_mut(index) else {
            return -19;
        };
        op(n.sockets.get_mut::<tcp::Socket>(handle))
    }

    /// Level-triggered bits: readable (including EOF), writable, terminal error.
    pub(crate) fn ready(&self, fd: u64) -> i64 {
        let flags = self.socket_events(fd);
        if flags < 0 {
            flags
        } else {
            flags & 7
        }
    }

    fn socket_events(&self, fd: u64) -> i64 {
        if self.pending(fd) {
            return 0;
        }
        self.with_socket(fd, |s| match s.state() {
            tcp::State::SynSent => 0,
            tcp::State::Closed => 4,
            state => {
                let fin = matches!(
                    state,
                    tcp::State::CloseWait
                        | tcp::State::LastAck
                        | tcp::State::TimeWait
                        | tcp::State::Closing
                );
                i64::from(s.can_recv() || !s.may_recv())
                    | (i64::from(s.can_send()) << 1)
                    | (i64::from(fin) << 3)
            }
        })
    }

    /// Gather level events for the eight descriptors. Read interest occupies
    /// bits 0..7, write 8..15; errors and received FINs occupy the next two bytes.
    pub(crate) fn events(&self, interests: u16) -> i64 {
        let mut events = 0;
        for fd in 0..8 {
            let bit = 1u16 << fd;
            let mask = interests & (bit | (bit << 8));
            if mask == 0 {
                continue;
            }
            let ready = self.socket_events(fd);
            if ready < 0 {
                return ready;
            }
            if ready & 1 != 0 {
                events |= i64::from(mask & bit);
            }
            if ready & 2 != 0 {
                events |= i64::from(mask & (bit << 8));
            }
            if ready & 4 != 0 {
                events |= i64::from(bit) << 16;
            }
            if ready & 8 != 0 {
                events |= i64::from(mask & bit) << 24;
            }
        }
        events
    }

    /// Receive available bytes or report would-block, reset, or EOF.
    pub(crate) fn recv(&self, fd: u64, bytes: &mut [u8], peek: bool) -> i64 {
        if self.pending(fd) {
            return -11;
        }
        self.with_socket(fd, |s| match s.state() {
            tcp::State::SynSent => -11,
            tcp::State::Closed => -104,
            _ if peek && s.can_recv() => s.peek_slice(bytes).map_or(-104, |n| n as i64),
            _ => recv_from(s, bytes),
        })
    }

    /// Queue bytes on an established connection without blocking the kernel.
    pub(crate) fn send(&self, fd: u64, bytes: &[u8]) -> i64 {
        if self.pending(fd) {
            return -11;
        }
        self.with_socket(fd, |s| match s.state() {
            tcp::State::SynSent => -11,
            tcp::State::Closed => -104,
            _ => send_to(s, bytes),
        })
    }

    /// Cancel this connection and release its socket buffers and descriptor.
    pub(crate) fn close(&mut self, fd: u64) -> i64 {
        if self.retiring.get(fd as usize).is_some_and(Option::is_some) {
            return -9;
        }
        let Some((index, handle)) = self.handles.get_mut(fd as usize).and_then(Option::take) else {
            return -9;
        };
        self.pending[fd as usize] = None;
        if let Some(n) = NETWORK.lock().interfaces.get_mut(index) {
            n.sockets.get_mut::<tcp::Socket>(handle).abort();
            if n.carrier {
                n.iface
                    .poll_egress(super::timestamp(), &mut n.nic, &mut n.sockets);
            }
            n.sockets.remove(handle);
        }
        0
    }

    pub(crate) fn control(&self, fd: u64, op: u64, arg: u64) -> i64 {
        if self.pending(fd) && op == 7 {
            return -107;
        }
        self.with_socket(fd, |s| match op {
            0 => s.local_endpoint().map_or(-107, |endpoint| {
                let IpAddress::Ipv4(ip) = endpoint.addr else {
                    return -97;
                };
                (i64::from(u32::from_be_bytes(ip.octets())) << 16) | i64::from(endpoint.port)
            }),
            1 => i64::from(!s.nagle_enabled()),
            2 if arg <= 1 => {
                s.set_nagle_enabled(arg == 0);
                0
            }
            3 => i64::from(s.hop_limit().unwrap_or(64)),
            4 if (1..=255).contains(&arg) => {
                s.set_hop_limit(Some(arg as u8));
                0
            }
            5 => i64::from(s.keep_alive().is_some()),
            6 if arg <= 1 => {
                s.set_keep_alive((arg != 0).then(|| smoltcp::time::Duration::from_secs(60)));
                0
            }
            7 => {
                s.close();
                0
            }
            8 if s.state() == tcp::State::SynSent || s.state() == tcp::State::Closed => -107,
            8 => 0,
            _ => -22,
        })
    }

    pub(crate) fn graceful_close(&mut self, fd: u64) -> i64 {
        if self.pending(fd) {
            return self.close(fd);
        }
        let result = self.control(fd, 7, 0);
        if result == 0 {
            self.retiring[fd as usize] = Some(crate::timer::ticks() + 3000);
        }
        result
    }

    fn reap(&mut self) {
        let mut network = NETWORK.lock();
        for (i, deadline) in self.retiring.iter_mut().enumerate() {
            let Some(until) = *deadline else { continue };
            let (index, handle) = self.handles[i].unwrap();
            let n = &mut network.interfaces[index];
            if !n.sockets.get::<tcp::Socket>(handle).is_open() || crate::timer::ticks() >= until {
                n.sockets.remove(handle);
                self.handles[i] = None;
                *deadline = None;
            }
        }
    }
}

impl Drop for Streams {
    fn drop(&mut self) {
        for id in 0..self.queries.len() {
            if self.queries[id].is_some() {
                self.query(id as u64, true);
            }
        }
        for fd in 0..self.handles.len() {
            self.retiring[fd] = None;
            if self.handles[fd].is_some() {
                self.close(fd as u64);
            }
        }
    }
}
