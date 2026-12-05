//! Readiness and cross-thread wakes on the Zenith application ABI.
use crate::{Interest, Token};
use std::io;
use std::os::zenith;
use std::sync::{Arc, Mutex, atomic::{AtomicU32, Ordering}};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub(crate) struct Event {
    token: Token,
    flags: u8,
}

pub(crate) type Events = Vec<Event>;

pub(crate) mod event {
    use super::*;
    pub(crate) fn token(e: &Event) -> Token { e.token }
    pub(crate) fn is_readable(e: &Event) -> bool { e.flags & 5 != 0 }
    pub(crate) fn is_writable(e: &Event) -> bool { e.flags & 6 != 0 }
    pub(crate) fn is_error(e: &Event) -> bool { e.flags & 4 != 0 }
    pub(crate) fn is_read_closed(e: &Event) -> bool { e.flags & 12 != 0 }
    pub(crate) fn is_write_closed(e: &Event) -> bool { is_error(e) }
    pub(crate) fn is_priority(_: &Event) -> bool { false }
    pub(crate) fn is_aio(_: &Event) -> bool { false }
    pub(crate) fn is_lio(_: &Event) -> bool { false }
    pub(crate) fn debug_details(f: &mut std::fmt::Formatter<'_>, e: &Event) -> std::fmt::Result {
        write!(f, "Zenith readiness {:#x}", e.flags)
    }
}

#[derive(Clone, Copy, Debug)]
struct Registration {
    token: Token,
    mask: u16,
    armed: u16,
}

impl Registration {
    fn new(fd: usize, token: Token, interest: Interest) -> Self {
        let bit = 1u16 << fd;
        let mut mask = 0;
        if interest.is_readable() { mask |= bit; }
        if interest.is_writable() { mask |= bit << 8; }
        Self { token, mask, armed: mask }
    }
}

#[derive(Debug, Default)]
struct State {
    sockets: [Option<Registration>; 8],
    wake: Option<Token>,
}

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    epoch: AtomicU32,
}

impl Shared {
    fn changed(&self) {
        self.epoch.fetch_add(1, Ordering::Release);
        zenith::wake(&self.epoch);
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Selector(Arc<Shared>);

impl Selector {
    #[cfg(feature = "os-poll")]
    pub(crate) fn new() -> io::Result<Self> { Ok(Self(Arc::default())) }
    pub(crate) fn try_clone(&self) -> io::Result<Self> { Ok(self.clone()) }

    pub(crate) fn select(&self, events: &mut Events, timeout: Option<Duration>) -> io::Result<()> {
        events.clear();
        if events.capacity() == 0 { return Err(io::ErrorKind::InvalidInput.into()); }
        let start = Instant::now();
        loop {
            let (mask, epoch) = {
                let mut state = self.0.state.lock().unwrap();
                if let Some(token) = state.wake.take() {
                    events.push(Event { token, flags: 1 });
                    return Ok(());
                }
                (state.sockets.iter().flatten().fold(0, |mask, s| mask | s.armed),
                 self.0.epoch.load(Ordering::Acquire))
            };
            let left = timeout.map(|d| d.saturating_sub(start.elapsed()));
            let result = zenith::wait(mask, &self.0.epoch, epoch, left);
            let mut state = self.0.state.lock().unwrap();
            // A close and reuse can change the meaning of an fd while the
            // poller sleeps. Only apply events to the registration snapshot.
            if self.0.epoch.load(Ordering::Acquire) != epoch { continue; }
            let ready = match result {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                other => other?,
            };
            for (fd, slot) in state.sockets.iter_mut().enumerate() {
                let Some(reg) = slot else { continue };
                let bit = 1u32 << fd;
                let mut flags = 0;
                if ready & bit != 0 { flags |= 1; }
                if ready & (bit << 8) != 0 { flags |= 2; }
                if ready & (bit << 16) != 0 { flags |= 4; }
                if ready & (bit << 24) != 0 { flags |= 8; }
                if flags == 0 { continue; }
                events.push(Event { token: reg.token, flags });
                if flags & 4 != 0 { reg.armed = 0; }
                else { reg.armed &= !(ready as u16); }
                if events.len() == events.capacity() { break; }
            }
            return Ok(());
        }
    }
}

#[derive(Debug)]
pub(crate) struct Waker {
    shared: Arc<Shared>,
    token: Token,
}

impl Waker {
    pub(crate) fn new(selector: &Selector, token: Token) -> io::Result<Self> {
        Ok(Self { shared: selector.0.clone(), token })
    }
    pub(crate) fn wake(&self) -> io::Result<()> {
        let mut state = self.shared.state.lock().unwrap();
        state.wake = Some(self.token);
        self.shared.changed();
        Ok(())
    }
}

#[cfg(feature = "net")]
mod sources {
    use super::*;
    use crate::Registry;
    use std::net::{TcpListener, TcpStream, UdpSocket};

    pub(crate) trait Descriptor { fn number(&self) -> io::Result<usize>; }
    impl Descriptor for TcpStream {
        fn number(&self) -> io::Result<usize> { Ok(zenith::descriptor(self)) }
    }
    impl Descriptor for TcpListener {
        fn number(&self) -> io::Result<usize> { Err(io::ErrorKind::Unsupported.into()) }
    }
    impl Descriptor for UdpSocket {
        fn number(&self) -> io::Result<usize> { Err(io::ErrorKind::Unsupported.into()) }
    }

    pub(crate) struct IoSourceState(Option<(Selector, usize)>);

    impl IoSourceState {
        pub(crate) fn new() -> Self { Self(None) }
        pub(crate) fn do_io<T, F: FnOnce(&T) -> io::Result<R>, R>(&self, f: F, io: &T) -> io::Result<R> {
            let result = f(io);
            if result.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock) {
                if let Some((selector, fd)) = &self.0 {
                    let mut state = selector.0.state.lock().unwrap();
                    let reg = state.sockets[*fd].as_mut().unwrap();
                    if reg.armed != reg.mask {
                        reg.armed = reg.mask;
                        selector.0.changed();
                    }
                }
            }
            result
        }
        pub(crate) fn register(&mut self, r: &Registry, token: Token, interest: Interest, fd: usize) -> io::Result<()> {
            let selector = r.selector();
            let mut state = selector.0.state.lock().unwrap();
            if self.0.is_some() || state.sockets[fd].is_some() { return Err(io::ErrorKind::AlreadyExists.into()); }
            state.sockets[fd] = Some(Registration::new(fd, token, interest));
            self.0 = Some((selector.clone(), fd));
            selector.0.changed();
            Ok(())
        }
        fn registered(&self, r: &Registry) -> io::Result<usize> {
            match &self.0 {
                Some((s, fd)) if Arc::ptr_eq(&s.0, &r.selector().0) => Ok(*fd),
                _ => Err(io::ErrorKind::NotFound.into()),
            }
        }
        pub(crate) fn reregister(&self, r: &Registry, token: Token, interest: Interest) -> io::Result<()> {
            let fd = self.registered(r)?;
            let selector = r.selector();
            let mut state = selector.0.state.lock().unwrap();
            state.sockets[fd] = Some(Registration::new(fd, token, interest));
            selector.0.changed();
            Ok(())
        }
        pub(crate) fn deregister(&mut self, r: &Registry) -> io::Result<()> {
            self.registered(r)?;
            self.remove();
            Ok(())
        }
        fn remove(&mut self) {
            if let Some((selector, fd)) = self.0.take() {
                let mut state = selector.0.state.lock().unwrap();
                state.sockets[fd] = None;
                selector.0.changed();
            }
        }
    }
    impl Drop for IoSourceState { fn drop(&mut self) { self.remove(); } }
}

#[cfg(feature = "net")]
pub(crate) use sources::{Descriptor, IoSourceState};

#[cfg(feature = "net")]
pub(crate) mod tcp {
    use std::{io, net::{SocketAddr, TcpListener, TcpStream}};
    pub(crate) fn accept(socket: &TcpListener) -> io::Result<(TcpStream, SocketAddr)> {
        socket.accept()
    }
}

#[cfg(feature = "net")]
pub(crate) mod udp {
    use std::{io, net::{SocketAddr, UdpSocket}};
    pub(crate) fn bind(addr: SocketAddr) -> io::Result<UdpSocket> { UdpSocket::bind(addr) }
    pub(crate) fn only_v6(_: &UdpSocket) -> io::Result<bool> { Err(io::ErrorKind::Unsupported.into()) }
}
