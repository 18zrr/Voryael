//! Network controls for the local console and Settings. No driver handles
//! or radio credentials cross the process boundary.
use super::*;
use alloc::string::String;
use crate::allocator::try_format;
use core::fmt::Write;
use smoltcp::{
    socket::icmp,
    wire::{Icmpv4Packet, Icmpv4Repr, Ipv4Cidr},
};
type Result<T> = core::result::Result<T, &'static str>;

const OOM: &str = "Insufficient network memory";

pub fn interfaces() -> Result<String> {
    let m = NETWORK.lock();
    let mut out = String::new();
    // Bounded link-local and IPv4 addresses, names of built-in drivers,
    // counters and socket limits fit in 768 bytes per interface.
    out.try_reserve_exact(m.interfaces.len().max(1) * 768).map_err(|_| OOM)?;
    for n in &m.interfaces {
        let _ = writeln!(
            out,
            "{}{} {} {:02x?} {} priority={} {} leases={} {}s",
            if n.id == m.active { "*" } else { " " },
            n.id,
            n.nic.driver,
            n.nic.mac,
            if n.nic.quarantine.is_some() {
                "quarantined"
            } else if n.nic.removed {
                "removed"
            } else if !n.enabled {
                "disabled"
            } else if n.carrier {
                "up"
            } else {
                "down"
            },
            n.priority,
            if n.fixed.is_some() { "static" } else { "dhcp" },
            n.leases,
            (timer::ticks() - n.since) / 100
        );
        for addr in n.iface.ip_addrs() {
            let _ = write!(out, " {addr}");
        }
        let _ = writeln!(
            out,
            " gateway={} dns={} rx={} tx={} tx-drops={}",
            Ipv4Address::from(n.gateway),
            Ipv4Address::from(n.primary_dns.unwrap_or_default()),
            n.nic.rx,
            n.nic.tx,
            n.nic.drops
        );
        if let Some((rx, tx)) = n.nic.device.as_ref().and_then(|d| d.notifications()) {
            let _ = writeln!(out, " queue notifications rx={rx} tx={tx}");
        }
        let bytes = (n.stream_capacity + SYSTEM_SOCKETS) * size_of::<smoltcp::iface::SocketStorage>();
        let _ = writeln!(out, " application limits tcp={} dns={} socket metadata={} bytes",
                         n.stream_capacity, n.dns.capacity(), bytes);
        if !n.echo.is_empty() {
            let _ = writeln!(out, " diagnostic echo active");
        }
    }
    if out.is_empty() {
        out.push_str("No interfaces registered\n")
    }
    Ok(out)
}

pub fn configure(args: &str) -> Result<()> {
    #[cfg(feature = "installed-system")]
    if !crate::setup::session_owner() {
        return Err("Only the owner can change interface policy");
    }
    let mut fields = [""; 5];
    let mut len = 0;
    for part in args.split_ascii_whitespace() {
        *fields.get_mut(len).ok_or("Too many network arguments")? = part;
        len += 1;
    }
    let parts = &fields[..len];
    let id = match parts.get(1) {
        None => NETWORK.lock().active,
        Some(s) => s.parse().map_err(|_| "Expected interface number")?,
    };
    match parts {
        ["rescan"] => ethernet::rescan()?,
        ["up"] | ["up", _] => ethernet::set(id, true)?,
        ["down"] | ["down", _] => ethernet::set(id, false)?,
        ["priority", _, p] => {
            let priority = p.parse().map_err(|_| "Priority must be 0..255")?;
            NETWORK.lock().interfaces.get_mut(id).ok_or("Interface not found")?.priority = priority;
        }
        ["dhcp"] | ["dhcp", _] => {
            ethernet::set(id, true)?;
            let mut m = NETWORK.lock();
            let n = &mut m.interfaces[id];
            n.fixed = None;
            if n.dhcp.is_none() {
                n.dhcp = Some(n.sockets.add(dhcpv4::Socket::new()));
            }
            n.reset();
        }
        ["static", _, addr, gateway, dns] => {
            let cidr = addr
                .parse::<Ipv4Cidr>()
                .map_err(|_| "Expected IPv4/prefix")?;
            let gw = gateway
                .parse::<Ipv4Address>()
                .map_err(|_| "Invalid gateway")?;
            let resolver = dns.parse::<Ipv4Address>().map_err(|_| "Invalid resolver")?;
            let valid = |a: Ipv4Address| {
                !a.is_unspecified() && !a.is_multicast() && !a.is_broadcast() && !a.is_loopback()
            };
            let usable = |a| {
                valid(a)
                    && cidr.contains_addr(&a)
                    && (cidr.prefix_len() >= 31
                        || (cidr.network().address() != a && cidr.broadcast() != Some(a)))
            };
            if cidr.prefix_len() == 0
                || !usable(cidr.address())
                || (!gw.is_unspecified() && (!usable(gw) || gw == cidr.address()))
                || (!resolver.is_unspecified() && !valid(resolver))
            {
                return Err("Invalid address or off-link gateway");
            }
            ethernet::set(id, true)?;
            let mut m = NETWORK.lock();
            let n = &mut m.interfaces[id];
            if let Some(h) = n.dhcp.take() {
                n.sockets.remove(h);
            }
            n.fixed = Some((cidr, gw, resolver));
            n.reset();
        }
        _ => return Err("net rescan / up|down|dhcp ID / priority ID N / static ID IP/PREFIX GW DNS"),
    }
    poll();
    Ok(())
}

fn active() -> Result<usize> {
    NETWORK
        .lock()
        .as_ref()
        .filter(|n| n.ip() != [0; 4])
        .map(|n| n.id)
        .ok_or("No IPv4 configuration")
}
fn progress() {
    poll();
    crate::task::yield_now();
}
fn lookup(id: usize, host: &str) -> Result<Ipv4Address> {
    if let Ok(ip) = host.parse() {
        return Ok(ip);
    }
    let query = {
        let mut m = NETWORK.lock();
        let n = &mut m.interfaces[id];
        if n.primary_dns.is_none() {
            return Err("No DNS server");
        }
        n.dns.begin(&mut n.sockets, &mut n.iface, Client::Console, host)
            .map_err(|_| "Invalid name or DNS busy")?
    };
    let start = timer::ticks();
    loop {
        progress();
        let mut m = NETWORK.lock();
        let n = &mut m.interfaces[id];
        let timeout = !n.carrier || timer::ticks() - start >= 800;
        match n.dns.poll(&mut n.sockets, query, timeout) {
            Answer::Address(ip) => return Ok(ip),
            Answer::Pending => {}
            Answer::Stale => return Err("Network changed during lookup"),
            Answer::Failed if timeout => return Err("DNS timeout"),
            Answer::Failed => return Err("DNS lookup failed"),
        }
    }
}
fn icmp_buffer(n: usize) -> Result<icmp::PacketBuffer<'static>> {
    Ok(icmp::PacketBuffer::new(buffer_storage(n, icmp::PacketMetadata::EMPTY).ok_or(OOM)?,
                               buffer_storage(1536, 0).ok_or(OOM)?))
}
fn ping(id: usize, ip: Ipv4Address) -> Result<String> {
    let start = timer::ticks();
    let ident = (start as u16) | 1;
    let data = start.to_le_bytes();
    let mut s = icmp::Socket::new(icmp_buffer(2)?, icmp_buffer(2)?);
    let mut reply = String::new();
    reply.try_reserve_exact(80).map_err(|_| OOM)?;
    s.bind(icmp::Endpoint::Ident(ident))
        .map_err(|_| "ICMP bind failed")?;
    let repr = Icmpv4Repr::EchoRequest {
        ident,
        seq_no: 1,
        data: &data,
    };
    let mut packet = Icmpv4Packet::new_unchecked(
        s.send(repr.buffer_len(), ip.into())
            .map_err(|_| "Invalid destination")?,
    );
    repr.emit(&mut packet, &Default::default());
    let h = NETWORK.lock().interfaces[id].sockets.add(s);
    let answer = loop {
        progress();
        let mut m = NETWORK.lock();
        let n = &mut m.interfaces[id];
        let elapsed = timer::ticks() - start;
        if !n.carrier || elapsed >= 300 {
            break Err("ICMP timeout");
        }
        if let Ok((bytes, from)) = n.sockets.get_mut::<icmp::Socket>(h).recv() {
            if from==IpAddress::Ipv4(ip) && Icmpv4Packet::new_checked(bytes).is_ok_and(|pkt|
                matches!(Icmpv4Repr::parse(&pkt,&Default::default()),Ok(Icmpv4Repr::EchoReply{ident:i,seq_no:1,data:b}) if i==ident && b==data)){
                let _ = write!(reply, "Reply from {ip}: {} ms (10 ms ticks)", elapsed * 10);
                break Ok(reply)
            }
        }
    };
    NETWORK.lock().interfaces[id].sockets.remove(h);
    answer
}
fn trace(id: usize, ip: Ipv4Address) -> Result<String> {
    let mut out = String::new();
    out.try_reserve_exact(16 * 80).map_err(|_| OOM)?;
    for ttl in 1..=16u8 {
        let src = 45000 + ttl as u16;
        let dst = 33434 + ttl as u16;
        let buf = || Some(udp::PacketBuffer::new(buffer_storage(1, udp::PacketMetadata::EMPTY)?,
                                                 buffer_storage(64, 0)?));
        let mut send = udp::Socket::new(buf().ok_or(OOM)?, buf().ok_or(OOM)?);
        send.bind(src).map_err(|_| "UDP bind failed")?;
        send.set_hop_limit(Some(ttl));
        send.send_slice(&[ttl], (ip, dst))
            .map_err(|_| "Invalid destination")?;
        let mut recv = icmp::Socket::new(icmp_buffer(1)?, icmp_buffer(1)?);
        recv.bind(icmp::Endpoint::Udp(src.into()))
            .map_err(|_| "ICMP bind failed")?;
        let (tx, rx) = {
            let mut m = NETWORK.lock();
            let sockets = &mut m.interfaces[id].sockets;
            (sockets.add(send), sockets.add(recv))
        };
        let start = timer::ticks();
        let reply = loop {
            progress();
            let mut m = NETWORK.lock();
            let n = &mut m.interfaces[id];
            if !n.carrier || timer::ticks() - start >= 75 {
                break None;
            }
            if let Ok((packet, addr)) = n.sockets.get_mut::<icmp::Socket>(rx).recv() {
                if let Ok(p) = Icmpv4Packet::new_checked(packet) {
                    if let Ok(
                        Icmpv4Repr::DstUnreachable { header, data, .. }
                        | Icmpv4Repr::TimeExceeded { header, data, .. },
                    ) = Icmpv4Repr::parse(&p, &Default::default())
                    {
                        if header.dst_addr == ip && data.get(2..4) == Some(&dst.to_be_bytes()) {
                            break Some(addr);
                        }
                    }
                }
            }
        };
        let mut m = NETWORK.lock();
        let sockets = &mut m.interfaces[id].sockets;
        sockets.remove(tx);
        sockets.remove(rx);
        if let Some(addr) = reply {
            let _ = writeln!(out, "{ttl}  {addr}  {} ms", (timer::ticks() - start) * 10);
            if addr == IpAddress::Ipv4(ip) {
                break;
            }
        } else {
            let _ = writeln!(out, "{ttl}  *");
        }
    }
    Ok(out)
}

pub fn command(cmd: &str, arg: &str) -> Result<String> {
    if cmd == "net" {
        if !matches!(arg, "" | "list" | "status") {
            configure(arg)?;
        }
        return interfaces();
    }
    if cmd == "wifi" {
        use crate::wifi;
        match arg {
            "on" => wifi::radio(true)?,
            "off" => wifi::radio(false)?,
            "scan" => wifi::scan()?,
            "disconnect" => wifi::disconnect(),
            "power on" => wifi::power(true)?,
            "power off" => wifi::power(false)?,
            #[cfg(feature = "installed-system")]
            "join" | "save" | "forget" | "saved" => crate::setup::profiles::action(arg, None)?,
            "" | "status" | "list" => {}
            _ => {
                return Err("wifi on|off|scan|list|join|save|saved|forget|disconnect|power on|off")
            }
        }
        return wifi::report(true);
    }
    #[cfg(feature = "native-run")]
    if matches!(cmd, "http" | "https") {
        if arg.is_empty()
            || arg.len() > 100
            || arg.contains("://")
            || arg.contains('@')
            || arg.contains(char::is_whitespace)
        {
            return Err("Expected host[:port][/path]");
        }
        let reply = try_format(format_args!("Opened in Browser"))?;
        crate::wm::navigate(&try_format(format_args!("{cmd}://{arg}"))?);
        return Ok(reply);
    }
    let id = active()?;
    let ip = lookup(id, arg)?;
    let id = NETWORK.lock().route(ip);
    match cmd {
        "ping" => ping(id, ip),
        "traceroute" => trace(id, ip),
        "nslookup" => try_format(format_args!("{arg} A {ip}")),
        _ => Err("Command unavailable"),
    }
}
