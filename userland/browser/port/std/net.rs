//! Outbound IPv4 TCP and DNS for the Zenith process network grant.
use crate::io::{self, BorrowedCursor, ErrorKind, IoSlice, IoSliceMut};
use crate::net::{Ipv4Addr, Shutdown, SocketAddr, ToSocketAddrs};
use crate::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, Ordering}};
use crate::sys::{pal::zenith::call, unsupported};
use crate::time::{Duration, Instant};

pub(crate) fn network_result(value: isize) -> io::Result<usize> {
    if value >= 0 { return Ok(value as usize); }
    Err(match value {
        -2 => ErrorKind::NotFound.into(),
        -11 => ErrorKind::WouldBlock.into(),
        -13 => io::Error::new(ErrorKind::PermissionDenied, "Network access not granted."),
        -19 => ErrorKind::NetworkUnreachable.into(),
        -22 => ErrorKind::InvalidInput.into(),
        -24 => io::Error::other("process network handle limit reached"),
        -32 => ErrorKind::BrokenPipe.into(),
        -104 => ErrorKind::ConnectionReset.into(),
        -107 => ErrorKind::NotConnected.into(),
        _ => io::Error::other("Zenith network operation failed"),
    })
}

fn retry(timeout: Option<Duration>, nonblocking: bool, mut op: impl FnMut() -> isize) -> io::Result<usize> {
    let start = Instant::now();
    loop {
        let n = op();
        if n != -11 || nonblocking { return network_result(n); }
        if timeout.is_some_and(|duration| start.elapsed() >= duration) {
            return Err(ErrorKind::TimedOut.into());
        }
        // The interface is polled on the kernel page table at each broker
        // request. Park the calling worker between attempts.
        crate::thread::sleep(Duration::from_millis(1));
    }
}

fn check_timeout(timeout: Option<Duration>) -> io::Result<()> {
    if timeout == Some(Duration::ZERO) { return Err(ErrorKind::InvalidInput.into()); }
    Ok(())
}

pub fn lookup_host(host: &str, port: u16) -> io::Result<core::option::IntoIter<SocketAddr>> {
    let timeout = Some(Duration::from_secs(30));
    let query = retry(timeout, false, || call(55, host.as_ptr().addr(), host.len(), 0))?;
    let ip = retry(timeout, false, || call(56, query, 0, 0));
    // A terminal DNS result has already released its handle, which another
    // thread may immediately reuse. Only cancel a still-pending query.
    if ip.as_ref().is_err_and(|e| e.kind() == ErrorKind::TimedOut) { call(57, query, 0, 0); }
    Ok(Some(SocketAddr::new(Ipv4Addr::from_bits(ip? as u32).into(), port)).into_iter())
}

#[derive(Debug)]
struct Socket {
    fd: usize,
    peer: SocketAddr,
    read_timeout: Mutex<Option<Duration>>,
    write_timeout: Mutex<Option<Duration>>,
    nonblocking: AtomicBool,
    read_closed: AtomicBool,
    write_closed: AtomicBool,
    error_taken: AtomicBool,
    epoch: AtomicU32,
}

impl Drop for Socket {
    fn drop(&mut self) { call(60, self.fd, 0, 0); }
}

#[derive(Debug)]
pub struct TcpStream(Arc<Socket>);

impl TcpStream {
    pub fn connect<A: ToSocketAddrs>(addr: A) -> io::Result<Self> {
        super::each_addr(addr, |addr| Self::open(addr, None))
    }

    pub fn connect_timeout(addr: &SocketAddr, timeout: Duration) -> io::Result<Self> {
        check_timeout(Some(timeout))?;
        Self::open(addr, Some(timeout))
    }

    fn open(addr: &SocketAddr, timeout: Option<Duration>) -> io::Result<Self> {
        let start = Instant::now();
        let stream = Self::start(addr, false, timeout)?;
        stream.io(8, timeout.map(|t| t.saturating_sub(start.elapsed())), || {
            match call(51, stream.0.fd, 0, 0) {
                state if state < 0 => state,
                state if state & 4 != 0 => -104,
                state if state & 2 != 0 => 0,
                _ => -11,
            }
        })?;
        Ok(stream)
    }

    pub(crate) fn start(addr: &SocketAddr, nonblocking: bool, timeout: Option<Duration>) -> io::Result<Self> {
        let SocketAddr::V4(peer) = addr else { return unsupported() };
        let fd = retry(timeout, nonblocking, || call(50, peer.ip().to_bits() as usize, peer.port() as usize, 0))?;
        Ok(Self(Arc::new(Socket { fd, peer: *addr,
            read_timeout: Mutex::new(None), write_timeout: Mutex::new(None),
            nonblocking: AtomicBool::new(nonblocking), read_closed: AtomicBool::new(false),
            write_closed: AtomicBool::new(false), error_taken: AtomicBool::new(false), epoch: AtomicU32::new(0),
        })))
    }

    pub fn duplicate(&self) -> io::Result<Self> { Ok(Self(self.0.clone())) }
    pub(crate) fn descriptor(&self) -> usize { self.0.fd }
    pub fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.control(8, 0)?;
        Ok(self.0.peer)
    }

    fn control(&self, op: usize, arg: usize) -> io::Result<usize> {
        network_result(call(59, self.0.fd, op, arg))
    }

    pub fn socket_addr(&self) -> io::Result<SocketAddr> {
        let endpoint = self.control(0, 0)?;
        Ok(SocketAddr::new(Ipv4Addr::from_bits((endpoint >> 16) as u32).into(), endpoint as u16))
    }

    pub fn nodelay(&self) -> io::Result<bool> { Ok(self.control(1, 0)? != 0) }
    pub fn set_nodelay(&self, value: bool) -> io::Result<()> { self.control(2, value as usize).map(drop) }
    pub fn ttl(&self) -> io::Result<u32> { Ok(self.control(3, 0)? as u32) }
    pub fn set_ttl(&self, value: u32) -> io::Result<()> { self.control(4, value as usize).map(drop) }
    pub fn keepalive(&self) -> io::Result<bool> { Ok(self.control(5, 0)? != 0) }
    pub fn set_keepalive(&self, value: bool) -> io::Result<()> { self.control(6, value as usize).map(drop) }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        check_timeout(timeout)?;
        *self.0.read_timeout.lock().unwrap() = timeout;
        Ok(())
    }

    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        check_timeout(timeout)?;
        *self.0.write_timeout.lock().unwrap() = timeout;
        Ok(())
    }

    pub fn read_timeout(&self) -> io::Result<Option<Duration>> { Ok(*self.0.read_timeout.lock().unwrap()) }
    pub fn write_timeout(&self) -> io::Result<Option<Duration>> { Ok(*self.0.write_timeout.lock().unwrap()) }

    pub fn set_nonblocking(&self, value: bool) -> io::Result<()> {
        self.0.nonblocking.store(value, Ordering::Relaxed);
        self.notify();
        Ok(())
    }

    pub fn linger(&self) -> io::Result<Option<Duration>> { unsupported() }
    pub fn set_linger(&self, _: Option<Duration>) -> io::Result<()> { unsupported() }
    pub fn take_error(&self) -> io::Result<Option<io::Error>> {
        let state = network_result(call(51, self.0.fd, 0, 0))?;
        Ok((state & 4 != 0 && !self.0.error_taken.swap(true, Ordering::Relaxed))
            .then(|| ErrorKind::ConnectionReset.into()))
    }

    fn notify(&self) {
        self.0.epoch.fetch_add(1, Ordering::Release);
        crate::os::zenith::wake(&self.0.epoch);
    }

    fn io(&self, shift: usize, timeout: Option<Duration>, mut op: impl FnMut() -> isize) -> io::Result<usize> {
        let start = Instant::now();
        loop {
            let epoch = self.0.epoch.load(Ordering::Acquire);
            let n = op();
            if n != -11 || self.0.nonblocking.load(Ordering::Relaxed) { return network_result(n); }
            let left = timeout.map(|t| t.saturating_sub(start.elapsed()));
            let mask = 1 << (self.0.fd + shift);
            match crate::os::zenith::wait(mask, &self.0.epoch, epoch, left) {
                Ok(0) => return Err(ErrorKind::TimedOut.into()),
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
        }
    }

    pub fn shutdown(&self, how: Shutdown) -> io::Result<()> {
        if matches!(how, Shutdown::Write | Shutdown::Both) {
            self.control(7, 0)?;
            self.0.write_closed.store(true, Ordering::Relaxed);
        }
        if matches!(how, Shutdown::Read | Shutdown::Both) { self.0.read_closed.store(true, Ordering::Relaxed); }
        self.notify();
        Ok(())
    }

    fn receive(&self, op: usize, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() { return Ok(0); }
        self.io(0, self.read_timeout()?, || {
            if self.0.read_closed.load(Ordering::Relaxed) { return 0; }
            call(op, self.0.fd, buf.as_mut_ptr().addr(), buf.len().min(4096))
        })
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> { self.receive(53, buf) }
    pub fn peek(&self, buf: &mut [u8]) -> io::Result<usize> { self.receive(58, buf) }
    pub fn read_buf(&self, buf: BorrowedCursor<'_, u8>) -> io::Result<()> {
        io::default_read_buf(|bytes| self.read(bytes), buf)
    }
    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        io::default_read_vectored(|buf| self.read(buf), bufs)
    }
    pub fn is_read_vectored(&self) -> bool { false }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() { return Ok(0); }
        self.io(8, self.write_timeout()?, || {
            if self.0.write_closed.load(Ordering::Relaxed) { return -32; }
            call(52, self.0.fd, buf.as_ptr().addr(), buf.len().min(8192))
        })
    }
    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|buf| self.write(buf), bufs)
    }
    pub fn is_write_vectored(&self) -> bool { false }
}
