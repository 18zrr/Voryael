//! Unified PS/2 and USB HID keyboard driver.
//!
//! PS/2 scancodes (set 1) arrive on IRQ1; USB boot-protocol reports are fed in
//! from the UHCI driver. Both paths share one modifier state, one key-event
//! queue, and one character queue. The shell and window manager consume key
//! events, while the legacy `read_char` API stays available to userland.

use core::sync::atomic::{AtomicBool, Ordering};

use crate::io::{inb, outb};
use crate::sync::SpinLock;
use crate::timer;

const DATA_PORT: u16 = 0x60;
const STATUS_PORT: u16 = 0x64;

const STATUS_OUTPUT_FULL: u8 = 0x01;
const STATUS_INPUT_FULL: u8 = 0x02;
const STATUS_AUX_DATA: u8 = 0x20;

const CMD_DISABLE_KEYBOARD: u8 = 0xAD;
const CMD_ENABLE_KEYBOARD: u8 = 0xAE;
const KBD_SET_LEDS: u8 = 0xED;

const QUEUE_CAPACITY: usize = 64;
const CHAR_CAPACITY: usize = 128;

const REPEAT_DELAY: u64 = 40; // 400 ms at 100 Hz
const REPEAT_INTERVAL: u64 = 4; // 40 ms at 100 Hz

/// A logical key independent of the device it came from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(u8),
    Enter,
    Backspace,
    Tab,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    F(u8),
    /// Completed press and release of either Super key without another key.
    SuperTap,
}

/// One key transition. `pressed` is false for releases; `repeat` marks a
/// hardware typematic make or a USB software autorepeat.
#[derive(Clone, Copy)]
pub struct KeyEvent {
    pub key: Key,
    pub pressed: bool,
    pub repeat: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub super_key: bool,
    pub caps: bool,
}

#[derive(Clone, Copy, Default)]
struct Modifiers {
    held: u8, // HID modifier bits, combined across both input paths
    caps: bool,
    num: bool,
    scroll: bool,
}

impl Modifiers {
    fn shift(&self) -> bool {
        self.held & 0x22 != 0
    }

    fn ctrl(&self) -> bool {
        self.held & 0x11 != 0
    }

    fn alt(&self) -> bool {
        self.held & 0x44 != 0
    }

    fn leds(&self) -> u8 {
        (self.scroll as u8) | ((self.num as u8) << 1) | ((self.caps as u8) << 2)
    }
}

struct EventBuffer {
    data: [KeyEvent; QUEUE_CAPACITY],
    head: usize,
    tail: usize,
}

const EMPTY_EVENT: KeyEvent = KeyEvent {
    key: Key::Char(0),
    pressed: false,
    repeat: false,
    shift: false,
    ctrl: false,
    alt: false,
    super_key: false,
    caps: false,
};

static EVENTS: SpinLock<EventBuffer> = SpinLock::new(EventBuffer {
    data: [EMPTY_EVENT; QUEUE_CAPACITY],
    head: 0,
    tail: 0,
});

struct CharBuffer {
    data: [u8; CHAR_CAPACITY],
    head: usize,
    tail: usize,
}

static CHARS: SpinLock<CharBuffer> = SpinLock::new(CharBuffer {
    data: [0; CHAR_CAPACITY],
    head: 0,
    tail: 0,
});

#[derive(Clone, Copy)]
struct UsbKeys {
    modifiers: u8,
    keys: [u8; 6],
    ignored_modifiers: u8,
    ignored: [u8; 6],
    repeating: Option<(Key, u8)>,
    repeat_at: u64,
}

impl UsbKeys {
    const EMPTY: Self = Self {
        modifiers: 0, keys: [0; 6], ignored_modifiers: 0, ignored: [0; 6],
        repeating: None, repeat_at: 0,
    };
}

struct Input {
    modifiers: Modifiers,
    ps2_modifiers: u8,
    usb: [UsbKeys; crate::usb::MAX_DEVICES + crate::xhci::SLOTS],
    ps2_keys: [u64; 4], // normal and E0-prefixed set-1 keys, excluding modifiers
    ignored_ps2: [u64; 4],
    ignored_modifiers: u8,
    sleeping: bool,
    super_tap: bool,
    extended: bool,
    skip: u8,
    usb_keyboard: bool,
    ps2_leds: u8,
    leds_pending: bool,
}

const SUPER: u8 = 0x88;

impl Input {
    fn update_modifiers(&mut self) {
        let previous = self.modifiers.held & SUPER;
        let mut held = self.ps2_modifiers & !self.ignored_modifiers;
        let mut super_count = (held & SUPER).count_ones();
        let mut keys_up = self.ps2_keys == self.ignored_ps2;
        for keyboard in &self.usb {
            let active = keyboard.modifiers & !keyboard.ignored_modifiers;
            held |= active;
            super_count += (active & SUPER).count_ones();
            if keys_up && keyboard.keys != [0; 6] {
                keys_up = keyboard.keys.iter().all(|&key| key == 0 || keyboard.ignored.contains(&key));
            }
        }
        self.modifiers.held = held;

        if self.sleeping {
            self.super_tap = false;
        } else if super_count == 0 {
            if core::mem::take(&mut self.super_tap) && keys_up && held == 0 {
                emit(Key::SuperTap, true, false, self.modifiers);
            }
        } else if super_count != 1 || held & !SUPER != 0 || !keys_up {
            self.super_tap = false;
        } else if previous != held {
            // A repeated make/report must never re-arm a consumed chord.
            self.super_tap = previous == 0;
        }
    }
}

static INPUT: SpinLock<Input> = SpinLock::new(Input {
    modifiers: Modifiers {
        held: 0,
        caps: false,
        num: false,
        scroll: false,
    },
    ps2_modifiers: 0,
    usb: [UsbKeys::EMPTY; crate::usb::MAX_DEVICES + crate::xhci::SLOTS],
    ps2_keys: [0; 4],
    ignored_ps2: [0; 4],
    ignored_modifiers: 0,
    sleeping: false,
    super_tap: false,
    extended: false,
    skip: 0,
    usb_keyboard: false,
    ps2_leds: 0,
    leds_pending: false,
});

static INITIALIZED: AtomicBool = AtomicBool::new(false);

fn push_char(byte: u8) {
    let mut buffer = CHARS.lock();
    let next = (buffer.tail + 1) % buffer.data.len();
    if next == buffer.head {
        buffer.head = (buffer.head + 1) % buffer.data.len();
    }
    let tail = buffer.tail;
    buffer.data[tail] = byte;
    buffer.tail = next;
}

fn push_event(event: KeyEvent) {
    let mut buffer = EVENTS.lock();
    let next = (buffer.tail + 1) % buffer.data.len();
    if next == buffer.head {
        buffer.head = (buffer.head + 1) % buffer.data.len();
    }
    let tail = buffer.tail;
    buffer.data[tail] = event;
    buffer.tail = next;
}

fn char_of(key: Key) -> Option<u8> {
    match key {
        Key::Char(byte) => Some(byte),
        Key::Enter => Some(b'\n'),
        Key::Backspace => Some(0x08),
        Key::Tab => Some(b'\t'),
        Key::Escape => Some(0x1B),
        _ => None,
    }
}

#[cfg(feature = "accounts")]
pub(crate) static COLEMAK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn emit(key: Key, pressed: bool, repeat: bool, modifiers: Modifiers) {
    #[cfg(feature = "accounts")]
    let key = if COLEMAK.load(core::sync::atomic::Ordering::Relaxed) {
        const FROM: &[u8] = b"qwertyuiopasdfghjkl;zxcvbnmQWERTYUIOPASDFGHJKL:ZXCVBNM";
        const TO: &[u8] = b"qwfpgjluy;arstdhneiozxcvbkmQWFPGJLUY:ARSTDHNEIOZXCVBKM";
        match key {
            Key::Char(c) => Key::Char(FROM.iter().position(|v| *v==c).map_or(c,|i|TO[i])),
            other => other,
        }
    } else {key};
    let event = KeyEvent {
        key,
        pressed,
        repeat,
        shift: modifiers.shift(),
        ctrl: modifiers.ctrl(),
        alt: modifiers.alt(),
        super_key: modifiers.held & SUPER != 0,
        caps: modifiers.caps,
    };
    push_event(event);
    if pressed {
        if let Some(byte) = char_of(key) {
            push_char(byte);
        }
    }
}

#[inline]
fn shifted(base: u8, shifted_value: u8, shift: bool, caps: bool, letter: bool) -> u8 {
    if shift ^ (caps && letter) {
        shifted_value
    } else {
        base
    }
}

/// Map a PS/2 set-1 make code (without the release bit) to a logical key.
fn scancode_key(code: u8, extended: bool, modifiers: Modifiers, num: bool) -> Option<Key> {
    if extended {
        return match code {
            0x1C => Some(Key::Enter),
            0x35 => Some(Key::Char(b'/')),
            0x47 => Some(Key::Home),
            0x48 => Some(Key::Up),
            0x49 => Some(Key::PageUp),
            0x4B => Some(Key::Left),
            0x4D => Some(Key::Right),
            0x4F => Some(Key::End),
            0x50 => Some(Key::Down),
            0x51 => Some(Key::PageDown),
            0x52 => Some(Key::Insert),
            0x53 => Some(Key::Delete),
            _ => None,
        };
    }

    let shift = modifiers.shift();
    let caps = modifiers.caps;
    let key = match code {
        0x01 => Key::Escape,
        0x02 => Key::Char(shifted(b'1', b'!', shift, caps, false)),
        0x03 => Key::Char(shifted(b'2', b'@', shift, caps, false)),
        0x04 => Key::Char(shifted(b'3', b'#', shift, caps, false)),
        0x05 => Key::Char(shifted(b'4', b'$', shift, caps, false)),
        0x06 => Key::Char(shifted(b'5', b'%', shift, caps, false)),
        0x07 => Key::Char(shifted(b'6', b'^', shift, caps, false)),
        0x08 => Key::Char(shifted(b'7', b'&', shift, caps, false)),
        0x09 => Key::Char(shifted(b'8', b'*', shift, caps, false)),
        0x0A => Key::Char(shifted(b'9', b'(', shift, caps, false)),
        0x0B => Key::Char(shifted(b'0', b')', shift, caps, false)),
        0x0C => Key::Char(shifted(b'-', b'_', shift, caps, false)),
        0x0D => Key::Char(shifted(b'=', b'+', shift, caps, false)),
        0x0E => Key::Backspace,
        0x0F => Key::Tab,
        0x10 => Key::Char(shifted(b'q', b'Q', shift, caps, true)),
        0x11 => Key::Char(shifted(b'w', b'W', shift, caps, true)),
        0x12 => Key::Char(shifted(b'e', b'E', shift, caps, true)),
        0x13 => Key::Char(shifted(b'r', b'R', shift, caps, true)),
        0x14 => Key::Char(shifted(b't', b'T', shift, caps, true)),
        0x15 => Key::Char(shifted(b'y', b'Y', shift, caps, true)),
        0x16 => Key::Char(shifted(b'u', b'U', shift, caps, true)),
        0x17 => Key::Char(shifted(b'i', b'I', shift, caps, true)),
        0x18 => Key::Char(shifted(b'o', b'O', shift, caps, true)),
        0x19 => Key::Char(shifted(b'p', b'P', shift, caps, true)),
        0x1A => Key::Char(shifted(b'[', b'{', shift, caps, false)),
        0x1B => Key::Char(shifted(b']', b'}', shift, caps, false)),
        0x1C => Key::Enter,
        0x1E => Key::Char(shifted(b'a', b'A', shift, caps, true)),
        0x1F => Key::Char(shifted(b's', b'S', shift, caps, true)),
        0x20 => Key::Char(shifted(b'd', b'D', shift, caps, true)),
        0x21 => Key::Char(shifted(b'f', b'F', shift, caps, true)),
        0x22 => Key::Char(shifted(b'g', b'G', shift, caps, true)),
        0x23 => Key::Char(shifted(b'h', b'H', shift, caps, true)),
        0x24 => Key::Char(shifted(b'j', b'J', shift, caps, true)),
        0x25 => Key::Char(shifted(b'k', b'K', shift, caps, true)),
        0x26 => Key::Char(shifted(b'l', b'L', shift, caps, true)),
        0x27 => Key::Char(shifted(b';', b':', shift, caps, false)),
        0x28 => Key::Char(shifted(b'\'', b'"', shift, caps, false)),
        0x29 => Key::Char(shifted(b'`', b'~', shift, caps, false)),
        0x2B => Key::Char(shifted(b'\\', b'|', shift, caps, false)),
        0x2C => Key::Char(shifted(b'z', b'Z', shift, caps, true)),
        0x2D => Key::Char(shifted(b'x', b'X', shift, caps, true)),
        0x2E => Key::Char(shifted(b'c', b'C', shift, caps, true)),
        0x2F => Key::Char(shifted(b'v', b'V', shift, caps, true)),
        0x30 => Key::Char(shifted(b'b', b'B', shift, caps, true)),
        0x31 => Key::Char(shifted(b'n', b'N', shift, caps, true)),
        0x32 => Key::Char(shifted(b'm', b'M', shift, caps, true)),
        0x33 => Key::Char(shifted(b',', b'<', shift, caps, false)),
        0x34 => Key::Char(shifted(b'.', b'>', shift, caps, false)),
        0x35 => Key::Char(shifted(b'/', b'?', shift, caps, false)),
        0x37 => Key::Char(b'*'),
        0x39 => Key::Char(b' '),
        0x3B => Key::F(1),
        0x3C => Key::F(2),
        0x3D => Key::F(3),
        0x3E => Key::F(4),
        0x3F => Key::F(5),
        0x40 => Key::F(6),
        0x41 => Key::F(7),
        0x42 => Key::F(8),
        0x43 => Key::F(9),
        0x44 => Key::F(10),
        0x47 => {
            if num {
                Key::Char(b'7')
            } else {
                Key::Home
            }
        }
        0x48 => {
            if num {
                Key::Char(b'8')
            } else {
                Key::Up
            }
        }
        0x49 => {
            if num {
                Key::Char(b'9')
            } else {
                Key::PageUp
            }
        }
        0x4A => Key::Char(b'-'),
        0x4B => {
            if num {
                Key::Char(b'4')
            } else {
                Key::Left
            }
        }
        0x4C => {
            if num {
                Key::Char(b'5')
            } else {
                Key::Char(0)
            }
        }
        0x4D => {
            if num {
                Key::Char(b'6')
            } else {
                Key::Right
            }
        }
        0x4E => Key::Char(b'+'),
        0x4F => {
            if num {
                Key::Char(b'1')
            } else {
                Key::End
            }
        }
        0x50 => {
            if num {
                Key::Char(b'2')
            } else {
                Key::Down
            }
        }
        0x51 => {
            if num {
                Key::Char(b'3')
            } else {
                Key::PageDown
            }
        }
        0x52 => {
            if num {
                Key::Char(b'0')
            } else {
                Key::Insert
            }
        }
        0x53 => {
            if num {
                Key::Char(b'.')
            } else {
                Key::Delete
            }
        }
        0x57 => Key::F(11),
        0x58 => Key::F(12),
        _ => return None,
    };
    Some(key)
}

fn handle_scancode(code: u8) {
    let mut input = INPUT.lock();

    if input.skip > 0 {
        input.skip -= 1;
        return;
    }
    if code == 0xE0 {
        input.extended = true;
        return;
    }
    if code == 0xE1 {
        // Pause sends a long fixed sequence; ignore its remaining bytes.
        input.super_tap = false;
        input.skip = 5;
        input.extended = false;
        return;
    }
    if code == 0 { // keyboard overrun; no matching break
        input.extended = false;
        return;
    }

    let released = code & 0x80 != 0;
    let code = code & 0x7F;
    let extended = input.extended;
    input.extended = false;

    // Use the HID bit assignments so an idle report from the other keyboard
    // cannot release a modifier still physically held on this one.
    let modifier = match (extended, code) {
        (false, 0x1D) => 0x01,
        (false, 0x2A) => 0x02,
        (false, 0x38) => 0x04,
        (true, 0x5B) => 0x08,
        (true, 0x1D) => 0x10,
        (false, 0x36) => 0x20,
        (true, 0x38) => 0x40,
        (true, 0x5C) => 0x80,
        _ => 0,
    };
    if modifier != 0 {
        if released {
            input.ps2_modifiers &= !modifier;
            input.ignored_modifiers &= !modifier;
        } else {
            input.ps2_modifiers |= modifier;
        }
        input.update_modifiers();
        return;
    }

    let index = usize::from(code) + usize::from(extended) * 128;
    let bit = 1u64 << (index % 64);
    let repeat = !released && input.ps2_keys[index / 64] & bit != 0;
    let ignored = input.ignored_ps2[index / 64] & bit != 0;
    if released {
        input.ps2_keys[index / 64] &= !bit;
        input.ignored_ps2[index / 64] &= !bit;
    } else {
        input.ps2_keys[index / 64] |= bit;
        input.super_tap = false;
    }
    if ignored { return; }
    if input.sleeping {
        if !extended && code == 1 && !released && !repeat {
            emit(Key::Escape, true, false, Modifiers::default());
        }
        return;
    }
    if repeat && matches!(code, 0x3a | 0x45 | 0x46) { return; }
    match (extended, code) {
        (_, 0x3A) if !released => {
            input.modifiers.caps = !input.modifiers.caps;
            input.leds_pending = true;
            return;
        }
        (false, 0x45) if !released => {
            input.modifiers.num = !input.modifiers.num;
            input.leds_pending = true;
            return;
        }
        (false, 0x46) if !released => {
            input.modifiers.scroll = !input.modifiers.scroll;
            input.leds_pending = true;
            return;
        }
        _ => {}
    }

    let Some(key) = scancode_key(code, extended, input.modifiers, input.modifiers.num) else {
        return;
    };
    if key == Key::Char(0) {
        return;
    }

    let modifiers = input.modifiers;
    drop(input);
    emit(key, !released, repeat, modifiers);
}

/// IRQ1 handler: read the scancode and feed the shared state machine.
pub fn irq() {
    let status = unsafe { inb(STATUS_PORT) };
    if status & STATUS_OUTPUT_FULL == 0 {
        return;
    }
    if status & STATUS_AUX_DATA != 0 {
        crate::mouse::irq();
        return;
    }
    let code = unsafe { inb(DATA_PORT) };
    handle_scancode(code);
}

/// Feed a scancode that arrived through a shared controller read.
pub fn inject(code: u8) {
    handle_scancode(code);
}

/// Translate one HID keyboard usage to a logical key.
fn usb_usage_key(usage: u8, modifiers: Modifiers) -> Option<Key> {
    let shift = modifiers.shift();
    let caps = modifiers.caps;
    let key = match usage {
        0x04..=0x1D => {
            let letter = b'a' + (usage - 0x04);
            Key::Char(shifted(letter, letter - 32, shift, caps, true))
        }
        0x1E..=0x26 => {
            let digit = b'1' + (usage - 0x1E);
            let symbol = match digit {
                b'1' => b'!',
                b'2' => b'@',
                b'3' => b'#',
                b'4' => b'$',
                b'5' => b'%',
                b'6' => b'^',
                b'7' => b'&',
                b'8' => b'*',
                b'9' => b'(',
                _ => b')',
            };
            Key::Char(shifted(digit, symbol, shift, caps, false))
        }
        0x27 => Key::Char(shifted(b'0', b')', shift, caps, false)),
        0x28 => Key::Enter,
        0x29 => Key::Escape,
        0x2A => Key::Backspace,
        0x2B => Key::Tab,
        0x2C => Key::Char(b' '),
        0x2D => Key::Char(shifted(b'-', b'_', shift, caps, false)),
        0x2E => Key::Char(shifted(b'=', b'+', shift, caps, false)),
        0x2F => Key::Char(shifted(b'[', b'{', shift, caps, false)),
        0x30 => Key::Char(shifted(b']', b'}', shift, caps, false)),
        0x31 => Key::Char(shifted(b'\\', b'|', shift, caps, false)),
        0x32 => Key::Char(shifted(b'#', b'~', shift, caps, false)),
        0x33 => Key::Char(shifted(b';', b':', shift, caps, false)),
        0x34 => Key::Char(shifted(b'\'', b'"', shift, caps, false)),
        0x35 => Key::Char(shifted(b'`', b'~', shift, caps, false)),
        0x36 => Key::Char(shifted(b',', b'<', shift, caps, false)),
        0x37 => Key::Char(shifted(b'.', b'>', shift, caps, false)),
        0x38 => Key::Char(shifted(b'/', b'?', shift, caps, false)),
        0x3A => Key::F(1),
        0x3B => Key::F(2),
        0x3C => Key::F(3),
        0x3D => Key::F(4),
        0x3E => Key::F(5),
        0x3F => Key::F(6),
        0x40 => Key::F(7),
        0x41 => Key::F(8),
        0x42 => Key::F(9),
        0x43 => Key::F(10),
        0x44 => Key::F(11),
        0x45 => Key::F(12),
        0x49 => Key::Insert,
        0x4A => Key::Home,
        0x4B => Key::PageUp,
        0x4C => Key::Delete,
        0x4D => Key::End,
        0x4E => Key::PageDown,
        0x4F => Key::Right,
        0x50 => Key::Left,
        0x51 => Key::Down,
        0x52 => Key::Up,
        0x54 => Key::Char(b'/'),
        0x55 => Key::Char(b'*'),
        0x56 => Key::Char(b'-'),
        0x57 => Key::Char(b'+'),
        0x58 => Key::Enter,
        0x59..=0x63 => {
            // The keypad shares the same Num Lock state on every device.
            let code = [0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d, 0x47, 0x48, 0x49, 0x52, 0x53]
                [usize::from(usage - 0x59)];
            return scancode_key(code, false, modifiers, modifiers.num)
                .filter(|&key| key != Key::Char(0));
        }
        _ => return None,
    };
    Some(key)
}

/// Feed a HID boot-keyboard report (`modifiers`, reserved, six usages).
pub fn usb_report(index: usize, report: &[u8], length: usize) {
    crate::interrupt::without_interrupts(|| usb_report_inner(index, report, length));
}

fn usb_report_inner(index: usize, report: &[u8], length: usize) {
    // ErrorRollOver / POSTFail / ErrorUndefined are not releases. In
    // particular, they must not re-arm an ignored key across a lock.
    if length < 8 || report.len() < 8 || report[2..8].iter().any(|k| (1..=3).contains(k)) {
        return;
    }
    let mut input = INPUT.lock();
    input.usb_keyboard = true;
    INITIALIZED.store(true, Ordering::Release);

    let keyboard = &mut input.usb[index];
    let previous = keyboard.keys;
    keyboard.keys.copy_from_slice(&report[2..8]);
    keyboard.modifiers = report[0];
    keyboard.ignored_modifiers &= keyboard.modifiers;
    let keys = keyboard.keys;
    for key in &mut keyboard.ignored {
        if !keys.contains(key) { *key = 0; }
    }
    let ignored = keyboard.ignored;
    input.update_modifiers();
    if input.sleeping {
        if keys.contains(&0x29) && !previous.contains(&0x29) {
            emit(Key::Escape, true, false, Modifiers::default());
        }
        return;
    }

    for usage in [0x39, 0x53, 0x47] {
        if keys.contains(&usage) && !previous.contains(&usage) {
            match usage {
                0x39 => input.modifiers.caps = !input.modifiers.caps,
                0x53 => input.modifiers.num = !input.modifiers.num,
                _ => input.modifiers.scroll = !input.modifiers.scroll,
            }
            input.leds_pending = true;
        }
    }
    let modifiers = input.modifiers;
    let mut held: Option<(Key, u8)> = None;
    for (i, &usage) in keys.iter().enumerate() {
        if usage == 0 || ignored.contains(&usage) || keys[..i].contains(&usage) {
            continue;
        }
        if !previous.contains(&usage) {
            if let Some(key) = usb_usage_key(usage, modifiers) {
                emit(key, true, false, modifiers);
            }
        }
        if held.is_none() {
            if let Some(key) = usb_usage_key(usage, modifiers) {
                if char_of(key).is_some() || matches!(key, Key::Up | Key::Down | Key::Left | Key::Right | Key::Home | Key::End | Key::PageUp | Key::PageDown | Key::Delete | Key::Insert) {
                    held = Some((key, usage));
                }
            }
        }
    }

    let keyboard = &mut input.usb[index];
    if let Some((key, usage)) = held {
        if keyboard.repeating.map(|(_, held_usage)| held_usage) != Some(usage) {
            keyboard.repeating = Some((key, usage));
            keyboard.repeat_at = timer::ticks().saturating_add(REPEAT_DELAY);
        }
    } else {
        keyboard.repeating = None;
    }
}

/// Forget held keys on detach without synthesizing a standalone key tap.
pub fn usb_disconnected(index: usize) {
    crate::interrupt::without_interrupts(|| {
        let mut input = INPUT.lock();
        if input.usb[index].modifiers & SUPER != 0 {
            input.super_tap = false;
        }
        input.usb[index] = UsbKeys::EMPTY;
        input.update_modifiers();
    });
}

/// Periodic work: USB software autorepeat and PS/2 lock LEDs.
pub fn poll() {
    crate::interrupt::without_interrupts(poll_inner);
}

fn poll_inner() {
    let mut input = INPUT.lock();
    let now = timer::ticks();
    let modifiers = input.modifiers;
    for keyboard in &mut input.usb {
        if let Some((key, _)) = keyboard.repeating {
            if now >= keyboard.repeat_at {
                keyboard.repeat_at = now.saturating_add(REPEAT_INTERVAL);
                emit(key, true, true, modifiers);
            }
        }
    }

    let desired = input.modifiers.leds();
    let send = input.leds_pending || desired != input.ps2_leds;
    if send {
        input.leds_pending = false;
        input.ps2_leds = desired;
        drop(input);
        send_ps2_leds(desired);
        return;
    }
}

fn wait_input() -> bool {
    for _ in 0..100_000 {
        if unsafe { inb(STATUS_PORT) } & STATUS_INPUT_FULL == 0 {
            return true;
        }
    }
    false
}

fn wait_output() -> Option<u8> {
    for _ in 0..100_000 {
        let status = unsafe { inb(STATUS_PORT) };
        if status & STATUS_OUTPUT_FULL != 0 {
            if status & STATUS_AUX_DATA != 0 {
                crate::mouse::irq();
                continue;
            }
            return Some(unsafe { inb(DATA_PORT) });
        }
    }
    None
}

fn drain_ack() -> bool {
    for _ in 0..8 {
        match wait_output() {
            Some(0xFA) => return true,
            Some(0xFE) => return false,
            Some(code) => handle_scancode(code),
            None => return false,
        }
    }
    false
}

/// Program the PS/2 keyboard LED byte (bit 0 scroll, bit 1 num, bit 2 caps).
/// The keyboard is briefly disabled so the command bytes cannot interleave
/// with ordinary keystrokes.
fn send_ps2_leds(mask: u8) {
    crate::interrupt::without_interrupts(|| {
        if unsafe { inb(STATUS_PORT) } == 0xFF {
            return;
        }
        if !wait_input() {
            return;
        }
        unsafe { outb(STATUS_PORT, CMD_DISABLE_KEYBOARD) };
        if wait_input() {
            unsafe { outb(DATA_PORT, KBD_SET_LEDS) };
        }
        if drain_ack() && wait_input() {
            unsafe { outb(DATA_PORT, mask) };
            let _ = drain_ack();
        }
        if wait_input() {
            unsafe { outb(STATUS_PORT, CMD_ENABLE_KEYBOARD) };
        }
    });
}

/// Check for queued input during the final masked readiness check.
pub(crate) fn pending() -> bool {
    EVENTS.with_irqs_masked(|buffer| buffer.head != buffer.tail)
}

/// Return the next key event, if any.
pub fn take_event() -> Option<KeyEvent> {
    crate::interrupt::without_interrupts(|| {
        let mut buffer = EVENTS.lock();
        if buffer.head == buffer.tail {
            return None;
        }
        let event = buffer.data[buffer.head];
        buffer.head = (buffer.head + 1) % buffer.data.len();
        Some(event)
    })
}

/// The desktop owns the event queue. While a foreground job holds input,
/// ordinary keys stay queued until a program requests one. A busy program
/// cannot veto lock or cancellation by refusing to read its keyboard.
#[cfg(feature = "installed-system")]
pub(crate) fn foreground_event(read: bool) -> Option<KeyEvent> {
    crate::interrupt::without_interrupts(|| {
        let mut buffer = EVENTS.lock();
        let mut next = buffer.head;
        let mut first = None;
        while next != buffer.tail {
            let e = buffer.data[next];
            next = (next + 1) % buffer.data.len();
            if !e.pressed { continue; }
            if (e.super_key && matches!(e.key, Key::Char(b'l' | b'L')))
                || (e.ctrl && e.alt && e.key == Key::Escape) {
                buffer.head = buffer.tail;
                return Some(e);
            }
            if first.is_none() { first = Some((next, e)); }
        }
        if first.is_none() { buffer.head = buffer.tail; }
        if !read { return None; }
        let (next, e) = first?;
        buffer.head = next;
        Some(e)
    })
}

/// Return the next buffered character for the legacy syscall interface.
pub fn read_char() -> Option<u8> {
    crate::interrupt::without_interrupts(|| {
        let mut buffer = CHARS.lock();
        if buffer.head == buffer.tail {
            return None;
        }
        let value = buffer.data[buffer.head];
        buffer.head = (buffer.head + 1) % buffer.data.len();
        Some(value)
    })
}

/// Start a fresh input context. Keep the physical state until each key
/// is released: clearing it would turn the next report into a new press.
pub fn flush() {
    isolate(false);
}

pub(crate) fn isolate(sleeping: bool) {
    crate::interrupt::without_interrupts(|| {
        let mut input = INPUT.lock();
        input.sleeping = sleeping;
        input.super_tap = false;
        input.ignored_ps2 = input.ps2_keys;
        input.ignored_modifiers = input.ps2_modifiers;
        input.modifiers.held = 0;
        for keyboard in &mut input.usb {
            keyboard.ignored = keyboard.keys;
            keyboard.ignored_modifiers = keyboard.modifiers;
            keyboard.repeating = None;
            keyboard.repeat_at = 0;
        }
        drop(input);
        let mut events = EVENTS.lock();
        events.data.fill(EMPTY_EVENT);
        events.head = events.tail;
        let mut chars = CHARS.lock();
        chars.data.fill(0);
        chars.head = chars.tail;
    });
}

/// USB HID output report: Num, Caps and Scroll (the PS/2 order differs).
pub fn led_mask() -> u8 {
    crate::interrupt::without_interrupts(|| {
        let m = INPUT.lock().modifiers;
        (m.num as u8) | ((m.caps as u8) << 1) | ((m.scroll as u8) << 2)
    })
}

/// Whether a USB keyboard has delivered at least one report.
pub fn usb_present() -> bool {
    crate::interrupt::without_interrupts(|| INPUT.lock().usb_keyboard)
}

/// Mark a USB HID keyboard as enumerated, before its first report arrives.
pub(crate) fn set_usb_present(present:bool) {
    crate::interrupt::without_interrupts(|| {
        INPUT.lock().usb_keyboard = present;
    });
}

/// Whether the keyboard subsystem has been initialised.
pub fn present() -> bool {
    INITIALIZED.load(Ordering::Acquire)
}

/// Human-readable keyboard source for the Settings and Monitor windows.
pub fn source() -> &'static str {
    if usb_present() {
        "PS/2 + USB HID"
    } else {
        "PS/2 scancode set 1"
    }
}

/// Mark the keyboard subsystem ready. PS/2 is always assumed available.
pub fn init() {
    INITIALIZED.store(true, Ordering::Release);
}
