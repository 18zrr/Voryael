//! Network primitives for event loops targeting the experimental Zenith ABI.
#![unstable(feature = "zenith_net", issue = "none")]

use crate::{io, net::{SocketAddr, TcpStream}, sync::atomic::AtomicU32, time::Duration};
use crate::sys::{AsInner, FromInner, net, zenith::call};

/// Start an IPv4 connection without waiting for the handshake to finish.
pub fn start_connect(addr: &SocketAddr) -> io::Result<TcpStream> {
    net::TcpStream::start(addr, true, None).map(TcpStream::from_inner)
}

/// Borrow the process socket number. It may be reused once the stream closes.
pub fn descriptor(stream: &TcpStream) -> usize { stream.as_inner().descriptor() }

/// Wake selectors observing this counter. The caller increments it before
/// calling wake; the compare-and-park operation then cannot miss the change.
pub fn wake(counter: &AtomicU32) {
    call(27, counter.as_ptr().addr(), usize::MAX, 0);
}

/// Wait for socket readiness or a counter change. Read/write interests occupy
/// bits 0..7 / 8..15; errors and received FINs occupy bits 16..23 / 24..31.
/// A counter race returns WouldBlock. A timeout returns zero.
pub fn wait(interests: u16, counter: &AtomicU32, expected: u32, timeout: Option<Duration>) -> io::Result<u32> {
    let until = timeout.map_or(usize::MAX, |t| {
        let now = call(4, 0, 0, 0) as usize;
        if t.is_zero() { return now; }
        let ticks = usize::try_from(t.as_nanos().div_ceil(10_000_000)).unwrap_or(usize::MAX);
        now.saturating_add(ticks).saturating_add(1)
    });
    let word = counter.as_ptr().addr();
    if interests == 0 {
        return match call(26, word, expected as usize, until) {
            -110 => Ok(0),
            0 | -11 => Err(io::ErrorKind::WouldBlock.into()),
            _ => Err(io::Error::other("invalid selector wake word")),
        };
    }
    let result: isize;
    unsafe {
        core::arch::asm!("syscall", inlateout("rax") 61usize => result,
            in("rdi") usize::from(interests), in("rsi") until, in("rdx") word,
            in("r10") expected as usize, lateout("rcx") _, lateout("r11") _,
            options(nostack));
    }
    net::network_result(result).map(|events| events as u32)
}
