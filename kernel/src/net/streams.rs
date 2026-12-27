//! Bounded, process-owned outbound IPv4 streams. All calls run on the kernel
//! page table; the app only sees descriptor numbers and byte copies.
use super::{recv_from, send_to, tcp, try_tcp_socket, Answer, Client, IpAddress,
            Ipv4Address, Manager, Network, Query, SocketHandle, NETWORK};
use alloc::vec::Vec;
use crate::process::{limits, vacant};

struct Connection {
    index: usize,
    handle: SocketHandle,
    // Mio needs a registrable descriptor even if DHCP is still negotiating.
    pending: Option<(Ipv4Address, u16, u64)>,
    // A graceful close retires the descriptor immediately, but the stack
    // must keep its transmit buffer until queued data and FIN are sent.
    retiring: Option<u64>,
}

/// One captured descriptor interest. Only the broker changes `occurred`.
pub(crate) struct Watch {
    pub(crate) fd: u32,
    pub(crate) interests: u16,
    pub(crate) occurred: u16,
}

/// Process-local tables start empty and grow independently of one another.
pub(crate) struct Streams {
    handles: Vec<Option<Connection>>,
    queries: Vec<Option<(usize, Query, u64)>>,
    socket_limit: usize,
    query_limit: usize,
}

impl Default for Streams {
    fn default() -> Self {
        let policy = limits();
        Self { handles: Vec::new(), queries: Vec::new(),
               socket_limit: policy.sockets, query_limit: policy.queries }
    }
}

impl Network {
    // Count application TCP handles only. Other network tools can still
    // operate when every user connection is occupied.
    fn accepts_stream(&self) -> bool {
        let tcp = self.sockets.iter().filter(|(_, s)| matches!(s, smoltcp::socket::Socket::Tcp(_))).count();
        tcp < self.stream_capacity + 1 + self.echo.len()
    }
}

impl Streams {
    /// Begin an independent DNS A query using the DHCP-supplied resolver.
    pub(crate) fn resolve(&mut self, host: &str) -> i64 {
        let slot = match vacant(&mut self.queries, self.query_limit) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let mut network = NETWORK.lock();
        let Some(n) = network.as_mut() else {
            return -19;
        };
        if n.iface.ipv4_addr().is_none() {
            return -11;
        }
        match n.dns.begin(&mut n.sockets, &mut n.iface, Client::Application, host) {
            Ok(handle) => {
                self.queries[slot] = Some((n.id, handle, crate::timer::ticks() + 1000));
                slot as i64
            }
            Err(smoltcp::socket::dns::StartQueryError::NoFreeSlot) => -23,
            Err(_) => -22,
        }
    }

    /// Poll or cancel an owned query. A terminal result releases its slot.
    pub(crate) fn query(&mut self, id: u64, cancel: bool) -> i64 {
        let Some(slot) = self.queries.get_mut(id as usize) else {
            return -9;
        };
        let Some((index, handle, until)) = *slot else {
            return -9;
        };
        let mut network = NETWORK.lock();
        let Some(n) = network.interfaces.get_mut(index) else {
            *slot = None;
            return -19;
        };
        let expired = !n.carrier || crate::timer::ticks() >= until;
        let result = match n.dns.poll(&mut n.sockets, handle, cancel || expired) {
            Answer::Address(ip) => u32::from_be_bytes(ip.octets()) as i64,
            Answer::Pending => return -11,
            Answer::Failed | Answer::Stale => if cancel { 0 } else { -2 },
        };
        *slot = None;
        result
    }

    /// Begin a nonblocking connection, retaining its destination until DHCP
    /// supplies a source address if the application started early in boot.
    pub(crate) fn connect(&mut self, ip: [u8; 4], port: u16) -> i64 {
        self.reap();
        let fd = match vacant(&mut self.handles, self.socket_limit) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let Some(socket) = try_tcp_socket() else { return -12 };
        let mut network = NETWORK.lock();
        let ip = Ipv4Address::from(ip);
        let route = network.route(ip);
        let Some(n) = network.interfaces.get_mut(route) else {
            return -19;
        };
        if !n.accepts_stream() { return -23; }
        let handle = n.sockets.add(socket);
        let pending = if n.iface.ipv4_addr().is_none() {
            Some((ip, port, crate::timer::ticks() + 1500))
        } else if n.connect_tcp(handle, IpAddress::Ipv4(ip), port).is_err() {
            n.sockets.remove(handle);
            return -22;
        } else { None };
        self.handles[fd] = Some(Connection { index: n.id, handle, pending, retiring: None });
        fd as i64
    }

    pub(crate) fn poll(&mut self) {
        super::poll();
        self.reap();
        if self.handles.iter().flatten().all(|c| c.pending.is_none()) {
            return;
        }
        let mut network = NETWORK.lock();
        for c in self.handles.iter_mut().flatten() {
            let Some((ip, port, until)) = c.pending else { continue };
            if crate::timer::ticks() >= until {
                c.pending = None;
                continue;
            }
            let active = network.route(ip);
            if network.interfaces[active].ip() == [0; 4] {
                continue;
            }
            // Until SYN, a pending socket has no local endpoint. Move it
            // once if DHCP completed on a different NIC; then pin it.
            if c.index != active {
                if !network.interfaces[active].accepts_stream() { continue; }
                // Move the existing closed socket with its buffers and
                // per-descriptor options, before the first SYN is sent.
                let smoltcp::socket::Socket::Tcp(socket) =
                    network.interfaces[c.index].sockets.remove(c.handle) else { unreachable!() };
                c.handle = network.interfaces[active].sockets.add(socket);
                c.index = active;
            }
            c.pending = None;
            let _ = network.interfaces[active].connect_tcp(c.handle, IpAddress::Ipv4(ip), port);
        }
    }

    fn pending(&self, fd: u64) -> bool {
        self.handles.get(fd as usize).and_then(Option::as_ref).is_some_and(|c| c.pending.is_some())
    }

    fn connection(&self, fd: u64) -> Option<&Connection> {
        self.handles.get(fd as usize)?.as_ref().filter(|c| c.retiring.is_none())
    }

    fn with_socket(&self, fd: u64, op: impl FnOnce(&mut tcp::Socket) -> i64) -> i64 {
        let Some(c) = self.connection(fd) else { return -9 };
        let mut network = NETWORK.lock();
        let Some(n) = network.interfaces.get_mut(c.index) else {
            return -19;
        };
        op(n.sockets.get_mut::<tcp::Socket>(c.handle))
    }

    /// Level-triggered bits: readable (including EOF), writable, terminal error.
    pub(crate) fn ready(&self, fd: u64) -> i64 {
        let flags = self.socket_events(&NETWORK.lock(), fd);
        if flags < 0 {
            flags
        } else {
            flags & 7
        }
    }

    fn socket_events(&self, network: &Manager, fd: u64) -> i64 {
        let Some(c) = self.connection(fd) else { return -9 };
        if c.pending.is_some() { return 0; }
        let Some(n) = network.interfaces.get(c.index) else { return -19 };
        let s = n.sockets.get::<tcp::Socket>(c.handle);
        match s.state() {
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
        }
    }

    /// Sample the complete interest list under one network lock. Never
    /// retain the lock while the broker resolves or copies user memory.
    pub(crate) fn sample(&self, watches: &mut [Watch]) -> i64 {
        let network = NETWORK.lock();
        let mut count = 0;
        for w in watches {
            let flags = self.socket_events(&network, w.fd.into());
            if flags < 0 { return flags; }
            w.occurred = flags as u16 & (w.interests | 4 | 8);
            count += i64::from(w.occurred != 0);
        }
        count
    }

    /// Gather legacy level events for the first eight descriptors. Read interest occupies
    /// bits 0..7, write 8..15; errors and received FINs occupy the next two bytes.
    pub(crate) fn events(&self, interests: u16) -> i64 {
        let mut events = 0;
        let network = NETWORK.lock();
        for fd in 0..8 {
            let bit = 1u16 << fd;
            let mask = interests & (bit | (bit << 8));
            if mask == 0 {
                continue;
            }
            let ready = self.socket_events(&network, fd);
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
        let Some(slot) = self.handles.get_mut(fd as usize) else { return -9 };
        if slot.as_ref().is_some_and(|c| c.retiring.is_some()) { return -9; }
        let Some(Connection { index, handle, .. }) = slot.take() else { return -9 };
        if let Some(n) = NETWORK.lock().interfaces.get_mut(index) {
            n.sockets.get_mut::<tcp::Socket>(handle).abort();
            if n.carrier {
                n.iface
                    .poll_egress(super::timestamp(), &mut n.nic, &mut n.sockets);
                n.nic.flush();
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
            self.handles[fd as usize].as_mut().unwrap().retiring = Some(crate::timer::ticks() + 3000);
        }
        result
    }

    fn reap(&mut self) {
        if self.handles.iter().flatten().all(|c| c.retiring.is_none()) { return; }
        let mut network = NETWORK.lock();
        for entry in &mut self.handles {
            let Some(c) = entry.as_ref() else { continue };
            let Some(until) = c.retiring else { continue };
            let n = &mut network.interfaces[c.index];
            if !n.sockets.get::<tcp::Socket>(c.handle).is_open() || crate::timer::ticks() >= until {
                n.sockets.remove(c.handle);
                *entry = None;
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
            if let Some(c) = self.handles[fd].as_mut() {
                c.retiring = None;
                self.close(fd as u64);
            }
        }
    }
}
