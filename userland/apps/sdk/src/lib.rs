//! Freestanding x86_64 foreground ABI v1. No path, network or process ambient authority.
#![no_std]
/// Stable ABI number, independent of the crate and operating system versions.
pub const ABI_VERSION: usize = 1;

unsafe fn call(op: usize, a: usize, b: usize, c: usize, d: usize) -> isize {
    let result: isize;
    core::arch::asm!("syscall",inlateout("rax") op=>result,in("rdi") a,in("rsi") b,
        in("rdx") c,in("r10") d,lateout("rcx") _,lateout("r11") _,options(nostack));
    result
}
/// Terminate this process.
pub fn exit(code: u8) -> ! {
    unsafe {
        call(1, code.into(), 0, 0, 0);
    }
    loop {
        core::hint::spin_loop()
    }
}
/// Append bytes to stdout, respecting its per-process budget.
pub fn write(bytes: &[u8]) -> bool {
    bytes
        .chunks(4096)
        .all(|c| unsafe { call(2, c.as_ptr() as usize, c.len(), 0, 0) == c.len() as isize })
}
/// Copy a chunk of stdin or a selected document.
pub fn read(doc: Option<usize>, offset: usize, buf: &mut [u8]) -> Result<usize, isize> {
    let dst = buf.as_mut_ptr() as usize;
    let n = unsafe {
        match doc {
            Some(i) => call(77, i, dst, buf.len(), offset),
            None => call(7, dst, buf.len(), offset, 0),
        }
    };
    usize::try_from(n).map_err(|_| n)
}
/// Number of explicitly selected editor documents.
pub fn documents() -> usize {
    unsafe { call(76, 0, 0, 0, 0) }.max(0) as usize
}
/// Replace a selected writable document in one filesystem transaction.
pub fn save(doc: usize, bytes: &[u8]) -> bool {
    unsafe { call(78, doc, bytes.as_ptr() as usize, bytes.len(), 0) == 0 }
}
/// Read a foreground key (ASCII/control, or 256–259 for arrows).
/// Present a frame first. A process without the current surface gets -13.
pub fn key() -> isize {
    unsafe { call(79, 0, 0, 0, 0) }
}
/// Start a child job, owned by this Terminal process.
pub fn command(line: &str) -> isize {
    unsafe { call(80, line.as_ptr() as usize, line.len(), 0, 0) }
}
/// Pump the job; returns output bytes, EOF, or -11 for terminal input.
pub fn child_output(buf: &mut [u8]) -> isize {
    unsafe { call(81, buf.as_mut_ptr() as usize, buf.len(), 0, 0) }
}
/// Supply a key requested by the foreground child.
pub fn child_key(key: usize) -> isize {
    unsafe { call(82, key, 0, 0, 0) }
}
/// Connect to a launch-granted IPv4 endpoint.
pub fn connect(ip: [u8; 4], port: u16) -> isize {
    unsafe { call(50, u32::from_be_bytes(ip) as usize, port.into(), 0, 0) }
}
/// Query level-triggered read, write and error readiness.
pub fn ready(fd: usize) -> isize {
    unsafe { call(51, fd, 0, 0, 0) }
}
/// Send at most 4096 bytes on a process-owned stream.
pub fn send(fd: usize, bytes: &[u8]) -> isize {
    unsafe { call(52, fd, bytes.as_ptr() as usize, bytes.len(), 0) }
}
/// Read from a non-blocking socket (-11 if not ready).
pub fn recv(fd: usize, bytes: &mut [u8]) -> isize {
    unsafe { call(53, fd, bytes.as_mut_ptr() as usize, bytes.len(), 0) }
}
/// Close a process-owned socket.
pub fn close(fd: usize) -> isize {
    unsafe { call(54, fd, 0, 0, 0) }
}
/// Submit a 320×200 RGBA8 frame; the kernel copies and clips the pixels.
pub fn present(pixels: &[u32]) -> bool {
    pixels.len() == 64000 && unsafe { call(65, pixels.as_ptr() as usize, 320, 200, 0) == 0 }
}
