//! NVM command set, one explicitly selected namespace and one outstanding
//! command. An uncertain completion is never retried, especially a write.
use crate::{
    diagnostics as log,
    pci::{
        self,
        device::{wait, Bar, Dma, Function, Result},
    },
    sync::SpinLock,
};
use core::sync::atomic::{fence, Ordering};

const DEPTH: u16 = 16;
struct Queue {
    sq: Dma,
    cq: Dma,
    tail: u16,
    head: u16,
    phase: bool,
    cid: u16,
    id: u16,
}
impl Queue {
    fn new(id: u16) -> Result<Self> {
        Ok(Self {
            sq: Dma::new(true)?,
            cq: Dma::new(true)?,
            tail: 0,
            head: 0,
            phase: true,
            cid: 0,
            id,
        })
    }
    fn submit(&mut self, bar: Bar, stride: usize, mut cmd: [u32; 16]) -> Result<()> {
        self.cid = self.cid.wrapping_add(1);
        cmd[0] |= u32::from(self.cid) << 16;
        for (i, w) in cmd.into_iter().enumerate() {
            self.sq.put(usize::from(self.tail) * 16 + i, w);
        }
        self.tail = (self.tail + 1) % DEPTH;
        let bell = 0x1000 + 2 * usize::from(self.id) * stride;
        fence(Ordering::Release);
        bar.put(bell, self.tail.into());
        let word = usize::from(self.head) * 4;
        wait(200, || {
            bar.get(0x1c) & 2 != 0 || (self.cq.get(word + 3) >> 16) & 1 == u32::from(self.phase)
        })?;
        if bar.get(0x1c) & 2 != 0 {
            return Err("NVMe fatal status");
        }
        fence(Ordering::Acquire);
        let status = self.cq.get(word + 3);
        if status as u16 != self.cid || self.cq.get(word + 2) >> 16 != u32::from(self.id) {
            return Err("unexpected NVMe completion");
        }
        self.head = (self.head + 1) % DEPTH;
        if self.head == 0 {
            self.phase = !self.phase;
        }
        bar.put(bell + stride, self.head.into());
        if status >> 17 != 0 {
            return Err("NVMe command failed");
        }
        Ok(())
    }
}

struct Controller {
    dev: Function,
    bar: Bar,
    stride: usize,
    timeout: u64,
    admin: Queue,
    io: Queue,
    data: Dma,
    ns: u32,
    blocks: u64,
    live: bool,
    reads: u64,
    writes: u64,
    flushes: u64,
}
static CONTROLLER: SpinLock<Option<Controller>> = SpinLock::new(None);

fn command(op: u8, ns: u32, prp: u64, d10: u32, d11: u32) -> [u32; 16] {
    let mut c = [0; 16];
    c[0] = op.into();
    c[1] = ns;
    c[6] = prp as u32;
    c[7] = (prp >> 32) as u32;
    c[10] = d10;
    c[11] = d11;
    c
}
impl Controller {
    fn disable(&mut self) -> Result<()> {
        self.live = false;
        self.bar.put(0x14, 0);
        let stopped = wait(self.timeout, || self.bar.get(0x1c) & 1 == 0);
        self.dev.stop_dma();
        stopped
    }
    fn start(&mut self) -> Result<()> {
        let b = self.bar;
        self.dev.enable();
        b.put(0x14, 0);
        wait(self.timeout, || b.get(0x1c) & 1 == 0)?;
        b.put(0x24, u32::from(DEPTH - 1) * 0x10001);
        b.put64(0x28, self.admin.sq.addr());
        b.put64(0x30, self.admin.cq.addr());
        let irq = self.dev.interrupt(b, 80);
        b.put(0x14, 1 | (6 << 16) | (4 << 20));
        wait(self.timeout, || b.get(0x1c) & 3 != 0)?;
        let data = self.data.addr();
        self.admin
            .submit(b, self.stride, command(6, 0, data, 1, 0))?;
        if self.data.get(516 / 4) == 0 {
            return Err("no namespaces");
        }
        // CNS 02h: active namespace IDs greater than the supplied NSID.
        self.admin
            .submit(b, self.stride, command(6, self.ns - 1, data, 2, 0))?;
        if self.data.get(0) != self.ns {
            return Err("namespace not active");
        }
        self.admin
            .submit(b, self.stride, command(6, self.ns, data, 0, 0))?;
        self.blocks = u64::from(self.data.get(0)) | u64::from(self.data.get(1)) << 32;
        let format = unsafe { self.data.ptr().add(26).read_volatile() };
        if format & !15 != 0
            || self.data.get(32 + usize::from(format)) & 0x00ff_ffff != 9 << 16
            || self.blocks == 0
        {
            return Err("unsupported namespace format (requires 512-byte LBA, no metadata)");
        }
        self.admin.submit(b, self.stride, command(9, 0, 0, 7, 0))?;
        let size = u32::from(DEPTH - 1) << 16 | 1;
        self.admin.submit(
            b,
            self.stride,
            command(
                5,
                0,
                self.io.cq.addr(),
                size,
                1 | u32::from(irq.is_some()) << 1,
            ),
        )?;
        self.admin.submit(
            b,
            self.stride,
            command(1, 0, self.io.sq.addr(), size, 1 | 1 << 16),
        )?;
        self.live = true;
        log::serial_puts("[nvme] namespace=");
        log::serial_put_dec(self.ns.into());
        log::serial_puts(" sectors=");
        log::serial_put_dec(self.blocks);
        log::serial_puts(" ");
        log::serial_puts(irq.unwrap_or("polling"));
        log::serial_puts("\n");
        Ok(())
    }
    fn io(&mut self, op: u8, lba: u64) -> Result<()> {
        if !self.live {
            return Err("NVMe offline");
        }
        if lba >= self.blocks {
            return Err("NVMe LBA outside namespace");
        }
        let prp = if op == 0 { 0 } else { self.data.addr() };
        if let Err(e) = self.io.submit(
            self.bar,
            self.stride,
            command(op, self.ns, prp, lba as u32, (lba >> 32) as u32),
        ) {
            let _ = self.disable(); // retain all DMA pages while offline
            log::serial_puts("[nvme] offline: ");
            log::serial_puts(e);
            log::serial_puts("\n");
            return Err(e);
        }
        match op {
            0 => self.flushes += 1,
            1 => self.writes += 1,
            _ => self.reads += 1,
        }
        Ok(())
    }
}

fn attach(dev: Function, ns: u32) -> Result<()> {
    let b = dev.bar0()?;
    let cap = b.get(0);
    let high = b.get(4);
    let stride = 4usize << (high & 15);
    if (cap as u16) < DEPTH - 1
        || high & (1 << 5) == 0
        || high & (15 << 16) != 0
        || !b.contains(0x1000 + 3 * stride, 4)
    {
        return Err("unsupported NVMe capabilities");
    }
    let mut c = Controller {
        dev,
        bar: b,
        stride,
        timeout: (u64::from(cap >> 24) + 1) * 50,
        admin: Queue::new(0)?,
        io: Queue::new(1)?,
        data: Dma::new(true)?,
        ns,
        blocks: 0,
        live: false,
        reads: 0,
        writes: 0,
        flushes: 0,
    };
    let result = c.start();
    if result.is_err() {
        let _ = c.disable();
    }
    *CONTROLLER.lock() = Some(c);
    result
}

fn parse(s: &str) -> Option<(Function, u32)> {
    let (bdf, n) = s.split_once('/')?;
    let (b, df) = bdf.split_once(':')?;
    let (d, f) = df.split_once('.')?;
    let hex = |s| u8::from_str_radix(s, 16).ok();
    let dev = Function(hex(b)?, hex(d)?, hex(f)?);
    let ns = n.parse().ok()?;
    (dev.1 < 32 && dev.2 < 8 && ns != 0 && ns != u32::MAX).then_some((dev, ns))
}

/// Return true when an NVMe target was requested, including failed requests.
/// Never silently redirect a failed explicit selection to the ATA disk.
pub(crate) fn init() -> bool {
    let mut args = crate::limine::cmdline()
        .split_ascii_whitespace()
        .filter_map(|s| s.strip_prefix("disk="));
    let Some(target) = args.next() else {
        return false;
    };
    if args.next().is_some() {
        log::println("[block] ambiguous disk selection");
        return true;
    }
    if target == "ata" {
        return false;
    }
    let Some((dev, ns)) = target.strip_prefix("nvme@").and_then(parse) else {
        log::println("[block] invalid disk selection");
        return true;
    };
    let result = if pci::read(dev.0, dev.1, dev.2, 8) >> 8 != 0x010802 {
        Err("selected function is not NVMe")
    } else {
        attach(dev, ns)
    };
    if let Err(e) = result {
        log::serial_puts("[nvme] ");
        log::serial_puts(e);
        log::serial_puts("\n");
    }
    true
}
fn with<T>(f: impl FnOnce(&mut Controller) -> Result<T>) -> Result<T> {
    f(CONTROLLER.lock().as_mut().ok_or("no NVMe controller")?)
}
pub(crate) fn read(lba: u32, out: &mut [u8; 512]) -> Result<()> {
    with(|c| {
        c.io(2, lba.into())?;
        unsafe {
            core::ptr::copy_nonoverlapping(c.data.ptr(), out.as_mut_ptr(), 512);
        }
        Ok(())
    })
}
pub(crate) fn write(lba: u32, data: &[u8; 512]) -> Result<()> {
    with(|c| {
        if !c.live {
            return Err("NVMe offline");
        }
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), c.data.ptr(), 512);
        }
        c.io(1, lba.into())
    })
}
pub(crate) fn flush() -> Result<()> {
    with(|c| c.io(0, 0))
}
/// Non-destructive range check on the selected namespace. Do not expose its contents.
pub(crate) fn check() -> Result<()> {
    with(|c| {
        if !c.live {
            return Err("NVMe offline");
        }
        if c.io(2, c.blocks) != Err("NVMe LBA outside namespace") {
            return Err("invalid namespace bounds");
        }
        c.io(2, 0)?;
        c.io(2, c.blocks - 1)
    })
}
pub(crate) fn available() -> bool {
    CONTROLLER.lock().as_ref().is_some_and(|c| c.live)
}
pub(crate) fn capacity()->Option<usize>{
    CONTROLLER.lock().as_ref().filter(|c|c.live).and_then(|c|c.blocks.try_into().ok())
}
pub(crate) fn counts() -> (u64, u64, u64) {
    CONTROLLER
        .lock()
        .as_ref()
        .map_or((0, 0, 0), |c| (c.reads, c.writes, c.flushes))
}
pub(crate) fn shutdown() {
    let _ = with(|c| {
        if c.live {
            c.io(0, 0)?;
            c.bar.put(0x14, c.bar.get(0x14) | 1 << 14);
            let normal = wait(c.timeout, || c.bar.get(0x1c) & 12 == 8);
            c.disable()?;
            if normal.is_err() {
                log::serial_puts("[nvme] shutdown notification timeout\n");
            } else {
                log::serial_puts("[nvme] flushed and shut down\n");
            }
        }
        Ok(())
    });
}
