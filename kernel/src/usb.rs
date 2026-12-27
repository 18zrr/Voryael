//! USB host controller (UHCI) support for HID keyboards and mice.
//!
//! The driver resets and enumerates both root ports, keeps one interrupt queue
//! head per device, and polls the shared interrupt chain from the shell loop.
//! Mice are upgraded to the report protocol when their report descriptor parses,
//! which unlocks wheels and side buttons; keyboards use the HID boot protocol.
//! Port connect-change bits are serviced on every active poll. In S0 standby
//! a completed transfer or the periodic controller check triggers a full poll.

use core::sync::atomic::{fence, AtomicU8, Ordering};

use crate::diagnostics;
use crate::io::{inl, inw, outb, outl, outw};
use crate::pci::{
    self,
    device::{wait, Function, Identity, Result},
    dma::DmaBuffer,
};
use crate::{sync::SpinLock, timer};
pub(crate) mod descriptors;
mod schedule;
pub(crate) use schedule::MAX_DEVICES;
use schedule::*;

const USBCMD: u16 = 0x00;
const USBSTS: u16 = 0x02;
const USBINTR: u16 = 0x04;
const FRNUM: u16 = 0x06;
const FRBASEADD: u16 = 0x08;
const SOFMOD: u16 = 0x0C;
const PORTSC1: u16 = 0x10;
const PORTSC2: u16 = 0x12;
const PORTS: [u16; 2] = [PORTSC1, PORTSC2];

const CMD_RUN: u16 = 1 << 0;
const CMD_HCRESET: u16 = 1 << 1;

const STS_HCH: u16 = 1 << 5;
const STS_FATAL: u16 = (1 << 3) | (1 << 4);

const PORT_CCS: u16 = 1 << 0;
const PORT_CSC: u16 = 1 << 1;
const PORT_PED: u16 = 1 << 2;
const PORT_PEDC: u16 = 1 << 3;
const PORT_LSDA: u16 = 1 << 8;
const PORT_PR: u16 = 1 << 9;
const PORT_RWC: u16 = PORT_CSC | PORT_PEDC;

const TD_TERMINATE: u32 = 1;
const TD_DEPTH: u32 = 1 << 2;
const TD_ACTIVE: u32 = 1 << 23;
const TD_LOW_SPEED: u32 = 1 << 26;
const TD_NAK: u32 = 1 << 19;
const TD_ERROR: u32 = (1 << 17) | (1 << 18) | (1 << 20) | (1 << 21) | (1 << 22);
const TD_ACTUAL_LEN: u32 = 0x7FF;
const TD_ERROR_COUNTER: u32 = 3 << 27;

const PID_IN: u32 = 0x69;
const PID_OUT: u32 = 0xE1;
const PID_SETUP: u32 = 0x2D;

const MAX_INTERFACES: usize = 4;

// Only the BSP boot/desktop owner submits work. Transfer the owner out of
// the lock while waiting for ports and control transfers; presence queries
// never borrow controller or DMA state (including from the xHCI driver).
static HOST: SpinLock<Option<Host>> = SpinLock::new(None);
static QUARANTINE: SpinLock<Option<DmaBuffer>> = SpinLock::new(None);
static PRESENT: AtomicU8 = AtomicU8::new(0);
const KEYBOARD: u8 = 1;
const MOUSE: u8 = 2;

struct Host {
    endpoint: Identity,
    base: u16,
    dma: DmaBuffer,
    schedule: Schedule,
    devices: [UsbDevice; MAX_DEVICES],
    next_address: u8,
    data: [u8; MAX_DATA],
    failed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeviceKind {
    Keyboard,
    Mouse,
}

struct UsbDevice {
    used: bool,
    kind: DeviceKind,
    port: u8,
    address: u8,
    endpoint: u8,
    interface: u8,
    max_packet: usize,
    interval: u8,
    low_speed: bool,
    toggle: bool,
    consumed: usize,
    pending_error: bool,
    reports: u32,
    report_protocol: bool,
    layout: voryael_hid::MouseLayout,
    last_leds: u8,
}

impl UsbDevice {
    const fn new() -> Self {
        UsbDevice {
            used: false,
            kind: DeviceKind::Mouse,
            port: 0,
            address: 0,
            endpoint: 0,
            interface: 0,
            max_packet: 0,
            interval: 0,
            low_speed: false,
            toggle: false,
            consumed: 0,
            pending_error: false,
            reports: 0,
            report_protocol: false,
            layout: voryael_hid::MouseLayout {
                report_id: 0,
                has_report_id: false,
                buttons: 0,
                button_offset: 0,
                x: voryael_hid::Field {
                    offset: 0,
                    size: 0,
                    signed: false,
                },
                y: voryael_hid::Field {
                    offset: 0,
                    size: 0,
                    signed: false,
                },
                wheel: voryael_hid::Field {
                    offset: 0,
                    size: 0,
                    signed: false,
                },
                pan: voryael_hid::Field {
                    offset: 0,
                    size: 0,
                    signed: false,
                },
            },
            last_leds: 0,
        }
    }
}

fn class_name(prog_if: u8) -> &'static str {
    match prog_if {
        0x00 => "UHCI",
        0x10 => "OHCI",
        0x20 => "EHCI",
        0x30 => "xHCI",
        _ => "unknown",
    }
}

fn wait_ticks(count: u64) {
    let start = timer::ticks();
    while timer::ticks().wrapping_sub(start) < count {
        crate::task::idle_until_event(|| timer::ticks().wrapping_sub(start) >= count);
    }
}

/// Claim the first supported root controller. Never enable bus mastering
/// on an ignored function or before checking the complete DMA schedule.
pub fn detect() {
    let mut count = 0u32;
    let mut chosen = None;
    pci::enumerate(|bus, slot, function, ids, class| {
        if bus != 0 || class >> 16 != 0x0c03 {
            return;
        }
        count += 1;
        let kind = (class >> 8) as u8;
        diagnostics::record(
            format_args!(
                "[usb] controller {slot:#x}.{function:#x} {}\n",
                class_name(kind)
            ),
            false,
        );
        if kind != 0 {
            return;
        }
        let dev = Function(bus, slot, function);
        let Some(endpoint) = Identity::read(dev) else {
            return;
        };
        if endpoint.ids != ids
            || endpoint.class != class
            || !matches!(ids, 0x7020_8086 | 0x7112_8086)
        {
            return;
        }
        // Even a second supported controller can still be fetching its
        // firmware frame list. Fence it without assigning another schedule.
        if !endpoint.drain() {
            diagnostics::println("[usb] UHCI PCI drain failed");
            return;
        }
        if chosen.is_some() || QUARANTINE.lock().is_some() {
            diagnostics::println("[usb] extra UHCI controller ignored");
            return;
        }
        match Host::prepare(endpoint) {
            Ok(mut host) => {
                if host.start() {
                    diagnostics::println("[usb] UHCI controller running");
                    chosen = Some(host);
                } else {
                    diagnostics::println("[usb] UHCI start failed");
                    host.retire();
                }
            }
            Err(e) => diagnostics::record(format_args!("[usb] UHCI: {e}\n"), false),
        }
    });
    diagnostics::record(format_args!("[usb] controllers found: {count:#x}\n"), false);
    if let Some(host) = chosen {
        host.service(true);
    }
}

impl Host {
    fn prepare(endpoint: Identity) -> Result<Self> {
        let dev = endpoint.function;
        dev.power_up()?;
        let base = window(endpoint.bars[4], endpoint.port_mask(4)?).ok_or("invalid I/O BAR4")?;
        if !crate::acpi::permits_io(base, 32) {
            return Err("PM register overlap");
        }
        let mut alias = false;
        pci::enumerate(|b, s, f, _, _| {
            let Some(other) = Identity::read(Function(b, s, f)) else {
                return;
            };
            if other.function == dev {
                return;
            }
            alias |= other.port_conflict(base, 32);
        });
        if alias || !endpoint.present() {
            return Err("I/O assignment unavailable");
        }
        dev.enable_io(false)?;
        if !endpoint.io_enabled() {
            return Err("I/O decode disabled");
        }
        let Function(b, s, f) = dev;
        pci::write16(b, s, f, 0xc0, 0x8f00); // USBLEGSUP: W1C, PIRQ and SMI off.
        if pci::read16(b, s, f, 0xc0) & !(0x5040 | 0x8f00) != 0 {
            return Err("legacy handoff failed");
        }
        if !Self::reset(endpoint, base) {
            return Err("reset timeout");
        }
        let dma = DmaBuffer::below_4g(dev, BYTES).ok_or("no 32-bit DMA schedule")?;
        let schedule = Schedule::new(dma.phys()).ok_or("DMA address overflow")?;
        diagnostics::record(
            format_args!(
                "[usb] UHCI io={base:#x} schedule={:#x} bytes={BYTES}\n",
                dma.phys()
            ),
            false,
        );
        Ok(Self {
            endpoint,
            base,
            dma,
            schedule,
            next_address: 1,
            data: [0; MAX_DATA],
            devices: [const { UsbDevice::new() }; MAX_DEVICES],
            failed: false,
        })
    }

    fn halt(endpoint: Identity, base: u16) -> bool {
        if !endpoint.io_enabled() {
            return false;
        }
        // SAFETY: the live BAR4 identity matches the qualified port bank.
        unsafe {
            outw(base + USBINTR, 0);
            outw(base + USBCMD, 0);
            wait(10, || {
                let status = inw(base + USBSTS);
                status != u16::MAX && status & STS_HCH != 0 && inw(base + USBCMD) & CMD_RUN == 0
            })
            .is_ok()
        }
    }

    fn reset(endpoint: Identity, base: u16) -> bool {
        if !Self::halt(endpoint, base) {
            return false;
        }
        unsafe {
            outw(base + USBCMD, CMD_HCRESET);
            wait(20, || {
                let status = inw(base + USBSTS);
                inw(base + USBCMD) & (CMD_RUN | CMD_HCRESET) == 0
                    && status != u16::MAX
                    && status & STS_HCH != 0
            })
            .is_ok()
        }
    }

    fn start(&mut self) -> bool {
        let control = self.schedule.address(CONTROL) | 2;
        for i in 0..1024 {
            self.dma.write(i * 4, control);
        }
        for offset in core::iter::once(CONTROL).chain((0..MAX_DEVICES).map(head)) {
            self.dma.write(offset, TD_TERMINATE);
            self.dma.write(offset + 4, TD_TERMINATE);
        }
        if !self.endpoint.io_enabled() {
            return false;
        }
        let base = self.base;
        let list = self.schedule.address(0);
        fence(Ordering::Release);
        unsafe {
            outw(base + USBINTR, 0);
            outw(base + USBSTS, 0x1f);
            outw(base + FRNUM, 0);
            outl(base + FRBASEADD, list);
            outb(base + SOFMOD, 0x40);
            if inl(base + FRBASEADD) != list {
                return false;
            }
        }
        self.endpoint.function.enable_io(true).is_ok() && self.run()
    }

    fn run(&mut self) -> bool {
        fence(Ordering::Release);
        let ok = self.endpoint.io_mastering()
            && unsafe {
                outw(self.base + USBCMD, CMD_RUN);
                wait(10, || {
                    inw(self.base + USBCMD) & CMD_RUN != 0
                        && inw(self.base + USBSTS) & (STS_FATAL | STS_HCH) == 0
                })
                .is_ok()
            };
        self.failed |= !ok;
        ok
    }

    fn retire(mut self) {
        for i in 0..MAX_DEVICES {
            self.remove(i);
        }
        PRESENT.store(0, Ordering::Release);
        refresh_presence();
        let reset = Self::reset(self.endpoint, self.base);
        let drained = self.endpoint.drain();
        if reset && drained {
            drop(self.dma);
            diagnostics::serial_puts("[usb] UHCI stopped, DMA retired\n");
        } else {
            *QUARANTINE.lock() = Some(self.dma);
            diagnostics::serial_puts("[usb] UHCI stop uncertain; DMA retained\n");
        }
    }
}

/// Clear write-1-to-clear port bits, preserving the rest.
unsafe fn port_set(base: u16, port: u16, bits: u16) {
    let mut status = inw(base + port);
    status |= bits;
    status &= !PORT_RWC;
    outw(base + port, status);
}

unsafe fn port_clr(base: u16, port: u16, bits: u16) {
    let mut status = inw(base + port);
    status &= !PORT_RWC;
    status &= !bits;
    status |= PORT_RWC & bits;
    outw(base + port, status);
}

/// Reset a root port and wait for it to enable.
unsafe fn reset_port(base: u16, port: u16) -> Option<u16> {
    let status = inw(base + port);
    if status & (PORT_CCS | PORT_CSC) != PORT_CCS {
        return None;
    }

    port_set(base, port, PORT_PR);
    wait_ticks(5); // 50 ms reset
    port_clr(base, port, PORT_PR);
    wait_ticks(2); // 20 ms recovery

    let mut status = inw(base + port);
    for _ in 0..10 {
        if status & (PORT_CCS | PORT_CSC) != PORT_CCS {
            return None;
        }
        if status & PORT_PEDC != 0 {
            port_clr(base, port, PORT_PEDC);
        }
        if status & PORT_PED != 0 {
            return Some(status);
        }
        // Some controllers need the port enabled explicitly after reset.
        port_set(base, port, PORT_PED);
        wait_ticks(1);
        status = inw(base + port);
    }

    if status & (PORT_CCS | PORT_CSC | PORT_PED) == PORT_CCS | PORT_PED {
        Some(status)
    } else {
        diagnostics::puts("[usb] port reset did not enable, status=");
        diagnostics::put_hex(status as u64);
        diagnostics::puts("\n");
        None
    }
}

impl Host {
    fn init_td(
        &self,
        td: usize,
        pid: u32,
        address: u8,
        endpoint: u8,
        toggle: bool,
        length: usize,
        buffer: usize,
        low_speed: bool,
    ) {
        let encoded_length = (length as u32).wrapping_sub(1) & TD_ACTUAL_LEN;
        self.dma.write(td, TD_TERMINATE);
        self.dma.write(
            td + 8,
            pid | ((address as u32) << 8)
                | ((endpoint as u32) << 15)
                | ((toggle as u32) << 19)
                | (encoded_length << 21),
        );
        self.dma.write(td + 12, self.schedule.address(buffer));
        fence(Ordering::Release);
        self.dma.write(
            td + 4,
            TD_ERROR_COUNTER | TD_ACTIVE | if low_speed { TD_LOW_SPEED } else { 0 },
        );
    }

    /// Endpoint zero uses a private DMA buffer. Parse only the completed
    /// transfer snapshot, never a descriptor still accessible to the device.
    fn control_transfer(
        &mut self,
        address: u8,
        low_speed: bool,
        setup: &[u8; 8],
        data_in: bool,
        data_len: usize,
        ep0_max: usize,
    ) -> Option<usize> {
        if self.failed || data_len > MAX_DATA || !matches!(ep0_max, 8 | 16 | 32 | 64) {
            return None;
        }
        if !self.endpoint.io_mastering() {
            self.failed = true;
            return None;
        }
        self.dma.store(SETUP, setup);
        if !data_in {
            self.dma.store(DATA, &self.data[..data_len]);
        }
        let last = 1 + data_len.div_ceil(ep0_max);
        self.init_td(
            transfer(0),
            PID_SETUP,
            address,
            0,
            false,
            8,
            SETUP,
            low_speed,
        );
        for i in 1..last {
            let offset = (i - 1) * ep0_max;
            self.init_td(
                transfer(i),
                if data_in { PID_IN } else { PID_OUT },
                address,
                0,
                i & 1 != 0,
                (data_len - offset).min(ep0_max),
                DATA + offset,
                low_speed,
            );
        }
        let status_pid = if data_in { PID_OUT } else { PID_IN };
        self.init_td(
            transfer(last),
            status_pid,
            address,
            0,
            true,
            0,
            STATUS,
            low_speed,
        );
        for i in 0..last {
            self.dma.write(
                transfer(i),
                self.schedule.address(transfer(i + 1)) | TD_DEPTH,
            );
        }
        fence(Ordering::Release);
        self.dma
            .write(CONTROL + 4, self.schedule.address(transfer(0)));

        // The controller writes TD status *before* advancing the queue head.
        // Reusing the chain in that window loses the next SETUP transaction.
        let status = |i| self.dma.read::<u32>(transfer(i) + 4);
        let complete = wait(200, || {
            self.dma.read::<u32>(CONTROL + 4) & TD_TERMINATE != 0
                || (0..=last).any(|i| {
                    let s = status(i);
                    s & TD_ACTIVE == 0 && s & TD_ERROR != 0
                })
        })
        .is_ok();
        fence(Ordering::Acquire);
        if !complete
            || self.dma.read::<u32>(CONTROL + 4) & TD_TERMINATE == 0
            || (0..=last).any(|i| status(i) & (TD_ACTIVE | TD_ERROR) != 0)
        {
            diagnostics::record(
                format_args!("[usb] control transfer failed status={:#x}\n", status(last)),
                false,
            );
            // A stall may leave the QH pointing at a live chain. Halt the
            // schedule before unlinking, including for optional HID requests.
            if Self::halt(self.endpoint, self.base) {
                self.dma.write(CONTROL + 4, TD_TERMINATE);
                self.run();
            } else {
                self.failed = true;
            }
            return None;
        }
        let actual_len = |i| (status(i).wrapping_add(1) & TD_ACTUAL_LEN) as usize;
        if actual_len(0) != 8 || actual_len(last) != 0 {
            return None;
        }
        let mut actual = 0;
        for i in 1..last {
            let count = actual_len(i);
            let expected = ep0_max.min(data_len - actual);
            if count > expected || (!data_in && count != expected) {
                return None;
            }
            actual += count;
            if count < expected {
                break;
            }
        }
        if data_in {
            self.dma.load(DATA, &mut self.data[..actual]);
        }
        Some(actual)
    }

    fn get_descriptor(
        &mut self,
        address: u8,
        low_speed: bool,
        kind: u8,
        length: usize,
        ep0_max: usize,
    ) -> Option<usize> {
        // wValue holds the descriptor type in the high byte and the descriptor
        // index in the low byte.
        let setup = [
            0x80,
            0x06,
            0x00,
            kind,
            0x00,
            0x00,
            (length & 0xFF) as u8,
            ((length >> 8) & 0xFF) as u8,
        ];
        self.control_transfer(address, low_speed, &setup, true, length, ep0_max)
    }

    fn get_report_descriptor(
        &mut self,
        address: u8,
        low_speed: bool,
        interface: u8,
        length: usize,
        ep0_max: usize,
    ) -> Option<usize> {
        let setup = [
            0x81,
            0x06,
            0x00,
            0x22,
            interface,
            0x00,
            (length & 0xFF) as u8,
            ((length >> 8) & 0xFF) as u8,
        ];
        self.control_transfer(address, low_speed, &setup, true, length, ep0_max)
    }

    fn set_address(&mut self, address: u8, low_speed: bool, ep0_max: usize) -> bool {
        let setup = [0x00, 0x05, address, 0x00, 0x00, 0x00, 0x00, 0x00];
        self.control_transfer(0, low_speed, &setup, false, 0, ep0_max)
            .is_some()
    }

    fn set_configuration(
        &mut self,
        address: u8,
        low_speed: bool,
        value: u8,
        ep0_max: usize,
    ) -> bool {
        let setup = [0x00, 0x09, value, 0x00, 0x00, 0x00, 0x00, 0x00];
        self.control_transfer(address, low_speed, &setup, false, 0, ep0_max)
            .is_some()
    }

    fn hid_request(
        &mut self,
        address: u8,
        low_speed: bool,
        interface: u8,
        request: u8,
        value: u16,
        ep0_max: usize,
    ) -> bool {
        let setup = [
            0x21,
            request,
            (value & 0xFF) as u8,
            ((value >> 8) & 0xFF) as u8,
            interface,
            0x00,
            0x00,
            0x00,
        ];
        self.control_transfer(address, low_speed, &setup, false, 0, ep0_max)
            .is_some()
    }

    /// SET_REPORT(Output) with a one-byte LED bitmap for a boot keyboard.
    fn set_keyboard_leds(
        &mut self,
        address: u8,
        low_speed: bool,
        interface: u8,
        mask: u8,
        ep0_max: usize,
    ) -> bool {
        self.data[0] = mask;
        let setup = [0x21, 0x09, 0x00, 0x02, interface, 0x00, 0x01, 0x00];
        self.control_transfer(address, low_speed, &setup, false, 1, ep0_max)
            .is_some()
    }
}

#[derive(Clone, Copy)]
struct InterfaceInfo {
    number: u8,
    protocol: u8,
    boot: bool,
    report_len: usize,
    endpoint: u8,
    max_packet: usize,
    interval: u8,
    hid: bool,
}

impl InterfaceInfo {
    const fn new() -> Self {
        InterfaceInfo {
            number: 0,
            protocol: 0,
            boot: false,
            report_len: 0,
            endpoint: 0,
            max_packet: 0,
            interval: 0,
            hid: false,
        }
    }

    fn valid(&self) -> bool {
        self.hid && self.endpoint != 0 && self.max_packet != 0
    }
}

impl Host {
    fn allocate_address(&mut self) -> Option<u8> {
        for _ in 0..127 {
            let address = self.next_address;
            self.next_address = address % 127 + 1;
            if !self.devices.iter().any(|d| d.used && d.address == address) {
                return Some(address);
            }
        }
        None
    }

    fn remove(&mut self, index: usize) {
        let d = &mut self.devices[index];
        if !d.used {
            return;
        }
        match d.kind {
            DeviceKind::Keyboard => crate::keyboard::usb_disconnected(index),
            DeviceKind::Mouse => crate::mouse::usb_disconnected(index),
        }
        d.used = false;
    }

    fn remove_devices_on_port(&mut self, port: usize) {
        let mut removed = false;
        for index in 0..MAX_DEVICES {
            let device = &self.devices[index];
            if device.used && device.port as usize == port {
                self.remove(index);
                removed = true;
            }
        }
        if removed {
            diagnostics::record(
                format_args!("[usb] device removed from port {port}\n"),
                false,
            );
            self.rebuild_interrupt_chain();
        }
    }

    fn rebuild_interrupt_chain(&mut self) -> bool {
        // Stop the controller while the queue-head chain is edited so a frame
        // cannot walk a half-written link.
        if self.failed || !Self::halt(self.endpoint, self.base) {
            self.failed = true;
            return false;
        }
        let mut first = TD_TERMINATE;
        for index in (0..MAX_DEVICES).rev() {
            let qh = head(index);
            if self.devices[index].used {
                // Preserve each active descriptor while editing horizontal links.
                self.dma.write(qh, first);
                first = self.schedule.address(qh) | 2;
            } else {
                self.dma.write(qh, TD_TERMINATE);
                self.dma.write(qh + 4, TD_TERMINATE);
            }
        }
        self.dma.write(CONTROL, first);
        self.run()
    }

    /// Queue a finite batch so the host can collect input during a long
    /// render or disk wait. Breadth-first links give every other endpoint
    /// time on each frame. Never recycle part of a live chain.
    fn arm_device(&mut self, index: usize) {
        let device = &self.devices[index];
        if self.failed || !device.used {
            return;
        }
        for n in 0..HID_DEPTH {
            let td = interrupt(index, n);
            self.init_td(
                td,
                PID_IN,
                device.address,
                device.endpoint,
                device.toggle ^ (n & 1 != 0),
                device.max_packet,
                schedule::report(index, n),
                device.low_speed,
            );
            if n + 1 < HID_DEPTH {
                self.dma
                    .write(td, self.schedule.address(interrupt(index, n + 1)));
            }
        }
        self.devices[index].consumed = 0;
        fence(Ordering::Release);
        self.dma
            .write(head(index) + 4, self.schedule.address(interrupt(index, 0)));
    }

    fn enqueue_device(
        &mut self,
        port: usize,
        address: u8,
        endpoint: u8,
        interface: u8,
        max_packet: usize,
        interval: u8,
        low_speed: bool,
        kind: DeviceKind,
        report_protocol: bool,
        layout: voryael_hid::MouseLayout,
    ) -> bool {
        if self.failed {
            return false;
        }
        let slot = self.devices.iter().position(|d| !d.used);
        let Some(slot) = slot else {
            diagnostics::println("[usb] no free device slot");
            return false;
        };

        let leds = crate::keyboard::led_mask();
        let device = &mut self.devices[slot];
        device.used = true;
        device.kind = kind;
        device.port = port as u8;
        device.address = address;
        device.endpoint = endpoint;
        device.interface = interface;
        device.max_packet = max_packet.clamp(1, 16);
        device.interval = interval;
        device.low_speed = low_speed;
        device.toggle = false;
        device.pending_error = false;
        device.reports = 0;
        device.report_protocol = report_protocol;
        device.layout = layout;
        device.last_leds = leds;

        self.arm_device(slot);
        if !self.rebuild_interrupt_chain() {
            return false;
        }
        if kind == DeviceKind::Keyboard {
            let _ = self.set_keyboard_leds(address, low_speed, interface, leds, 8);
            if self.failed {
                return false;
            }
        }

        diagnostics::puts("[usb] HID ");
        diagnostics::puts(match kind {
            DeviceKind::Mouse => "mouse",
            DeviceKind::Keyboard => "keyboard",
        });
        diagnostics::puts(" ready ep=");
        diagnostics::put_hex((0x80 | endpoint) as u64);
        diagnostics::puts(" packet=");
        diagnostics::put_dec(self.devices[slot].max_packet as u64);
        diagnostics::puts(" interval=");
        diagnostics::put_dec(interval as u64);
        diagnostics::puts(" addr=");
        diagnostics::put_dec(address as u64);
        diagnostics::puts(" protocol=");
        diagnostics::puts(if report_protocol { "report" } else { "boot" });
        diagnostics::puts("\n");
        true
    }

    fn enumerate_device(&mut self, port: usize, address: u8, low_speed: bool) -> bool {
        // First read the 8-byte prefix to learn the endpoint-0 packet size.
        let Some(prefix_len) = self.get_descriptor(0, low_speed, 0x01, 8, 8) else {
            diagnostics::println("[usb] device descriptor failed");
            return false;
        };
        if prefix_len != 8 || self.data[..2] != [18, 1] {
            diagnostics::println("[usb] short device descriptor");
            return false;
        }
        let prefix: [u8; 8] = self.data[..8].try_into().unwrap();
        let ep0_max = self.data[7] as usize;
        let speed = if low_speed { 2 } else { 1 };
        if !descriptors::ep0(speed, self.data[7]) {
            return false;
        }

        let Some(device_len) = self.get_descriptor(0, low_speed, 0x01, 18, ep0_max) else {
            diagnostics::println("[usb] full device descriptor failed");
            return false;
        };
        if device_len != 18 || self.data[..8] != prefix || self.data[17] == 0 {
            diagnostics::println("[usb] inconsistent device descriptor");
            return false;
        }
        let device_class = self.data[4];
        let vendor = u16::from_le_bytes([self.data[8], self.data[9]]);
        let product = u16::from_le_bytes([self.data[10], self.data[11]]);
        diagnostics::puts("[usb] device ");
        diagnostics::put_hex(vendor as u64);
        diagnostics::puts(":");
        diagnostics::put_hex(product as u64);
        diagnostics::puts(" ep0=");
        diagnostics::put_dec(ep0_max as u64);
        diagnostics::puts("\n");

        if device_class == 0x09 {
            diagnostics::println("[usb] hub ignored (hubs are not supported)");
            return false;
        }

        if !self.set_address(address, low_speed, ep0_max) {
            diagnostics::println("[usb] SET_ADDRESS failed");
            return false;
        }
        wait_ticks(1);

        let Some(config_len) = self.get_descriptor(address, low_speed, 0x02, 9, ep0_max) else {
            diagnostics::println("[usb] configuration prefix failed");
            return false;
        };
        if config_len != 9 || self.data[..2] != [9, 2] {
            diagnostics::println("[usb] short configuration prefix");
            return false;
        }
        let total = u16::from_le_bytes([self.data[2], self.data[3]]) as usize;
        if !(9..=MAX_DATA).contains(&total) {
            diagnostics::println("[usb] unsupported configuration size");
            return false;
        }
        let prefix: [u8; 9] = self.data[..9].try_into().unwrap();
        let Some(full_len) = self.get_descriptor(address, low_speed, 0x02, total, ep0_max) else {
            diagnostics::println("[usb] full configuration failed");
            return false;
        };
        if full_len != total
            || self.data[..9] != prefix
            || !descriptors::configuration(&self.data[..full_len])
        {
            diagnostics::println("[usb] invalid configuration");
            return false;
        }

        let config_value = self.data[5];
        let mut offset = 0usize;
        let mut current = InterfaceInfo::new();
        let mut interfaces = [InterfaceInfo::new(); MAX_INTERFACES];
        let mut interface_count = 0usize;

        while offset + 2 <= total && offset + 2 <= full_len {
            let length = self.data[offset] as usize;
            if length < 2 || offset + length > total || offset + length > full_len {
                break;
            }
            let kind = self.data[offset + 1];
            match kind {
                0x04 if length >= 9 => {
                    if current.hid && interface_count < MAX_INTERFACES {
                        interfaces[interface_count] = current;
                        interface_count += 1;
                    }
                    current = InterfaceInfo::new();
                    let class = self.data[offset + 5];
                    let protocol = self.data[offset + 7];
                    current.number = self.data[offset + 2];
                    current.protocol = protocol;
                    current.boot = self.data[offset + 6] == 1;
                    current.hid = class == 0x03 && self.data[offset + 3] == 0;
                }
                0x21 if current.hid && length >= 9 => {
                    for descriptor in self.data[offset + 6..offset + length].chunks_exact(3) {
                        if descriptor[0] == 0x22 {
                            current.report_len =
                                u16::from_le_bytes([descriptor[1], descriptor[2]]) as usize;
                        }
                    }
                }
                0x05 if length >= 7 && current.hid => {
                    let address = self.data[offset + 2];
                    let attributes = self.data[offset + 3];
                    let packet =
                        u16::from_le_bytes([self.data[offset + 4], self.data[offset + 5]]) as usize;
                    if address & 0xf0 == 0x80
                        && attributes == 0x03
                        && descriptors::interrupt_packet(
                            speed,
                            packet as u16,
                            self.data[offset + 6],
                        )
                    {
                        current.endpoint = address & 0x0F;
                        current.max_packet = packet.min(16);
                        current.interval = self.data[offset + 6];
                    }
                }
                _ => {}
            }
            offset += length;
        }
        if current.hid && interface_count < MAX_INTERFACES {
            interfaces[interface_count] = current;
            interface_count += 1;
        }

        if interface_count == 0 {
            diagnostics::println("[usb] no HID interface found");
            return false;
        }

        if !self.set_configuration(address, low_speed, config_value, ep0_max) {
            diagnostics::println("[usb] SET_CONFIGURATION failed");
            return false;
        }
        let mut chosen: Option<(InterfaceInfo, DeviceKind, bool, voryael_hid::MouseLayout)> = None;
        for candidate in interfaces.iter().take(interface_count) {
            if !candidate.valid() {
                continue;
            }
            let mut kind = match (candidate.boot, candidate.protocol) {
                (true, 1) if candidate.max_packet >= 8 => Some(DeviceKind::Keyboard),
                (true, 2) if candidate.max_packet >= 3 => Some(DeviceKind::Mouse),
                _ => None,
            };
            let mut report_protocol = false;
            let mut layout = UsbDevice::new().layout;

            if (kind.is_none() || kind == Some(DeviceKind::Mouse))
                && (1..=MAX_DATA).contains(&candidate.report_len)
            {
                if let Some(length) = self.get_report_descriptor(
                    address,
                    low_speed,
                    candidate.number,
                    candidate.report_len,
                    ep0_max,
                ) {
                    if length != candidate.report_len {
                        continue;
                    }
                    let descriptor = &self.data[..length];
                    if let Some(parsed) = voryael_hid::parse_mouse(descriptor) {
                        kind = Some(DeviceKind::Mouse);
                        report_protocol = true;
                        layout = parsed;
                    } else if kind.is_none()
                        && candidate.max_packet >= 8
                        && voryael_hid::boot_keyboard_layout(descriptor)
                    {
                        kind = Some(DeviceKind::Keyboard);
                    }
                }
            }

            let Some(kind) = kind else {
                continue;
            };
            // Prefer an explicit mouse, then a keyboard, then anything usable.
            let better = match chosen {
                None => true,
                Some((_, existing, _, _)) => {
                    (existing != DeviceKind::Mouse && kind == DeviceKind::Mouse)
                        || (existing == DeviceKind::Keyboard
                            && kind == DeviceKind::Keyboard
                            && candidate.protocol == 1)
                }
            };
            if better {
                chosen = Some((*candidate, kind, report_protocol, layout));
            }
        }

        let Some((candidate, kind, report_protocol, layout)) = chosen else {
            diagnostics::println("[usb] no supported HID keyboard or mouse found");
            return false;
        };

        let _ = self.hid_request(address, low_speed, candidate.number, 0x0A, 0, ep0_max); // SET_IDLE(0)
        let protocol = u16::from(report_protocol);
        if candidate.boot
            && !self.hid_request(
                address,
                low_speed,
                candidate.number,
                0x0B,
                protocol,
                ep0_max,
            )
        {
            diagnostics::println("[usb] SET_PROTOCOL failed");
            return false;
        }

        self.enqueue_device(
            port,
            address,
            candidate.endpoint,
            candidate.number,
            candidate.max_packet,
            candidate.interval,
            low_speed,
            kind,
            report_protocol,
            layout,
        )
    }

    /// Keep a rejected device from responding at address zero (or at an
    /// address we might reuse). Never clear a pending connection change.
    unsafe fn disable_port(&mut self, port: u16) {
        if self.failed || !self.endpoint.io_mastering() {
            self.failed = true;
            return;
        }
        port_clr(self.base, port, PORT_PED);
        let status = inw(self.base + port);
        if status & PORT_PED != 0 {
            self.failed = true;
        } else if status & PORT_PEDC != 0 {
            port_clr(self.base, port, PORT_PEDC);
        }
    }

    unsafe fn service_port(&mut self, port_index: usize, port: u16, force: bool) {
        let base = self.base;
        let status = inw(base + port);
        if status == u16::MAX {
            self.failed = true;
            return;
        }
        let changed = status & (PORT_CSC | PORT_PEDC) != 0;
        if !changed && !force {
            return;
        }
        if changed {
            port_clr(base, port, status & PORT_RWC);
        }

        // Disconnect and reconnect can both have happened between polls.
        // A surviving address must never be attributed to the replacement.
        if status & PORT_CSC != 0 || status & (PORT_CCS | PORT_PED) != PORT_CCS | PORT_PED {
            self.remove_devices_on_port(port_index);
        }
        if self.failed
            || inw(base + port) & PORT_CCS == 0
            || self
                .devices
                .iter()
                .any(|d| d.used && d.port as usize == port_index)
        {
            return;
        }

        let Some(status) = reset_port(base, port) else {
            self.disable_port(port);
            diagnostics::puts("[usb] port ");
            diagnostics::put_dec(port_index as u64);
            diagnostics::puts(" did not enumerate\n");
            return;
        };
        let low_speed = status & PORT_LSDA != 0;
        diagnostics::puts("[usb] port ");
        diagnostics::put_dec(port_index as u64);
        diagnostics::puts(" enabled status=");
        diagnostics::put_hex(status as u64);
        diagnostics::puts(" speed=");
        diagnostics::puts(if low_speed { "low" } else { "full" });
        diagnostics::puts("\n");

        let accepted = self
            .allocate_address()
            .is_some_and(|address| self.enumerate_device(port_index, address, low_speed));
        if self.failed || !self.endpoint.io_mastering() {
            self.failed = true;
            return;
        }
        let after = inw(base + port);
        if after == u16::MAX {
            self.failed = true;
            return;
        }
        // Never acknowledge a connect change that arrived during the
        // transfer waits. The next pass must enumerate the new device.
        if !accepted || after & (PORT_CCS | PORT_CSC | PORT_PED) != PORT_CCS | PORT_PED {
            self.remove_devices_on_port(port_index);
            self.disable_port(port);
        }
    }

    fn service(mut self, force: bool) {
        if !self.endpoint.io_mastering()
            || unsafe { inw(self.base + USBSTS) } & (STS_FATAL | STS_HCH) != 0
        {
            self.failed = true;
        }
        for (index, port) in PORTS.into_iter().enumerate() {
            if self.failed {
                break;
            }
            // SAFETY: this task has the only controller owner and checked its
            // live PCI assignment before servicing either root port.
            unsafe {
                self.service_port(index, port, force);
            }
        }
        for index in 0..MAX_DEVICES {
            if self.failed {
                break;
            }
            self.poll_device(index);
        }
        if self.failed {
            self.retire();
        } else {
            let mut flags = 0;
            for d in self.devices.iter().filter(|d| d.used) {
                flags |= if d.kind == DeviceKind::Keyboard {
                    KEYBOARD
                } else {
                    MOUSE
                };
            }
            *HOST.lock() = Some(self);
            if PRESENT.swap(flags, Ordering::AcqRel) != flags {
                refresh_presence();
            }
        }
    }

    fn poll_device(&mut self, index: usize) {
        let device = &mut self.devices[index];
        if !device.used {
            return;
        }
        while device.consumed < HID_DEPTH {
            let n = device.consumed;
            let td = interrupt(index, n);
            let status = self.dma.read::<u32>(td + 4);
            if status & TD_ACTIVE != 0 {
                break;
            }
            if status & (TD_ERROR | TD_NAK) != 0 {
                if status & TD_ERROR != 0 && !device.pending_error {
                    device.pending_error = true;
                    diagnostics::record(
                        format_args!("[usb] transfer error status={status:#x}\n"),
                        false,
                    );
                }
                // Halt before replacing a stalled batch. The failing packet
                // did not consume a toggle; preceding reports already did.
                if !Self::halt(self.endpoint, self.base) {
                    self.failed = true;
                    return;
                }
                self.arm_device(index);
                self.run();
                return;
            }
            let link = self.dma.read::<u32>(head(index) + 4);
            if link == self.schedule.address(td) {
                break; // Status writeback precedes queue head advancement.
            }
            if link != TD_TERMINATE
                && !(n + 1..HID_DEPTH)
                    .any(|later| self.schedule.address(interrupt(index, later)) == link)
            {
                self.failed = true;
                return;
            }
            fence(Ordering::Acquire);
            device.pending_error = false;
            let report_len = (status.wrapping_add(1) & TD_ACTUAL_LEN) as usize;
            if report_len > device.max_packet {
                self.failed = true;
                return;
            }
            device.toggle = !device.toggle;
            device.consumed += 1;
            if report_len == 0 {
                continue;
            }
            let mut bytes = [0; 16];
            self.dma
                .load(schedule::report(index, n), &mut bytes[..report_len]);
            let report = &bytes;
            match device.kind {
                DeviceKind::Keyboard => {
                    crate::keyboard::usb_report(index, report, report_len);
                }
                DeviceKind::Mouse if device.report_protocol => {
                    if let Some(decoded) =
                        voryael_hid::decode_mouse(&device.layout, &report[..report_len])
                    {
                        crate::mouse::usb_input(
                            index,
                            decoded.buttons,
                            decoded.dx,
                            decoded.dy,
                            decoded.wheel,
                            decoded.pan,
                        );
                    }
                }
                DeviceKind::Mouse => crate::mouse::usb_report(index, report, report_len),
            }
            device.reports = device.reports.saturating_add(1);
        }

        if self.devices[index].consumed == HID_DEPTH {
            self.arm_device(index);
        }
        let device = &self.devices[index];
        if device.kind == DeviceKind::Keyboard {
            let leds = crate::keyboard::led_mask();
            if leds != device.last_leds {
                let address = device.address;
                let low_speed = device.low_speed;
                let interface = device.interface;
                if self.set_keyboard_leds(address, low_speed, interface, leds, 8) {
                    self.devices[index].last_leds = leds;
                }
            }
        }
    }
}

/// Poll interrupt endpoints and service hotplug on the BSP.
pub fn poll() {
    crate::xhci::poll();
    let host = HOST.lock().take();
    if let Some(host) = host {
        host.service(false);
    }
}

/// Inspect owned DMA memory on every S0 wake. When the queues are quiet,
/// check controller health and port changes every 250 ms. Always return to
/// the regular driver for PCI validation before consuming a completion.
pub(crate) fn poll_standby(next_check: &mut u64) -> bool {
    let now = timer::ticks();
    if now >= *next_check {
        *next_check = now.saturating_add(25);
    } else if !crate::xhci::wake_pending() {
        let ready = HOST.lock().as_ref().is_some_and(|host| {
            host.devices.iter().enumerate().any(|(i, device)| {
                device.used && (device.consumed >= HID_DEPTH
                    || host.dma.read::<u32>(interrupt(i, device.consumed) + 4) & TD_ACTIVE == 0)
            })
        });
        if !ready { return false; }
    }
    poll();
    true
}

pub(crate) fn check_suspend() -> Result<()> {
    if QUARANTINE.lock().is_some() {
        return Err("UHCI DMA ownership uncertain; restart required");
    }
    Ok(())
}

pub(crate) fn shutdown() {
    let host = HOST.lock().take();
    if let Some(host) = host {
        host.retire();
    }
}

/// Snapshot the active HID counters without holding a driver lock while
/// writing the serial console.
pub(crate) fn report() {
    let slots = HOST.lock().as_ref().map(|h| {
        h.devices
            .each_ref()
            .map(|d| d.used.then_some((d.port, d.reports)))
    });
    if let Some(slots) = slots {
        for (port, reports) in slots.into_iter().flatten() {
            diagnostics::record(format_args!("[usb] port={port} reports={reports}\n"), false);
        }
    }
}

/// Whether a USB HID mouse has been enumerated and is being polled.
pub fn present() -> bool {
    crate::xhci::mouse() || PRESENT.load(Ordering::Acquire) & MOUSE != 0
}

/// Whether a USB HID keyboard has been enumerated and is being polled.
pub fn keyboard_present() -> bool {
    crate::xhci::keyboard() || PRESENT.load(Ordering::Acquire) & KEYBOARD != 0
}

pub(crate) fn refresh_presence() {
    crate::keyboard::set_usb_present(keyboard_present());
    crate::mouse::set_usb_present(present());
}
