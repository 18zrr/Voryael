//! Decode launch data with Servo's native compression and allocator dependencies.
#![no_main]

mod network;
mod scene;
mod swgl_surface;
#[path = "syscall.rs"]
mod runtime;
use flate2::read::ZlibDecoder;
use ipc_channel::ipc;
use read_fonts::{FontRef, TableProvider};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;
use std::sync::{Arc, Barrier};
use std::thread;
use webrender_api::{FontInstanceKey, FontKey, IdNamespace};
use wr_glyph_rasterizer::{platform::font::FontContext, BaseFontInstance, FontInstance, GlyphKey, SubpixelDirection};

extern "C" {
    fn probe_read(dst: *mut u8, count: usize, offset: usize) -> isize;
    fn probe_errno() -> *mut i32;
    fn probe_pthreads() -> i32;
    fn probe_document_streams() -> i32;
    fn probe_rust_worker_key() -> i32;
    fn probe_rust_worker_exited() -> i32;
    fn getentropy(dst: *mut u8, count: usize) -> i32;
    fn __libc_init_array();
    fn probe_cpp_locale() -> i32;
    fn write(fd: i32, buf: *const u8, size: usize) -> isize;
    fn exit(status: i32) -> !;
    fn _exit(status: i32) -> !;
}

#[no_mangle]
unsafe fn __getrandom_v03_custom(mut dst: *mut u8, mut count: usize) -> Result<(), getrandom::Error> {
    while count > 0 {
        let chunk = count.min(256);
        if getentropy(dst, chunk) != 0 {
            return Err(getrandom::Error::UNEXPECTED);
        }
        dst = dst.add(chunk);
        count -= chunk;
    }
    Ok(())
}

fn tcp_pair(port: u16) -> std::io::Result<()> {
    let addr: SocketAddr = (Ipv4Addr::new(10, 0, 2, 2), port).into();
    thread::scope(|scope| {
        let clients = [b'A', b'B'].map(|message| scope.spawn(move || -> std::io::Result<()> {
            let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(8))?;
            assert_eq!(socket.peer_addr()?, addr);
            assert_ne!(socket.local_addr()?.port(), 0);
            let mut writer = socket.try_clone()?;
            writer.set_nodelay(true)?;
            assert!(socket.nodelay()?);
            writer.set_ttl(42)?;
            assert_eq!(socket.ttl()?, 42);
            let mut reply = [0];
            socket.set_nonblocking(true)?;
            assert_eq!(socket.read(&mut reply).unwrap_err().kind(), ErrorKind::WouldBlock);
            socket.set_nonblocking(false)?;
            socket.set_read_timeout(Some(Duration::from_millis(50)))?;
            assert_eq!(socket.read(&mut reply).unwrap_err().kind(), ErrorKind::TimedOut);
            socket.set_read_timeout(Some(Duration::from_secs(5)))?;
            writer.write_all(&[message])?;
            drop(writer);
            assert_eq!(socket.peek(&mut reply)?, 1);
            assert_eq!(reply, [message.to_ascii_lowercase()]);
            socket.read_exact(&mut reply)?;
            assert_eq!(reply, [message.to_ascii_lowercase()]);
            assert_eq!(socket.read(&mut reply)?, 0);
            Ok(())
        }));
        for client in clients { client.join().unwrap()?; }
        Ok(())
    })
}

fn profile(command: &str) -> rusqlite::Result<String> {
    let db = rusqlite::Connection::open("bookmarks.sqlite")?;
    assert!(rusqlite::Connection::open("bookmarks.sqlite").is_err());
    assert!(rusqlite::Connection::open("../counter.txt").is_err());
    if let Some(url) = command.strip_prefix("save ") {
        db.execute_batch("CREATE TABLE bookmarks (url TEXT NOT NULL)")?;
        db.execute("INSERT INTO bookmarks VALUES (?1)", [url])?;
        return Ok(format!("saved bookmark: {url}\n"));
    }
    if command == "interrupt" {
        db.execute_batch("PRAGMA cache_size=2; BEGIN IMMEDIATE; DELETE FROM bookmarks;")?;
        for _ in 0..12 {
            db.execute("INSERT INTO bookmarks VALUES (zeroblob(4096))", [])?;
        }
        // Simulate process loss after dirty pages spill. Leave the rollback
        // journal for a fresh VM, bypassing Connection::drop and libc cleanup.
        unsafe { _exit(42) }
    }
    assert_eq!(command, "read");
    let (n, url): (u32, String) = db.query_row("SELECT count(*), min(url) FROM bookmarks", [],
                                               |row| Ok((row.get(0)?, row.get(1)?)))?;
    assert_eq!(n, 1);
    Ok(format!("reopened bookmark: {url}\n"))
}

fn dns_batch(names: &str) -> Result<String, String> {
    let names: Vec<_> = names.split_whitespace().collect();
    let [first, second, missing, cancel] = names[..] else { return Err("expected four DNS names".into()) };
    let resolve = |name: &str| (name, 80).to_socket_addrs().and_then(|mut ips| ips.next()
        .ok_or_else(|| std::io::Error::other("empty A record")));
    let addresses = thread::scope(|scope| {
        let a = scope.spawn(|| resolve(first));
        let b = resolve(second);
        Ok::<_, std::io::Error>((a.join().unwrap()?, b?))
    }).map_err(|e| e.to_string())?;
    if resolve(missing).unwrap_err().kind() != ErrorKind::NotFound { return Err("expected NXDOMAIN".into()); }
    unsafe {
        let id = runtime::call(55, cancel.as_ptr().addr(), cancel.len(), 0);
        if id < 0 || runtime::call(57, id as usize, 0, 0) != 0 || runtime::call(56, id as usize, 0, 0) != -9 {
            return Err("cancelled DNS handle was not released".into());
        }
    }
    Ok(format!("{} {}; NXDOMAIN; cancelled\n", addresses.0, addresses.1))
}

fn exercise() -> Result<String, String> {
    assert_eq!(unsafe { probe_cpp_locale() }, 1);
    assert_eq!(unsafe { probe_document_streams() }, 0);
    assert_eq!(unsafe { probe_pthreads() }, 0);
    #[repr(align(4096))]
    struct Aligned([u8; 48]);
    let boxed = Box::new(Aligned([0x42; 48]));
    let pointer = boxed.0.as_ptr();
    assert_eq!(pointer.addr() % 4096, 0);
    unsafe {
        assert!(servo_allocator::usable_size(pointer.cast()) >= size_of::<Aligned>());
        assert_eq!(servo_allocator::usable_size(std::ptr::null()), 0);
        let p = servo_allocator::libc_compat::malloc(123);
        assert!(!p.is_null());
        p.cast::<u8>().write(77);
        let p = servo_allocator::libc_compat::realloc(p, 8192);
        assert!(!p.is_null() && p.cast::<u8>().read() == 77);
        servo_allocator::libc_compat::free(p);
    }
    const LIMIT: usize = 512 * 1024;
    let mut input = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let n = usize::try_from(unsafe { probe_read(chunk.as_mut_ptr(), chunk.len(), input.len()) })
            .map_err(|_| "document read failed")?;
        if n == 0 { break; }
        if input.len() + n > LIMIT { return Err("document exceeds limit".into()); }
        input.extend_from_slice(&chunk[..n]);
    }
    let mut decoded = Vec::new();
    ZlibDecoder::new(&input[..]).take(LIMIT as u64 + 1).read_to_end(&mut decoded)
        .map_err(|_| "invalid zlib document")?;
    if decoded.len() > LIMIT { return Err("document exceeds limit".into()); }
    let (sender, receiver) = ipc::channel::<Vec<u8>>().unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let gate = barrier.clone();
    let worker = thread::spawn(move || {
        assert_eq!(unsafe { probe_rust_worker_key() }, 0);
        unsafe { *probe_errno() = 71 };
        gate.wait();
        gate.wait();
        assert_eq!(unsafe { *probe_errno() }, 71);
        let compressed = zstd::bulk::compress(&decoded, 3).unwrap();
        sender.send(compressed).unwrap();
    });
    barrier.wait();
    unsafe { *probe_errno() = 29 };
    barrier.wait();
    let message = receiver.recv().unwrap();
    worker.join().unwrap();
    assert_eq!(unsafe { probe_rust_worker_exited() }, 1);
    let restored = zstd::bulk::decompress(&message, LIMIT).unwrap();
    if let Some(color) = restored.strip_prefix(b"paint\0") {
        return scene::render(color);
    }
    if let Some(port) = restored.strip_prefix(b"tcp\0") {
        let port = u16::from_be_bytes(port.try_into().map_err(|_| "invalid port")?);
        tcp_pair(port).map_err(|e| e.to_string())?;
        return Ok("two independent TCP replies and EOF\n".into());
    }
    if let Some(names) = restored.strip_prefix(b"dns-batch\0") {
        return dns_batch(std::str::from_utf8(names).map_err(|e| e.to_string())?);
    }
    if let Some(host) = restored.strip_prefix(b"dns\0") {
        let host = std::str::from_utf8(host).map_err(|e| e.to_string())?;
        let addr = (host, 80).to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("no address")?;
        return Ok(format!("guest DNS: {addr}\n"));
    }
    if let Some(command) = restored.strip_prefix(b"profile\0") {
        return profile(std::str::from_utf8(command).map_err(|e| e.to_string())?)
            .map_err(|e| format!("profile unavailable: {e}"));
    }
    if let Some(packet) = restored.strip_prefix(b"fetch\0") {
        return network::fetch_document(packet);
    }
    if let Some(port) = restored.strip_prefix(b"mio\0") {
        let port = u16::from_be_bytes(port.try_into().map_err(|_| "invalid port")?);
        network::poll_pair(port).map_err(|e| e.to_string())?;
        return Ok("two Mio sockets, re-registration and cross-thread wake\n".into());
    }
    if let Some(font) = restored.strip_prefix(b"font\0") {
        let clean = fontsan::process(font).map_err(|_| "invalid font")?;
        let num_glyphs = FontRef::new(&clean).and_then(|face| face.maxp())
            .map_err(|_| "missing glyph table")?.num_glyphs();
        let mut context = FontContext::new();
        let namespace = IdNamespace(1);
        let face = FontKey(namespace, 1);
        context.add_raw_font(&face, Arc::new(clean), 0);
        let base = BaseFontInstance::new(FontInstanceKey(namespace, 1), face, 24.0, None, None, vec![]);
        let mut instance = FontInstance::from_base(Arc::new(base));
        FontContext::prepare_font(&mut instance);
        let mut report = format!("sanitized font: {num_glyphs} glyphs\n");
        let mut masks = Vec::new();
        for ch in ['A', 'g'] {
            let index = context.get_glyph_index(face, ch).ok_or("missing glyph")?;
            let key = GlyphKey::new(index, Default::default(), SubpixelDirection::None);
            let glyph = context.rasterize_glyph(&instance, &key).map_err(|_| "raster failed")?;
            assert!(glyph.width > 0 && glyph.height > 0 && glyph.bytes.iter().any(|&v| v != 0));
            report += &format!("WebRender {ch}: {}x{} pixels\n", glyph.width, glyph.height);
            masks.push(glyph.bytes);
        }
        assert_ne!(masks[0], masks[1]);
        context.delete_font(&face);
        return Ok(report);
    }
    Ok(format!("worker decoded: {}\n", String::from_utf8_lossy(&restored)))
}

#[no_mangle]
extern "C" fn _start() -> ! {
    unsafe { __libc_init_array() };
    let (report, status) = match exercise() {
        Ok(report) => (report, 0),
        Err(error) => (format!("{error}\n"), 1),
    };
    for chunk in report.as_bytes().chunks(4096) {
        assert_eq!(unsafe { write(1, chunk.as_ptr(), chunk.len()) }, chunk.len() as isize);
    }
    unsafe { exit(status) }
}
