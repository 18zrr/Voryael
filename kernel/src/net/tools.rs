//! Network controls for the local console and Settings. No driver handles
//! or radio credentials cross the process boundary.
use super::*;
use alloc::string::String;
use core::fmt::Write;
use smoltcp::{
    socket::icmp,
    wire::{Icmpv4Packet, Icmpv4Repr, Ipv4Cidr},
};
type Result<T> = core::result::Result<T, &'static str>;

pub fn interfaces() -> String {
    let m = NETWORK.lock();
    let mut out = String::new();
    for n in &m.interfaces {
        let _ = writeln!(
            out,
            "{}{} {} {:02x?} {} priority={} {} leases={} {}s",
            if n.id == m.active { "*" } else { " " },
            n.id,
            n.nic.device.driver(),
            n.nic.device.mac(),
            if !n.enabled {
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
    }
    if out.is_empty() {
        out.push_str("No interfaces registered\n")
    }
    out
}

pub fn configure(args: &str) -> Result<()> {
    #[cfg(feature = "installed-system")]
    if !crate::setup::session_owner() {
        return Err("Only the owner can change interface policy");
    }
    let parts: Vec<_> = args.split_ascii_whitespace().collect();
    let mut m = NETWORK.lock();
    let id = match parts.get(1) {
        None => m.active,
        Some(s) => s.parse().map_err(|_| "Expected interface number")?,
    };
    let n = m.interfaces.get_mut(id).ok_or("Interface not found")?;
    match parts.as_slice() {
        ["up"] | ["up", _] => n.enabled = true,
        ["down"] | ["down", _] => n.enabled = false,
        ["priority", _, p] => n.priority = p.parse().map_err(|_| "Priority must be 0..255")?,
        ["dhcp"] | ["dhcp", _] => {
            n.enabled = true;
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
            if let Some(h) = n.dhcp.take() {
                n.sockets.remove(h);
            }
            n.enabled = true;
            n.fixed = Some((cidr, gw, resolver));
            n.reset();
        }
        _ => return Err("net up|down|dhcp ID / priority ID N / static ID IP/PREFIX GW DNS"),
    }
    drop(m);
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
    let (generation, query) = {
        let mut m = NETWORK.lock();
        let n = &mut m.interfaces[id];
        if n.primary_dns.is_none() {
            return Err("No DNS server");
        }
        let query = n
            .sockets
            .get_mut::<dns::Socket>(n.dns)
            .start_query(n.iface.context(), host, DnsQueryType::A)
            .map_err(|_| "Invalid name or DNS busy")?;
        (n.dns_generation, query)
    };
    let start = timer::ticks();
    loop {
        progress();
        let mut m = NETWORK.lock();
        let n = &mut m.interfaces[id];
        if n.dns_generation != generation {
            return Err("Network changed during lookup");
        }
        let socket = n.sockets.get_mut::<dns::Socket>(n.dns);
        match socket.get_query_result(query) {
            Ok(ips) => {
                return ips
                    .into_iter()
                    .find_map(|ip| {
                        if let IpAddress::Ipv4(v) = ip {
                            Some(v)
                        } else {
                            None
                        }
                    })
                    .ok_or("No A record")
            }
            Err(dns::GetQueryResultError::Pending) if n.carrier && timer::ticks() - start < 800 => {
            }
            Err(dns::GetQueryResultError::Pending) => {
                socket.cancel_query(query);
                return Err("DNS timeout");
            }
            Err(_) => return Err("DNS lookup failed"),
        }
    }
}
fn ping(id: usize, ip: Ipv4Address) -> Result<String> {
    let start = timer::ticks();
    let ident = (start as u16) | 1;
    let data = start.to_le_bytes();
    let buffer = || icmp::PacketBuffer::new(vec![icmp::PacketMetadata::EMPTY; 2], vec![0; 1536]);
    let mut s = icmp::Socket::new(buffer(), buffer());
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
                break Ok(format!("Reply from {ip}: {} ms (10 ms ticks)",elapsed*10))
            }
        }
    };
    NETWORK.lock().interfaces[id].sockets.remove(h);
    answer
}
fn trace(id: usize, ip: Ipv4Address) -> Result<String> {
    let mut out = String::new();
    for ttl in 1..=16u8 {
        let src = 45000 + ttl as u16;
        let dst = 33434 + ttl as u16;
        let buf = || udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY], vec![0; 64]);
        let mut send = udp::Socket::new(buf(), buf());
        send.bind(src).map_err(|_| "UDP bind failed")?;
        send.set_hop_limit(Some(ttl));
        send.send_slice(&[ttl], (ip, dst))
            .map_err(|_| "Invalid destination")?;
        let buffer = || icmp::PacketBuffer::new(vec![icmp::PacketMetadata::EMPTY], vec![0; 1536]);
        let mut recv = icmp::Socket::new(buffer(), buffer());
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
        return Ok(interfaces());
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
        return Ok(format!("{}\n{}", wifi::status(), wifi::results()));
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
        crate::wm::navigate(&format!("{cmd}://{arg}"));
        return Ok("Opened in Browser".into());
    }
    let id = active()?;
    let ip = lookup(id, arg)?;
    let id = NETWORK.lock().route(ip);
    match cmd {
        "ping" => ping(id, ip),
        "traceroute" => trace(id, ip),
        "nslookup" => Ok(format!("{arg} A {ip}")),
        _ => Err("Command unavailable"),
    }
}
