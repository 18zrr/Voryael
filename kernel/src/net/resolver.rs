//! One smoltcp resolver per interface. Keep its storage across DHCP resets.
//! A smoltcp handle is a reusable array index, so only this owner may use
//! it. Callers hold generation-checked tickets instead.
use alloc::vec::Vec;
use smoltcp::{
    iface::{Interface, SocketHandle, SocketSet},
    socket::dns,
    wire::{DnsQueryType, IpAddress, Ipv4Address},
};

/// Two independent kernel clients need to make progress at the application
/// limit: the legacy stream and a console lookup.
const RESERVED: usize = 2;

pub(super) enum Client {
    Legacy,
    Console,
    #[cfg(any(test, feature = "native-run"))]
    Application,
}

#[derive(Clone, Copy)]
pub(super) struct Query {
    slot: usize,
    sequence: u64,
}

pub(super) enum Answer {
    Address(Ipv4Address),
    Pending,
    Failed,
    Stale,
}

pub(super) struct Resolver {
    socket: SocketHandle,
    owners: Vec<Option<(u64, dns::QueryHandle)>>,
    next: u64,
}

impl Resolver {
    /// smoltcp grows owned query vectors with an infallible push. Admit
    /// only as many requests as both tables can hold without growing.
    pub(super) fn new(sockets: &mut SocketSet<'static>, mut limit: usize) -> Self {
        let mut queries = Vec::new();
        let mut owners = Vec::new();
        loop {
            let count = limit + RESERVED;
            if queries.try_reserve_exact(count).is_ok() && owners.try_reserve_exact(count).is_ok() {
                owners.resize(count, None);
                break;
            }
            if limit == 0 { break; }
            limit /= 2;
        }
        let socket = sockets.add(dns::Socket::new(&[], queries));
        Self { socket, owners, next: 0 }
    }

    pub(super) fn update(&self, sockets: &mut SocketSet<'_>, servers: &[IpAddress]) {
        sockets.get_mut::<dns::Socket>(self.socket).update_servers(servers);
    }

    pub(super) fn capacity(&self) -> usize {
        self.owners.len().saturating_sub(RESERVED)
    }

    pub(super) fn reset(&mut self, sockets: &mut SocketSet<'_>) {
        let socket = sockets.get_mut::<dns::Socket>(self.socket);
        for owner in &mut self.owners {
            if let Some((_, handle)) = owner.take() {
                socket.cancel_query(handle);
            }
        }
        socket.update_servers(&[]);
    }

    pub(super) fn begin(&mut self, sockets: &mut SocketSet<'_>, iface: &mut Interface,
                        client: Client, host: &str) -> Result<Query, dns::StartQueryError> {
        use dns::StartQueryError::NoFreeSlot;
        let slot = match client {
            Client::Legacy => 0,
            Client::Console => 1,
            #[cfg(any(test, feature = "native-run"))]
            Client::Application => self.owners.iter().enumerate().skip(RESERVED)
                .find_map(|(i, o)| o.is_none().then_some(i)).ok_or(NoFreeSlot)?,
        };
        let owner = self.owners.get_mut(slot).filter(|o| o.is_none()).ok_or(NoFreeSlot)?;
        let sequence = self.next.checked_add(1).ok_or(NoFreeSlot)?;
        let handle = sockets.get_mut::<dns::Socket>(self.socket)
            .start_query(iface.context(), host, DnsQueryType::A)?;
        self.next = sequence;
        *owner = Some((sequence, handle));
        Ok(Query { slot, sequence })
    }

    /// Terminal results and cancellation consume the underlying handle.
    /// Never ask smoltcp for a previous occupant of a reused slot.
    pub(super) fn poll(&mut self, sockets: &mut SocketSet<'_>, query: Query, cancel: bool) -> Answer {
        let owner = &mut self.owners[query.slot];
        let Some((sequence, handle)) = *owner else { return Answer::Stale };
        if query.sequence != sequence { return Answer::Stale; }
        let socket = sockets.get_mut::<dns::Socket>(self.socket);
        let answer = if cancel {
            socket.cancel_query(handle);
            Answer::Failed
        } else {
            match socket.get_query_result(handle) {
                Ok(ips) => ips.iter().find_map(|ip| match ip {
                    IpAddress::Ipv4(v4) => Some(Answer::Address(*v4)),
                    _ => None,
                }).unwrap_or(Answer::Failed),
                Err(dns::GetQueryResultError::Pending) => return Answer::Pending,
                Err(dns::GetQueryResultError::Failed) => Answer::Failed,
            }
        };
        *owner = None;
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smoltcp::{iface::Config, phy::{Loopback, Medium}, time::Instant, wire::EthernetAddress};

    #[test]
    fn query_storage_survives_reset_and_ignores_stale_tickets() {
        let mut dev = Loopback::new(Medium::Ethernet);
        let config = Config::new(EthernetAddress([2, 0, 0, 0, 0, 1]).into());
        let mut iface = Interface::new(config, &mut dev, Instant::ZERO);
        let mut sockets = SocketSet::new(Vec::new());
        let mut resolver = Resolver::new(&mut sockets, 128);
        assert_eq!(resolver.capacity(), 128);
        let begin = |d: &mut Resolver, set: &mut SocketSet<'_>, i: &mut Interface, client| {
            d.begin(set, i, client, "test.invalid")
        };
        let mut previous = None;
        for _ in 0..64 {
            resolver.update(&mut sockets, &[Ipv4Address::new(192, 0, 2, 1).into()]);
            let first = begin(&mut resolver, &mut sockets, &mut iface, Client::Application).unwrap();
            if let Some(old) = previous {
                assert!(matches!(resolver.poll(&mut sockets, old, true), Answer::Stale));
                assert!(matches!(resolver.poll(&mut sockets, first, false), Answer::Pending));
            }
            for _ in 1..128 {
                begin(&mut resolver, &mut sockets, &mut iface, Client::Application).unwrap();
            }
            assert!(matches!(begin(&mut resolver, &mut sockets, &mut iface, Client::Application),
                             Err(dns::StartQueryError::NoFreeSlot)));
            let legacy = begin(&mut resolver, &mut sockets, &mut iface, Client::Legacy).unwrap();
            begin(&mut resolver, &mut sockets, &mut iface, Client::Console).unwrap();
            assert!(matches!(resolver.poll(&mut sockets, legacy, true), Answer::Failed));
            assert!(matches!(resolver.poll(&mut sockets, legacy, true), Answer::Stale));
            previous = Some(first);
            resolver.reset(&mut sockets);
        }
        resolver.next = u64::MAX;
        assert!(begin(&mut resolver, &mut sockets, &mut iface, Client::Legacy).is_err());
    }
}
