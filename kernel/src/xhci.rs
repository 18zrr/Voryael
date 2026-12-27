//! xHCI 1.x root ports. All ring consumers run in BSP task context; the
//! message interrupt handler never takes a driver or input lock.
pub(crate) mod bluetooth;
mod ring;
use crate::{
    diagnostics as log,
    pci::{
        self,
        device::{wait, Bar, Dma, Engine, Function, Identity, Result},
    },
    sync::SpinLock,
    timer,
};
use core::sync::atomic::{fence, AtomicBool, Ordering};
use ring::{Event, Ring};

pub(crate) const SLOTS: usize = 8;
const IOC: u32 = 1 << 5;
const ISP: u32 = 1 << 2;
const HUB_REPORT: usize = 4096 - 16;
// Keep input flowing while the desktop is busy presenting a frame. Even
// eight full HID queues leave half the event ring for commands and ports.
const HID_DEPTH: usize = 16;
const _: () = assert!(HID_DEPTH * SLOTS <= 128);
const CHANGES: u32 = 0x7f << 17;
const PORT_KEEP: u32 = (1 << 9) | (7 << 25);
static HOST: SpinLock<Option<Host>> = SpinLock::new(None);
static KEYBOARD: AtomicBool = AtomicBool::new(false);
static MOUSE: AtomicBool = AtomicBool::new(false);
static MEDIA: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    None,
    Keyboard,
    Mouse,
    Storage,
    Hub,
    Bluetooth,
}
#[derive(Clone, Copy, Default)]
struct Endpoint {
    id: u8,
    ty: u8,
    packet: u16,
    interval: u8,
}
#[derive(Clone, Copy)]
struct Interface {
    kind: Kind,
    number: u8,
    eps: [Endpoint; 2],
}

struct Device {
    port: u8,
    parent: usize,
    downstream: u8,
    speed: u32,
    hub_ports: u8,
    changed: u16,
    power_ready: u64,
    out: Dma,
    input: Dma,
    buf: Dma,
    ep0: Ring,
    pipes: [Ring; 2],
    interface: Interface,
    pending: [u64; HID_DEPTH],
    reports: u64,
    blocks: u64,
    sector: usize,
    iso: bool,
    live_profile: bool,
    tag: u32,
    discovery: bluetooth::Discovery,
}
impl Device {
    fn report_size(&self) -> usize {
        if self.interface.kind == Kind::Bluetooth {
            257
        } else {
            self.interface.eps[0].packet as usize
        }
    }

    fn report_offset(&self, index: usize) -> usize {
        // Hub notifications share a page with the EP0 status buffer.
        if self.interface.kind == Kind::Hub {
            HUB_REPORT
        } else {
            index * self.report_size()
        }
    }

    fn queue_report(&mut self, index: usize) {
        let len = self.report_size();
        let offset = self.report_offset(index);
        assert!(len != 0 && offset + len <= 4096 && self.pending[index] == 0);
        self.pending[index] = self.pipes[0].push(
            self.buf.addr() + offset as u64,
            len as u32,
            1 << 10 | IOC | 4,
        );
    }

    fn new(
        dev: Function,
        port: u8,
        parent: usize,
        downstream: u8,
        speed: u32,
        wide: bool,
    ) -> Result<Self> {
        Ok(Self {
            port,
            parent,
            downstream,
            speed,
            hub_ports: 0,
            changed: 0,
            power_ready: 0,
            out: Dma::new(dev, wide)?,
            input: Dma::new(dev, wide)?,
            buf: Dma::new(dev, wide)?,
            ep0: Ring::new(dev, wide)?,
            pipes: [Ring::new(dev, wide)?, Ring::new(dev, wide)?],
            interface: Interface {
                kind: Kind::None,
                number: 0,
                eps: [Endpoint::default(); 2],
            },
            pending: [0; HID_DEPTH],
            reports: 0,
            blocks: 0,
            sector: 0,
            iso: false,
            live_profile: false,
            tag: 0,
            discovery: bluetooth::Discovery::new(),
        })
    }
}
struct Host {
    endpoint: Identity,
    b: Bar,
    op: usize,
    rt: usize,
    db: usize,
    words: usize,
    ports: u8,
    slots: u8,
    wide: bool,
    commands: Ring,
    event: Dma,
    erst: Dma,
    dcbaa: Dma,
    scratch: Dma,
    buffers: alloc::vec::Vec<Dma>,
    index: usize,
    cycle: bool,
    devices: [Option<Device>; SLOTS + 1],
    seen: [bool; 64],
    next_scan: u64,
    engine: Engine,
    irq: bool,
}
fn log_error(e: &str) {
    log::serial_puts("[xhci] ");
    log::serial_puts(e);
    log::serial_puts("\n");
}

impl Host {
    fn create(endpoint: Identity, b: Bar) -> Result<Self> {
        let dev = endpoint.function;
        if !endpoint.memory_enabled() {
            return Err("xHCI BAR changed");
        }
        let cap = b.get(0);
        let op = (cap & 255) as usize;
        let params = b.get(4);
        let hcc = b.get(16);
        let rt = (b.get(24) & !31) as usize + 32;
        let db = (b.get(20) & !3) as usize;
        let slots = (params as u8).min(SLOTS as u8);
        let ports = (params >> 24) as u8;
        if !(0x100..0x200).contains(&(cap >> 16))
            || op < 32
            || op % 4 != 0
            || slots == 0
            || ports == 0
            || ports > 64
            || !b.contains(op, 0x400 + usize::from(ports) * 16)
            || !b.contains(db, 4 * (1 + usize::from(slots)))
            || !b.contains(rt, 32)
            || b.get(op + 8) & 1 == 0
        {
            return Err("unsupported controller layout");
        }
        let wide = hcc & 1 != 0;
        let n = b.get(8);
        let scratch_count = (((n >> 21) & 31) << 5) | ((n >> 27) & 31);
        if scratch_count > 32 {
            return Err("scratchpad limit exceeded");
        }
        let mut buffers = alloc::vec::Vec::new();
        buffers
            .try_reserve_exact(scratch_count as usize)
            .map_err(|_| "no scratchpad memory")?;
        let scratch = Dma::new(dev, wide)?;
        for i in 0..scratch_count {
            let page = Dma::new(dev, wide)?;
            scratch.put64(i as usize * 2, page.addr());
            buffers.push(page);
        }
        Ok(Self {
            endpoint,
            b,
            op,
            rt,
            db,
            words: if hcc & 4 != 0 { 16 } else { 8 },
            ports,
            slots,
            wide,
            commands: Ring::new(dev, wide)?,
            event: Dma::new(dev, wide)?,
            erst: Dma::new(dev, wide)?,
            dcbaa: Dma::new(dev, wide)?,
            scratch,
            buffers,
            index: 0,
            cycle: true,
            devices: core::array::from_fn(|_| None),
            seen: [false; 64],
            next_scan: 0,
            engine: Engine::Programming,
            irq: false,
        })
    }
    fn ownership(b: Bar) -> Result<()> {
        let mut off = ((b.get(16) >> 16) * 4) as usize;
        for _ in 0..128 {
            if off == 0 {
                return Ok(());
            }
            if !b.contains(off, 8) {
                return Err("invalid extended capability");
            }
            let h = b.get(off);
            if h as u8 == 1 {
                b.put(off, h | 1 << 24);
                wait(100, || b.get(off) & (1 << 16) == 0)?;
                b.put(off + 4, 0);
                return Ok(());
            }
            let next = ((h >> 8) & 255) as usize;
            if next == 0 {
                return Ok(());
            }
            off += 4 * next;
        }
        Err("extended capability limit exceeded")
    }
    fn start(&mut self) -> Result<()> {
        let b = self.b;
        let op = self.op;
        wait(100, || b.get(op + 4) & (1 << 11) == 0)?;
        b.put(op, b.get(op) & !1);
        wait(100, || b.get(op + 4) & 0x801 == 1 && b.get(op) & 1 == 0)?;
        b.put(op, 2);
        wait(200, || b.get(op) & 3 == 0 && b.get(op + 4) & 0x1805 == 1)?;
        if !self.buffers.is_empty() {
            self.dcbaa.put64(0, self.scratch.addr());
        }
        self.erst.put64(0, self.event.addr());
        self.erst.put(2, 256);
        // A controller can fetch the segment table as soon as ERSTBA is
        // written, even with Run/Stop clear. Complete reset, grants and
        // descriptor initialization before enabling those reads.
        fence(Ordering::Release);
        self.endpoint.start()?;
        b.put64(op + 0x30, self.dcbaa.addr());
        b.put64(op + 0x18, self.commands.page.addr() | 1);
        b.put(self.rt + 8, 1);
        b.put64(self.rt + 24, self.event.addr());
        b.put64(self.rt + 16, self.erst.addr());
        b.put(op + 0x38, self.slots.into());
        if b.get(op + 4) & 0x1805 != 1 {
            return Err("event ring setup failed");
        }
        let irq = self.endpoint.function.interrupt(b, 81);
        self.irq = irq.is_some();
        b.put(self.rt, u32::from(irq.is_some()) << 1);
        fence(Ordering::Release);
        b.put(op, 1 | u32::from(irq.is_some()) << 2);
        wait(100, || b.get(op + 4) & 1 == 0)?;
        if b.get(op + 4) & 0x1805 != 0 {
            return Err("controller start failed");
        }
        self.engine = Engine::Live;
        if b.get(16) & 8 != 0 {
            for p in 0..usize::from(self.ports) {
                let reg = op + 0x400 + p * 16;
                let status = b.get(reg);
                if status & (1 << 9) == 0 {
                    b.put(reg, (status & PORT_KEEP) | (1 << 9));
                }
            }
        }
        self.cmd(23, 0, 0)?; // No-op completion verifies the command/event path.
        log::serial_puts("[xhci] running, ");
        log::serial_puts(irq.unwrap_or("polling"));
        log::serial_puts("\n");
        Ok(())
    }
    fn stop(&mut self) {
        if matches!(self.engine, Engine::Quarantined | Engine::Stopped) {
            return;
        }
        let (b, op) = (self.b, self.op);
        let fenced = self.engine.stop(self.endpoint, || {
            let cmd = b.get(op);
            if cmd == u32::MAX {
                return false;
            }
            b.put(op, cmd & !5);
            if wait(100, || b.get(op + 4) & 0x801 == 1 && b.get(op) & 1 == 0).is_err() {
                return false;
            }
            // Invalidate all slot contexts, pending events and ring addresses.
            b.put(op, 2);
            wait(200, || b.get(op) & 3 == 0 && b.get(op + 4) & 0x1805 == 1).is_ok()
        });
        for i in 1..self.devices.len() {
            self.release_input(i);
        }
        KEYBOARD.store(false, Ordering::Relaxed);
        MOUSE.store(false, Ordering::Relaxed);
        MEDIA.store(false, Ordering::Relaxed);
        crate::usb::refresh_presence();
        if !fenced {
            log_error("stop uncertain; DMA retained");
        }
    }

    fn connected(&mut self) -> bool {
        if !self.engine.live() {
            return false;
        }
        if !self.endpoint.memory_mastering() || self.b.get(self.op + 4) & 0x1805 != 0 {
            self.stop();
            log_error("controller offline");
            return false;
        }
        true
    }
    fn event(&mut self) -> Option<Event> {
        let i = self.index * 4;
        let ctrl = self.event.get(i + 3);
        if ctrl & 1 != u32::from(self.cycle) {
            return None;
        }
        fence(Ordering::Acquire);
        let e = Event {
            ptr: u64::from(self.event.get(i)) | u64::from(self.event.get(i + 1)) << 32,
            status: self.event.get(i + 2),
            ctrl,
        };
        self.index = (self.index + 1) % 256;
        if self.index == 0 {
            self.cycle = !self.cycle;
        }
        self.b
            .put64(self.rt + 24, self.event.addr() + self.index as u64 * 16 | 8);
        let iman = self.b.get(self.rt);
        if iman & 1 != 0 {
            self.b.put(self.rt, iman & 3);
        }
        self.b.put(self.op + 4, 8);
        Some(e)
    }
    fn completion(&mut self, kind: u32, p: u64, slot: usize, ep: u8) -> Result<Event> {
        let mut found = None;
        let result = crate::pci::device::wait_irq(1, self.irq, 100, || {
            if self.b.get(self.op + 4) & 0x1004 != 0 {
                return true;
            }
            // A single MSI can cover the target and several HID events.
            // Drain the currently owned records before sleeping again.
            for _ in 0..256 {
                let Some(e) = self.event() else { break };
                let expected = if kind == 32 {
                    e.slot() == slot && e.ep() == ep && (e.ptr == p || !matches!(e.code(), 1 | 13))
                } else {
                    e.ptr == p && (slot == 0 || e.slot() == slot)
                };
                if e.kind() == kind && expected {
                    found = Some(e);
                    return true;
                }
                self.hid_event(e);
            }
            false
        });
        if result.is_err() || found.is_none() {
            self.stop();
            log_error("event timeout or host error; controller offline");
            return Err("no transfer completion");
        }
        let e = found.unwrap();
        if e.code() != 1 && !(kind == 32 && e.code() == 13) {
            log::serial_puts("[xhci] completion code=");
            log::serial_put_dec(e.code().into());
            log::serial_puts("\n");
            return Err("device command rejected");
        }
        Ok(e)
    }
    fn cmd(&mut self, kind: u32, slot: usize, param: u64) -> Result<Event> {
        let p = self
            .commands
            .push(param, 0, kind << 10 | (slot as u32) << 24);
        self.b.put(self.db, 0);
        self.completion(33, p, slot, 0)
    }
    /// Data and Status are separate TDs. A successful zero-length Status
    /// event carries no information about how many Data bytes arrived.
    /// Consume Status even for a short Data stage before reusing the ring.
    fn finish_control(&mut self, s: usize, data: Option<u64>, status: u64) -> Result<()> {
        self.b.put(self.db + s * 4, 1);
        let full = match data {
            Some(p) => self.completion(32, p, s, 1)?.status == 1 << 24,
            None => true,
        };
        let end = self.completion(32, status, s, 1)?;
        if !full || end.status != 1 << 24 {
            return Err("short control transfer");
        }
        Ok(())
    }

    fn root_active(&self, port: u8) -> bool {
        let status = self.b.get(self.op + 0x400 + usize::from(port - 1) * 16);
        status & ((1 << 17) | 3) == 3
    }

    fn control(
        &mut self,
        s: usize,
        req: u8,
        typ: u8,
        value: u16,
        index: u16,
        len: u16,
    ) -> Result<()> {
        let device = self.devices[s].as_ref().ok_or("USB device removed")?;
        if !self.root_active(device.port) {
            return Err("USB port changed");
        }
        let limit = match device.interface.kind {
            Kind::None => 4096,
            Kind::Hub => HUB_REPORT,
            _ => return Err("EP0 buffer in use"),
        };
        if usize::from(len) > limit || (len != 0 && typ & 0x80 == 0) {
            return Err("invalid control read");
        }
        let d = self.devices[s].as_mut().unwrap();
        let setup = u64::from_le_bytes([
            typ,
            req,
            value as u8,
            (value >> 8) as u8,
            index as u8,
            (index >> 8) as u8,
            len as u8,
            (len >> 8) as u8,
        ]);
        let trt = if len == 0 { 0 } else { 3 };
        d.ep0.push(setup, 8, 2 << 10 | 1 << 6 | trt << 16);
        let data = if len != 0 {
            unsafe {
                d.buf.ptr().write_bytes(0, len as usize);
            }
            Some(
                d.ep0
                    .push(d.buf.addr(), len.into(), 3 << 10 | 1 << 16 | IOC | ISP),
            )
        } else {
            None
        };
        let p = d.ep0.push(0, 0, 4 << 10 | IOC | u32::from(len == 0) << 16);
        self.finish_control(s, data, p)
    }
    fn arm(&mut self, s: usize) {
        let d = self.devices[s].as_mut().unwrap();
        let depth = match d.interface.kind {
            Kind::Keyboard | Kind::Mouse => HID_DEPTH.min(4096 / d.report_size()),
            _ => 1,
        };
        for i in 0..depth {
            d.queue_report(i);
        }
        self.b.put(self.db + s * 4, d.interface.eps[0].id.into());
    }
    fn hid_event(&mut self, e: Event) {
        if e.kind() != 32 {
            return;
        }
        let s = e.slot();
        let Some(Some(d)) = self.devices.get_mut(s) else {
            return;
        };
        if e.ptr == 0 || e.ep() != d.interface.eps[0].id {
            return;
        }
        let Some(index) = d.pending.iter().position(|&trb| trb == e.ptr) else {
            return;
        };
        d.pending[index] = 0;
        let residual = (e.status & 0xffffff) as usize;
        let received = d.report_size().checked_sub(residual);
        if !matches!(e.code(), 1 | 13)
            || received.is_none()
            || (d.interface.kind == Kind::Hub
                && received.unwrap_or(0) < (usize::from(d.hub_ports) + 1).div_ceil(8))
        {
            d.pending.fill(0);
            if d.interface.kind == Kind::Bluetooth {
                d.discovery.fail();
            }
            if d.interface.kind == Kind::Hub {
                // Retire this subtree in the port service loop, never
                // recursively from inside another command's completion.
                d.changed = u16::MAX;
            }
            self.release_input(s);
            log_error("HID endpoint stopped");
            return;
        }
        let n = received.unwrap();
        let offset = d.report_offset(index);
        // SAFETY: this exact transfer completed. No other queued report
        // covers its bytes, and the slot is rearmed after the last read.
        let report = unsafe { core::slice::from_raw_parts(d.buf.ptr().add(offset), n) };
        match d.interface.kind {
            Kind::Keyboard => {
                crate::keyboard::usb_report(crate::usb::MAX_DEVICES + s - 1, report, n)
            }
            Kind::Mouse => crate::mouse::usb_report(crate::usb::MAX_DEVICES + s - 1, report, n),
            Kind::Bluetooth => d.discovery.event(report, timer::ticks()),
            Kind::Hub => {
                if n > 0 {
                    d.changed |=
                        u16::from_le_bytes([report[0], report.get(1).copied().unwrap_or(0)]);
                }
            }
            _ => return,
        }
        d.reports += 1;
        d.queue_report(index);
        self.b.put(self.db + s * 4, d.interface.eps[0].id.into());
    }
    fn release_input(&self, s: usize) {
        if let Some(d) = &self.devices[s] {
            match d.interface.kind {
                Kind::Keyboard => {
                    crate::keyboard::usb_disconnected(crate::usb::MAX_DEVICES + s - 1)
                }
                Kind::Mouse => crate::mouse::usb_disconnected(crate::usb::MAX_DEVICES + s - 1),
                _ => {}
            }
        }
    }
    fn detach(&mut self, s: usize) -> Result<()> {
        for child in 1..self.devices.len() {
            if self.devices[child].as_ref().is_some_and(|d| d.parent == s) {
                self.detach(child)?;
            }
        }
        // Disable Slot may itself drain older events. Do not ring a new
        // endpoint doorbell while the device is being removed. Keep all
        // DMA pages owned until Disable Slot completes.
        self.devices[s].as_mut().unwrap().pending.fill(0);
        self.cmd(10, s, 0)?;
        self.release_input(s);
        self.dcbaa.put64(s * 2, 0);
        self.devices[s] = None;
        Ok(())
    }
    fn attach(&mut self, port: u8, reg: usize) -> Result<()> {
        let b = self.b;
        let status = b.get(reg);
        if status & 2 == 0 {
            b.put(reg, (status & PORT_KEEP) | 16);
            wait(100, || b.get(reg) & 1 == 0 || b.get(reg) & 18 == 2)?;
        }
        let status = b.get(reg);
        if status & ((1 << 17) | 3) != 3 {
            return Err("port did not enable");
        }
        let speed = (status >> 10) & 15;
        if !(1..=4).contains(&speed) {
            return Err("unsupported port speed");
        }
        self.add_slot(port, 0, 0, speed)
    }
    fn add_slot(&mut self, port: u8, parent: usize, downstream: u8, speed: u32) -> Result<()> {
        let dev = Device::new(
            self.endpoint.function,
            port,
            parent,
            downstream,
            speed,
            self.wide,
        )?;
        let s = self.cmd(9, 0, 0)?.slot();
        if s == 0 || s > usize::from(self.slots) || self.devices[s].is_some() {
            self.stop();
            return Err("invalid slot returned");
        }
        self.dcbaa.put64(s * 2, dev.out.addr());
        self.devices[s] = Some(dev);
        if let Err(e) = self.enumerate(s, port, speed) {
            if self.engine.live() && self.detach(s).is_err() {
                self.stop();
            }
            return Err(e);
        }
        Ok(())
    }
    fn enumerate(&mut self, s: usize, port: u8, speed: u32) -> Result<()> {
        let w = self.words;
        let d = self.devices[s].as_ref().unwrap();
        let input = d.input.addr();
        d.input.put(1, 3);
        d.input
            .put(w, u32::from(d.downstream) | speed << 20 | 1 << 27);
        d.input.put(w + 1, u32::from(port) << 16);
        if d.parent != 0 && speed <= 2 && self.devices[d.parent].as_ref().unwrap().speed == 3 {
            d.input
                .put(w + 2, d.parent as u32 | u32::from(d.downstream) << 8);
        }
        let mps = match speed {
            4 => 512,
            3 => 64,
            _ => 8,
        };
        endpoint_context(&d.input, 2 * w, 4, mps, d.ep0.page.addr(), 0);
        self.cmd(11, s, input)?;
        self.control(s, 6, 0x80, 0x100, 0, 8)?;
        let descriptor = &self.devices[s].as_ref().unwrap().buf;
        if descriptor.get(0) as u16 != 0x112 {
            return Err("invalid device descriptor");
        }
        let prefix = [descriptor.get(0), descriptor.get(1)];
        let packet = (prefix[1] >> 24) as u8;
        if !crate::usb::descriptors::ep0(speed, packet) {
            return Err("invalid EP0 packet size");
        }
        if speed == 1 {
            let d = self.devices[s].as_ref().unwrap();
            if packet != 8 {
                d.input.put(1, 2);
                for i in 0..w {
                    d.input.put(2 * w + i, d.out.get(w + i));
                }
                d.input.put(
                    2 * w + 1,
                    (d.input.get(2 * w + 1) & 0xffff) | u32::from(packet) << 16,
                );
                self.cmd(13, s, input)?;
            }
        }
        self.control(s, 6, 0x80, 0x100, 0, 18)?;
        let descriptor = &self.devices[s].as_ref().unwrap().buf;
        if [descriptor.get(0), descriptor.get(1)] != prefix || descriptor.get(4) & 0xff00 == 0 {
            return Err("inconsistent device descriptor");
        }
        self.control(s, 6, 0x80, 0x200, 0, 9)?;
        let prefix = &self.devices[s].as_ref().unwrap().buf;
        let header = [prefix.get(0), prefix.get(1), prefix.get(2) & 255];
        let len = (header[0] >> 16) as u16;
        if !(9..=4096).contains(&len) || header[0] as u16 != 0x209 {
            return Err("invalid configuration header");
        }
        self.control(s, 6, 0x80, 0x200, 0, len)?;
        let d = self.devices[s].as_ref().unwrap();
        let bytes = unsafe { core::slice::from_raw_parts(d.buf.ptr(), len.into()) };
        if [d.buf.get(0), d.buf.get(1), u32::from(bytes[8])] != header
            || !crate::usb::descriptors::configuration(bytes)
        {
            return Err("invalid USB configuration");
        }
        let cfg = bytes[5];
        let iface = parse_interface(bytes, speed).ok_or("unsupported USB interface")?;
        self.control(s, 9, 0, cfg.into(), 0, 0)?;
        if matches!(iface.kind, Kind::Keyboard | Kind::Mouse) {
            self.control(s, 11, 0x21, 0, iface.number.into(), 0)?;
        }
        if iface.kind == Kind::Hub {
            self.hub_descriptor(s, iface.eps[0].packet)?;
        }
        let d = self.devices[s].as_mut().unwrap();
        unsafe {
            d.input.ptr().write_bytes(0, 4096);
        }
        let highest = iface.eps.iter().map(|ep| ep.id).max().unwrap();
        d.input
            .put(w, (d.out.get(0) & 0x07ff_ffff) | u32::from(highest) << 27);
        d.input.put(w + 1, d.out.get(1));
        d.input.put(w + 2, d.out.get(2));
        if iface.kind == Kind::Hub {
            d.input.put(w, d.input.get(w) | (1 << 26));
            d.input.put(
                w + 1,
                (d.input.get(w + 1) & 0xff_ffff) | (u32::from(d.hub_ports) << 24),
            );
        }
        let mut add = 1;
        for (i, ep) in iface.eps.iter().enumerate().filter(|(_, ep)| ep.id != 0) {
            add |= 1u32 << ep.id;
            endpoint_context(
                &d.input,
                (usize::from(ep.id) + 1) * w,
                ep.ty,
                ep.packet,
                d.pipes[i].page.addr(),
                ep.interval,
            );
        }
        d.input.put(1, add);
        self.cmd(12, s, input)?;
        if !self.root_active(port) {
            return Err("USB port changed during enumeration");
        }
        self.check_parent(s)?;
        self.devices[s].as_mut().unwrap().interface = iface;
        match iface.kind {
            Kind::Keyboard => {
                crate::keyboard::set_usb_present(true);
                self.arm(s);
                log_error("boot keyboard ready");
            }
            Kind::Mouse => {
                crate::mouse::set_usb_present(true);
                self.arm(s);
                log_error("boot mouse ready");
            }
            Kind::Storage => self.probe_media(s)?,
            Kind::Bluetooth => self.arm(s),
            Kind::Hub => {
                self.arm(s);
                log_error("USB2 hub ready");
            }
            _ => return Err("unsupported interface"),
        }
        Ok(())
    }
    fn event_ready(&self) -> bool {
        self.event.get(self.index * 4 + 3) & 1 == u32::from(self.cycle)
    }

    fn poll(&mut self) {
        if !self.engine.live() {
            return;
        }
        let now = timer::ticks();
        // Even between port scans, consuming an event updates ERDP and
        // can ring an endpoint doorbell. Revalidate before those writes.
        if now < self.next_scan && !self.event_ready() {
            return;
        }
        if !self.connected() {
            return;
        }
        for _ in 0..256 {
            let Some(e) = self.event() else { break };
            self.hid_event(e);
        }
        if now < self.next_scan {
            return;
        }
        self.next_scan = now + 5;
        for p in 0..self.ports {
            let reg = self.op + 0x400 + usize::from(p) * 16;
            let status = self.b.get(reg);
            let connected = status & 1 != 0;
            let old = self.seen[p as usize];
            if status & CHANGES != 0 {
                self.b.put(reg, (status & PORT_KEEP) | (status & CHANGES));
            }
            if connected == old && status & (1 << 17) == 0 && status & (1 << 18) == 0 {
                continue;
            }
            self.seen[p as usize] = connected;
            if let Some(s) = self
                .devices
                .iter()
                .position(|v| v.as_ref().is_some_and(|d| d.port == p + 1 && d.parent == 0))
            {
                if self.detach(s).is_err() {
                    self.stop();
                    return;
                }
                log_error("device removed");
            }
            if connected {
                if let Err(e) = self.attach(p + 1, reg) {
                    log_error(e);
                    if !self.engine.live() {
                        return;
                    }
                }
            }
        }
        for s in 1..self.devices.len() {
            if self.devices[s]
                .as_ref()
                .is_some_and(|d| d.interface.kind == Kind::Bluetooth)
            {
                self.service_bluetooth(s, now);
                if !self.engine.live() {
                    return;
                }
            }
            if self.devices[s].as_ref().is_some_and(|d| {
                d.interface.kind == Kind::Hub && d.power_ready <= now && d.changed != 0
            }) {
                if let Err(e) = self.service_hub(s) {
                    log_error(e);
                    if !self.engine.live() {
                        return;
                    }
                    // A broken status endpoint cannot vouch for the
                    // continued identity of any of its downstream slots.
                    if self.detach(s).is_err() {
                        self.stop();
                        return;
                    }
                }
            }
        }
        let any = |kind| {
            self.devices
                .iter()
                .flatten()
                .any(|d| d.interface.kind == kind)
        };
        let keyboard = any(Kind::Keyboard);
        let mouse = any(Kind::Mouse);
        let old_keyboard = KEYBOARD.swap(keyboard, Ordering::Relaxed);
        let old_mouse = MOUSE.swap(mouse, Ordering::Relaxed);
        if old_keyboard != keyboard || old_mouse != mouse {
            crate::usb::refresh_presence();
        }
        MEDIA.store(
            self.devices.iter().flatten().any(|d| d.iso),
            Ordering::Relaxed,
        );
    }
}
fn endpoint_context(ctx: &Dma, w: usize, ty: u8, packet: u16, dequeue: u64, interval: u8) {
    ctx.put(w, u32::from(interval) << 16);
    ctx.put(w + 1, 3 << 1 | u32::from(ty) << 3 | u32::from(packet) << 16);
    ctx.put64(w + 2, dequeue | 1);
    ctx.put(
        w + 4,
        u32::from(packet) | if ty == 7 { u32::from(packet) << 16 } else { 0 },
    );
}
fn parse_interface(mut bytes: &[u8], speed: u32) -> Option<Interface> {
    let mut iface = Interface {
        kind: Kind::None,
        number: 0,
        eps: [Endpoint::default(); 2],
    };
    while !bytes.is_empty() {
        let n = usize::from(*bytes.first()?);
        if n < 2 {
            return None;
        }
        let desc = bytes.get(..n)?;
        bytes = &bytes[n..];
        match desc[1] {
            4 if n >= 9 => {
                iface.number = desc[2];
                iface.eps = [Endpoint::default(); 2];
                iface.kind = match (desc[3], desc[5], desc[6], desc[7]) {
                    (0, 3, 1, 1) => Kind::Keyboard,
                    (0, 3, 1, 2) => Kind::Mouse,
                    (0, 8, 6, 80) => Kind::Storage,
                    (0, 9, _, 0 | 1) => Kind::Hub,
                    (0, 0xe0, 1, 1) if desc[2] == 0 => Kind::Bluetooth,
                    _ => Kind::None,
                };
            }
            5 if n >= 7 && iface.kind != Kind::None => {
                let ep = desc[2] & 15;
                let input = desc[2] & 128 != 0;
                let packet = u16::from_le_bytes([desc[4], desc[5]]);
                if ep == 0
                    || packet == 0
                    || packet > 1024
                    || (iface.kind == Kind::Keyboard && packet < 8)
                    || (iface.kind == Kind::Mouse && packet < 3)
                {
                    continue;
                }
                let (i, ty, interval) = if iface.kind == Kind::Storage
                    && desc[3] == 2
                    && crate::usb::descriptors::bulk_packet(speed, packet)
                {
                    (usize::from(!input), if input { 6 } else { 2 }, 0)
                } else if iface.kind != Kind::Storage
                    && input
                    && desc[3] == 3
                    && crate::usb::descriptors::interrupt_packet(speed, packet, desc[6])
                {
                    (
                        0,
                        7,
                        if speed >= 3 {
                            desc[6] - 1
                        } else {
                            desc[6].ilog2() as u8 + 3
                        },
                    )
                } else {
                    continue;
                };
                iface.eps[i] = Endpoint {
                    id: ep * 2 + u8::from(input),
                    ty,
                    packet,
                    interval,
                };
                if iface.eps[0].id != 0 && (iface.kind != Kind::Storage || iface.eps[1].id != 0) {
                    return Some(iface);
                }
            }
            _ => {}
        }
    }
    None
}
mod hub;
mod storage;
pub(crate) use storage::live_volume;
#[cfg(feature = "installed-system")]
pub(crate) use storage::update_bundle;
pub(crate) fn init() {
    if !crate::limine::is_active()
        || crate::limine::cmdline()
            .split_ascii_whitespace()
            .any(|s| s == "noxhci")
    {
        return;
    }
    let mut chosen = None;
    pci::enumerate(|b, d, f, _, class| {
        if class >> 8 == 0x0c0330 && chosen.is_none() {
            chosen = Some(Function(b, d, f));
        }
    });
    let Some(dev) = chosen else { return };
    let setup = (|| {
        let bar = dev.bar0()?;
        Host::ownership(bar)?;
        let endpoint = Identity::prepare(dev, 0x0c0330)?;
        let mut host = Host::create(endpoint, bar)?;
        let result = host.start();
        if result.is_err() {
            host.stop();
        }
        *HOST.lock() = Some(host);
        result
    })();
    if let Err(e) = setup {
        log_error(e);
    } else {
        poll();
    }
}
pub(crate) fn poll() {
    if let Some(h) = HOST.lock().as_mut() {
        h.poll();
    }
}
/// Sample only the owned event ring. The consumer rechecks the PCI
/// assignment before acknowledging the event or writing a doorbell.
pub(crate) fn wake_pending() -> bool {
    HOST.lock().as_ref().is_some_and(|h| h.engine.live() && h.event_ready())
}
pub(crate) fn mouse() -> bool {
    MOUSE.load(Ordering::Relaxed)
}
pub(crate) fn keyboard() -> bool {
    KEYBOARD.load(Ordering::Relaxed)
}
pub(crate) fn media() -> bool {
    MEDIA.load(Ordering::Relaxed)
}
#[cfg(feature = "installer-media")]
pub(crate) use storage::preferences;
pub(crate) fn shutdown() {
    let mut slot = HOST.lock();
    if let Some(h) = slot.as_mut() {
        h.stop();
        if h.engine == Engine::Stopped {
            *slot = None;
            log_error("stopped, DMA retired");
        }
    }
}
pub(crate) fn check_suspend() -> Result<()> {
    let mut slot = HOST.lock();
    if let Some(h) = slot.as_mut() {
        if h.engine.live() {
            h.connected();
        }
        if h.engine == Engine::Quarantined {
            return Err("xHCI DMA ownership uncertain; restart required");
        }
    }
    Ok(())
}
pub(crate) fn report() {
    if let Some(h) = HOST.lock().as_ref() {
        for d in h.devices.iter().flatten() {
            log::serial_puts("[xhci] port=");
            log::serial_put_dec(d.port.into());
            log::serial_puts(" reports=");
            log::serial_put_dec(d.reports);
            log::serial_puts("\n");
        }
    }
}
