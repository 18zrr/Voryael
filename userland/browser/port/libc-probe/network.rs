//! Exercise the event loop and HTTP connector used in Servo's transport stack.
use mio::{net::TcpStream, Events, Interest, Poll, Token, Waker};
use std::{io::{self, Read, Write}, net::SocketAddr, sync::Arc, thread, time::Duration};
use url::Url;

#[path = "fetch.rs"]
mod fetch;

pub(super) fn fetch_document(packet: &[u8]) -> Result<String, String> {
    let end = packet.iter().position(|&b| b == 0).ok_or("missing URL")?;
    let url = Url::parse(std::str::from_utf8(&packet[..end]).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let result = runtime.block_on(fetch::get(url, &packet[end + 1..])).map_err(|e| {
        let mut message = e.to_string();
        let mut source = e.source();
        while let Some(cause) = source {
            message += &format!(": {cause}");
            source = cause.source();
        }
        message
    })?;
    Ok(format!("guest received: {}\n", String::from_utf8_lossy(&result)))
}

pub(super) fn poll_pair(port: u16) -> io::Result<()> {
    let addr: SocketAddr = ([10, 0, 2, 2], port).into();
    let mut poll = Poll::new()?;
    let mut events = Events::with_capacity(2);
    let mut sockets = [TcpStream::connect(addr)?, TcpStream::connect(addr)?];
    for (i, socket) in sockets.iter_mut().enumerate() {
        poll.registry().register(socket, Token(i), Interest::WRITABLE)?;
    }
    let mut writable = [false; 2];
    let timeout = Some(Duration::from_secs(5));
    while writable.contains(&false) {
        poll.poll(&mut events, timeout)?;
        assert!(!events.is_empty());
        for event in &events {
            assert!(event.is_writable());
            let i = event.token().0;
            assert!(!writable[i]);
            writable[i] = true;
            poll.registry().reregister(&mut sockets[i], Token(i + 2), Interest::READABLE)?;
        }
    }
    // Both interests are armed but neither server sends before a request.
    // Wake the selector from a different thread while it is parked on both.
    let waker = Waker::new(poll.registry(), Token(4))?;
    let worker = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        waker.wake()
    });
    poll.poll(&mut events, timeout)?;
    assert_eq!(events.iter().map(|event| event.token()).collect::<Vec<_>>(), [Token(4)]);
    worker.join().unwrap()?;
    for (socket, byte) in sockets.iter_mut().zip(b"AB") { socket.write_all(&[*byte])?; }
    let mut received = [false; 2];
    let mut ended = [false; 2];
    while ended.contains(&false) {
        poll.poll(&mut events, timeout)?;
        assert!(!events.is_empty());
        for event in &events {
            let i = event.token().0 - 2;
            assert!(event.is_readable());
            let mut buf = [0];
            loop {
                match sockets[i].read(&mut buf) {
                    Ok(0) => {
                        assert!(received[i]);
                        poll.registry().deregister(&mut sockets[i])?;
                        ended[i] = true;
                        break;
                    }
                    Ok(1) => { assert_eq!(buf[0], b'a' + i as u8); received[i] = true; }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) => return Err(e),
                    _ => unreachable!(),
                }
            }
        }
    }
    poll.poll(&mut events, Some(Duration::ZERO))?;
    assert!(events.is_empty());
    Ok(())
}
