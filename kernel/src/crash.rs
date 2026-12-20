//! Fault output is restricted to fixed labels, code locations and control
//! state. Never format panic arguments or dereference a faulting address.
use crate::{interrupt::InterruptFrame, io};
pub(crate) mod store;
use core::{
    arch::asm,
    panic::PanicInfo,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};

static FATAL: AtomicBool = AtomicBool::new(false);
extern "C" {
    static __text_start: u8;
    static __text_end: u8;
    static __build_note: u8;
    static __build_note_end: u8;
}

fn byte(b: u8) {
    for _ in 0..1024 {
        unsafe {
            if io::inb(0x3fd) & 0x20 != 0 {
                io::outb(0x3f8, b);
                return;
            }
        }
    }
}

fn text(s: &str) {
    s.bytes().for_each(byte);
}
const DIGITS: &[u8; 16] = b"0123456789abcdef";

fn hex(n: u64) {
    text("0x");
    for i in (0..16).rev().skip_while(|i| *i != 0 && n >> (4 * i) == 0) {
        byte(DIGITS[((n >> (4 * i)) & 15) as usize]);
    }
}

fn build_id() -> Option<&'static [u8; 20]> {
    let start = ptr::addr_of!(__build_note) as usize;
    if (ptr::addr_of!(__build_note_end) as usize).checked_sub(start) != Some(36) {
        return None;
    }
    // GNU SHA-1 note: 12-byte ELF header, "GNU\0", then 20 digest bytes.
    Some(unsafe { &*((start + 16) as *const [u8; 20]) })
}

fn identity() {
    text(" build=");
    let Some(id) = build_id() else {
        text("unknown");
        return;
    };
    for &b in id {
        byte(DIGITS[(b >> 4) as usize]);
        byte(DIGITS[(b & 15) as usize]);
    }
}

fn in_text(pc: usize) -> bool {
    (ptr::addr_of!(__text_start) as usize..ptr::addr_of!(__text_end) as usize).contains(&pc)
}

fn halt() -> ! {
    unsafe {
        asm!("cli", "2: hlt", "jmp 2b", options(noreturn, nostack));
    }
}

pub(crate) fn stop_if_fatal() {
    if FATAL.load(Ordering::Acquire) {
        halt();
    }
}

fn begin() {
    crate::interrupt::disable_interrupts();
    if FATAL.swap(true, Ordering::AcqRel) {
        halt();
    }
    text("\r\nKERNEL PANIC");
    identity();
}

#[inline(never)]
fn trace(mut record: store::Record) -> ! {
    let (mut fp, sp): (usize, usize);
    unsafe {
        asm!("mov {}, rbp", "mov {}, rsp", out(reg) fp, out(reg) sp);
    }
    // Only the current, already touched stack page. No page-table lookup,
    // speculative scan, or untrusted unwind metadata on a damaged stack.
    let last = (sp | 4095) - 15;
    // Dump only fixed, numeric breadcrumbs. Never acquire a driver or
    // filesystem lock in a panic, including one caused by allocator failure.
    text(" events=");
    let mut events = record.0[9..21].iter_mut();
    crate::diagnostics::trace::last(12, |word| {
        if let Some(slot) = events.next() { *slot = word; }
        hex(word);
        byte(b',');
    });
    text(" trace=");
    for slot in &mut record.0[21..29] {
        if fp < sp || fp > last || fp % 8 != 0 {
            break;
        }
        let (next, pc): (usize, usize);
        unsafe {
            asm!("mov {next}, [{fp}]", "mov {pc}, [{fp}+8]",
                 fp=in(reg) fp, next=out(reg) next, pc=out(reg) pc, options(readonly, nostack));
        }
        if !in_text(pc) {
            break;
        }
        *slot = pc as u64;
        hex(*slot);
        byte(b' ');
        if next <= fp {
            break;
        }
        fp = next;
    }
    record.publish();
    text("\r\n");
    halt()
}

pub(crate) fn panic(info: &PanicInfo) -> ! {
    let (cs, flags): (u64, u64);
    unsafe {
        asm!("mov {:x}, cs", out(reg) cs);
        asm!("pushfq", "pop {}", out(reg) flags);
    }
    begin();
    text(" rust");
    if let Some(loc) = info.location() {
        text(" at=");
        let file = loc.file().rsplit('/').next().unwrap_or("");
        for b in file.bytes().take(64).filter(u8::is_ascii_graphic) {
            byte(b);
        }
        byte(b':');
        hex(u64::from(loc.line()));
    }
    text(" cs=");
    hex(cs & 0xffff);
    text(" rflags=");
    hex(flags & 0x003f_7fd7);
    trace(store::Record::new(256, info.location().map_or(0, |loc| loc.line().into()), cs, flags, 0))
}

pub(crate) fn exception(f: &InterruptFrame) -> ! {
    begin();
    text(" vector=");
    hex(f.vector);
    text(" error=");
    hex(f.error_code & 0xffff);
    text(" cs=");
    hex(f.cs & 0xffff);
    text(" rflags=");
    hex(f.rflags & 0x003f_7fd7);
    let rip = if in_text(f.rip as usize) {
        text(" rip=");
        hex(f.rip);
        f.rip
    } else { 0 };
    trace(store::Record::new(f.vector, rip, f.cs, f.rflags, f.error_code))
}

pub(crate) fn application(f: &InterruptFrame) {
    text("[runelf] user fault vector=");
    if f.vector >= 10 {
        byte(b'0' + (f.vector / 10) as u8);
    }
    byte(b'0' + (f.vector % 10) as u8);
    identity();
    text(" cpl=");
    hex(f.cs & 3);
    text(" error=");
    hex(f.error_code & 0xffff);
    text("\r\n");
}
