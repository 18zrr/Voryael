//! Kernel diagnostics and logging.
//!
//! COM1 carries the full boot log. The visible console is either VGA text
//! or the graphical display (recovery or Terminal), never both.

use core::arch::asm;
use core::sync::atomic::{AtomicBool, Ordering};
use crate::io::outb;
use crate::vga;

const COM1: u16 = 0x3F8;
static VGA_TEXT: AtomicBool = AtomicBool::new(false);

/// Initialise COM1 to 8N1 with interrupts disabled.
pub fn init() {
    unsafe {
        outb(COM1 + 1, 0x00);
        outb(COM1 + 3, 0x80);
        outb(COM1 + 0, 0x03);
        outb(COM1 + 1, 0x00);
        outb(COM1 + 3, 0x03);
        outb(COM1 + 2, 0x00);
        outb(COM1 + 4, 0x00);
    }
}

/// Called once on the BSP after boot display discovery. Never take the
/// framebuffer lock to route log output: its owner can itself log messages.
pub(crate) fn init_console() {
    if !crate::framebuffer::available() {
        vga::clear();
        VGA_TEXT.store(true, Ordering::Release);
    }
}

/// Ordinary console writers are BSP tasks. Keep a short record together
/// across PIT preemption, including its terminator. Leave interrupts enabled
/// and allow scheduling between chunks of bulk application output. Fatal
/// output uses an independent, lock-free path even if a writer was interrupted.
fn serial_write(message: &str, newline: bool) {
    let mut bytes = message.as_bytes();
    loop {
        let (chunk, rest) = bytes.split_at(bytes.len().min(256));
        let _record = crate::cpu::Pin::new();
        for &byte in chunk {
            if byte == b'\n' { putc(b'\r'); }
            putc(byte);
        }
        if rest.is_empty() {
            if newline { putc(b'\r'); putc(b'\n'); }
            return;
        }
        bytes = rest;
    }
}

/// Write a string to COM1 only (not the on-screen consoles).
pub fn serial_puts(message: &str) {
    serial_write(message, false);
}

/// Format a short diagnostic without a heap allocation. Pin the whole
/// record so preemption cannot interleave its individual arguments.
pub(crate) fn record(args: core::fmt::Arguments<'_>, console: bool) {
    struct Writer(bool);
    impl core::fmt::Write for Writer {
        fn write_str(&mut self, text: &str) -> core::fmt::Result {
            if self.0 { puts(text); } else { serial_puts(text); }
            Ok(())
        }
    }
    let _pin = crate::cpu::Pin::new();
    let _ = core::fmt::write(&mut Writer(console), args);
}

/// Print a u64 in decimal to COM1 only.
pub fn serial_put_dec(mut value: u64) {
    if value == 0 {
        putc(b'0');
        return;
    }
    let mut buffer = [0u8; 20];
    let mut start = buffer.len();
    while value > 0 {
        start -= 1;
        buffer[start] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    for &byte in &buffer[start..] {
        putc(byte);
    }
}

/// Print a u64 as hexadecimal to COM1 only.
pub fn serial_put_hex(value: u64) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut buffer = [0u8; 16];
    for i in 0..16 {
        buffer[i] = DIGITS[((value >> ((15 - i) * 4)) & 0xF) as usize];
    }
    let mut start = 0;
    while start < 15 && buffer[start] == b'0' {
        start += 1;
    }
    serial_puts("0x");
    for &byte in &buffer[start..] {
        putc(byte);
    }
}

/// Clear the active console.
pub fn clear_screen() {
    if VGA_TEXT.load(Ordering::Acquire) {
        vga::clear();
    } else {
        crate::framebuffer::clear_screen();
    }
}

/// Write one byte to the currently visible console (recovery, VGA or desktop).
fn visible_putc(byte: u8) {
    if VGA_TEXT.load(Ordering::Acquire) {
        vga::putc(byte);
    } else if crate::framebuffer::recovery_active() {
        crate::framebuffer::recovery_putc(byte);
    } else {
        crate::framebuffer::putc(byte);
    }
}

fn visible_puts(message: &str) {
    if VGA_TEXT.load(Ordering::Acquire) {
        vga::puts(message);
    } else if crate::framebuffer::recovery_active() {
        crate::framebuffer::recovery_puts(message);
    } else {
        crate::framebuffer::puts(message);
    }
}

/// A wedged diagnostic UART must not pin the scheduler indefinitely.
pub fn putc(byte: u8) {
    unsafe {
        for _ in 0..65536 {
            let status: u8;
            asm!("in al, dx", in("dx") COM1 + 5, out("al") status, options(nostack, preserves_flags));
            if status & 0x20 != 0 {
                outb(COM1, byte);
                return;
            }
            core::hint::spin_loop();
        }
    }
}

/// Echo a byte to both COM1 and the active console.
pub fn console_putc(byte: u8) {
    putc(byte);
    visible_putc(byte);
}

/// Write a string, translating `\n` to CRLF for serial terminals.
pub fn puts(message: &str) {
    serial_puts(message);
    visible_puts(message);
}

/// Print a u64 as hexadecimal with a `0x` prefix.
pub fn put_hex(value: u64) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut buffer = [0u8; 18];
    buffer[0] = b'0';
    buffer[1] = b'x';
    for i in 0..16 {
        let shift = (15 - i) * 4;
        buffer[2 + i] = DIGITS[((value >> shift) & 0xF) as usize];
    }
    // Skip leading zeroes but keep at least one digit.
    let mut start = 2;
    while start < 17 && buffer[start] == b'0' {
        start += 1;
    }
    putc(b'0');
    putc(b'x');
    for &byte in &buffer[start..] {
        putc(byte);
    }
    visible_puts("0x");
    for &byte in &buffer[start..] {
        visible_putc(byte);
    }
}

/// Print a u64 in decimal.
pub fn put_dec(value: u64) {
    if value == 0 {
        putc(b'0');
        visible_putc(b'0');
        return;
    }
    let mut buffer = [0u8; 20];
    let mut remaining = value;
    let mut start = buffer.len();
    while remaining > 0 {
        start -= 1;
        buffer[start] = b'0' + (remaining % 10) as u8;
        remaining /= 10;
    }
    for &byte in &buffer[start..] {
        putc(byte);
        visible_putc(byte);
    }
}

/// Write a debug-prefixed line.
pub fn debug(message: &str) {
    puts("[debug] ");
    puts(message);
    puts("\n");
}

/// Write a plain line.
pub fn println(message: &str) {
    serial_write(message, true);
    visible_puts(message);
    visible_puts("\n");
}
pub(crate) mod trace;
