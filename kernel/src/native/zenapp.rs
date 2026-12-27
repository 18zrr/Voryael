//! Voryael application ABI v1. Only dispatched for an explicitly selected
//! `zenapp` boot module, never for the Linux compatibility runner.
use super::Space;
use crate::{allocator, diagnostics, interrupt::InterruptFrame, limine, timer};
use voryael_elf::PAGE;

/// Compatibility stream retained for native boot applications using calls 12–16.
pub(super) fn stream_call(space: &mut Space, f: &InterruptFrame, granted: bool) -> i64 {
    if !granted { return -13; }
    match f.rax {
        12 => {
            if f.rsi > 253 || !(1..=65535).contains(&f.rdx) { return -22; }
            let Some(host) = space.data(f.rdi, f.rsi as usize)
                .and_then(|b| core::str::from_utf8(b).ok()) else { return -22 };
            crate::net::connect(host, f.rdx as u16)
        }
        13 => {
            if f.rsi > 8192 { return -22; }
            space.data(f.rdi, f.rsi as usize).map_or(-14, crate::net::send)
        }
        14 => {
            let mut buf = [0; 4096];
            let n = (f.rsi as usize).min(buf.len());
            if !space.valid(f.rdi, n, true) { return -14; }
            if space.prime_output(f.rdi, n).is_err() { return -12; }
            let count = crate::net::recv(&mut buf[..n]);
            if count > 0 && space.write(f.rdi, &buf[..count as usize]).is_err() { return -14; }
            count
        }
        16 => { crate::net::disconnect(); 0 }
        _ => -38,
    }
}

/// Read a named regular file in the document's separately granted resource
/// bundle. The request is [destination, capacity, offset], or null for stat.
fn document_resource(space: &mut Space, frame: &InterruptFrame) -> i64 {
    let mut args = limine::cmdline().split_ascii_whitespace();
    if !args.clone().any(|arg| arg == "zenapp-document") || !args.any(|arg| arg == "zenapp-resources") {
        return -2;
    }
    let Some(tar) = limine::module_bytes(2).filter(|tar| tar.len() <= 4 * 1024 * 1024) else { return -2 };
    if !(2..=101).contains(&frame.rsi) { return -22; }
    let Some(path) = space.data(frame.rdi, frame.rsi as usize) else { return -14 };
    let Ok(path) = core::str::from_utf8(path) else { return -22 };
    let Some(relative) = path.strip_prefix('/') else { return -22 };
    if relative.split('/').any(|p| matches!(p, "" | "." | "..")) || relative.contains(['\0', '\\']) {
        return -22;
    }
    let Some(member) = super::archive::find(tar, path) else { return -2 };
    read_resource(space, frame.rdx, member.bytes)
}

pub(super) fn read_resource(space: &mut Space, request: u64, bytes: &[u8]) -> i64 {
    if request == 0 { return bytes.len() as i64; }
    let Some(request) = space.data(request, 24) else { return -14 };
    let dst = u64::from_ne_bytes(request[..8].try_into().unwrap());
    let len = usize::from_ne_bytes(request[8..16].try_into().unwrap());
    let offset = usize::from_ne_bytes(request[16..].try_into().unwrap());
    if len > 4096 { return -22; }
    let rest = bytes.get(offset..).unwrap_or_default();
    let count = rest.len().min(len);
    if space.write(dst, &rest[..count]).is_err() { return -14; }
    count as i64
}

/// Dispatch process-owned TCP descriptor operations after returning from CPL3.
#[cfg(feature = "native-run")]
pub(super) fn tcp_call(streams: &mut crate::net::streams::Streams, space: &mut Space, f: &InterruptFrame) -> i64 {
    match f.rax {
        50 => {
            let (Ok(ip), Ok(port)) = (u32::try_from(f.rdi), u16::try_from(f.rsi)) else { return -22 };
            if port == 0 { return -22; }
            streams.connect(ip.to_be_bytes(), port)
        }
        51 => streams.ready(f.rdi),
        52 => {
            if f.rdx > 8192 { return -22; }
            space.data(f.rsi, f.rdx as usize).map_or(-14, |bytes| streams.send(f.rdi, bytes))
        }
        53 | 58 => {
            if f.rdx > 4096 { return -22; }
            let mut buf = [0; 4096];
            let len = f.rdx as usize;
            if !space.valid(f.rsi, len, true) { return -14; }
            // Do not dequeue bytes if a valid lazy destination cannot commit.
            if space.prime_output(f.rsi, len).is_err() { return -12; }
            let count = streams.recv(f.rdi, &mut buf[..len], f.rax == 58);
            if count > 0 && space.write(f.rsi, &buf[..count as usize]).is_err() { return -14; }
            count
        }
        54 => streams.close(f.rdi),
        55 => {
            if !(1..=253).contains(&f.rsi) { return -22; }
            let Some(name) = space.data(f.rdi, f.rsi as usize) else { return -14 };
            let Ok(host) = core::str::from_utf8(name) else { return -22 };
            streams.resolve(host)
        }
        56 | 57 => streams.query(f.rdi, f.rax == 57),
        59 => streams.control(f.rdi, f.rsi, f.rdx),
        60 => streams.graceful_close(f.rdi),
        _ => -38,
    }
}

impl Space {
    // Contiguous, zeroed RW/NX pages after the last ELF segment. Only this
    // operation can populate the unused interval below the stack guard.
    fn grow_heap(&mut self, len: u64) -> i64 {
        if len == 0 || !len.is_multiple_of(PAGE as u64) { return -22; }
        let start = self.heap_end;
        let Some(end) = start.checked_add(len) else { return -12 };
        if end > self.heap_limit.min(self.stack_floor) { return -12; }
        let first = Space::index(start).unwrap();
        let last = Space::index(end - 1).unwrap();
        if self.fresh_writable(first..last+1).is_err() { return -12; }
        self.heap_end = end;
        start as i64
    }
}

pub(super) fn dispatch(space: &mut Space, frame: &InterruptFrame) -> i64 {
    match frame.rax {
        0 => 1, // ABI version
        2 => {
            if frame.rsi > 4096 {
                return -22;
            }
            let Some(bytes) = space.data(frame.rdi, frame.rsi as usize) else {
                return -14;
            };
            for &byte in bytes {
                diagnostics::putc(byte);
            }
            bytes.len() as i64
        }
        3 => {
            let release = env!("VORYAEL_RELEASE").as_bytes();
            if frame.rsi < release.len() as u64 {
                return -28;
            }
            if space.write(frame.rdi, release).is_err() {
                return -14;
            }
            release.len() as i64
        }
        4 => timer::ticks() as i64,
        5 => allocator::used() as i64,
        6 => {
            if frame.rsi == 0 || frame.rsi > 96 {
                return -22;
            }
            let Some(bytes) = space.data(frame.rdi, frame.rsi as usize) else {
                return -14;
            };
            if !bytes.iter().all(|b| (32..=126).contains(b)) {
                return -22;
            }
            crate::notifications::post("Application", core::str::from_utf8(bytes).unwrap());
            0
        }
        // Only the document explicitly granted by the launcher is readable.
        // Module 0 is executable code; arbitrary module or VFS lookup is not an ABI.
        7 | 38 => {
            if frame.rax == 7 && frame.rsi > 4096 { return -22; }
            if !limine::cmdline().split_ascii_whitespace().any(|arg| arg == "zenapp-document") {
                return -2;
            }
            let Some(document) = limine::module_bytes(1) else { return -2 };
            if frame.rax == 38 { return document.len() as i64; }
            let remaining = document.get(frame.rdx as usize..).unwrap_or_default();
            let len = remaining.len().min(frame.rsi as usize);
            if space.write(frame.rdi, &remaining[..len]).is_err() { return -14; }
            len as i64
        }
        8 => space.write_random(frame.rdi, frame.rsi as usize),
        9 => space.grow_heap(frame.rdi),
        15 => crate::rtc::unix_seconds().map_or(-1, |s| s as i64),
        93 | 94 => super::identity(),
        113 => (space.window.resident() + space.file_pages()) as i64,
        117 => space.swapped_pages() as i64,
        118 => space.page_out(frame.rdi, frame.rsi),
        129 => space.table_pages() as i64,
        131 => space.reclaim_range(frame.rdi, frame.rsi),
        95 | 96 => timer::time(frame.rdi, frame.rax == 96)
            .map_or_else(|e| e, |ns| ns.min(i64::MAX as u64) as i64),
        40..=43 => space.anonymous_call(frame),
        62 => document_resource(space, frame),
        63 => {
            if !limine::cmdline().split_ascii_whitespace().any(|arg| arg == "zenapp-url") {
                return -2;
            }
            let Some(url) = limine::module_bytes(1) else { return -2 };
            if url.is_empty() || url.len() > 2048 || core::str::from_utf8(url).is_err() { return -22; }
            if url.len() as u64 > frame.rsi { return -28; }
            if space.write(frame.rdi, url).is_err() { return -14; }
            url.len() as i64
        }
        _ => -38,
    }
}
