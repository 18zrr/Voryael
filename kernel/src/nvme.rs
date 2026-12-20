//! NVM command set, one explicitly selected namespace. Independent reads may
//! overlap; writes and barriers are serialized. Never retry uncertain I/O.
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
    fn new(dev: Function, id: u16) -> Result<Self> {
        Ok(Self {
            sq: Dma::new(dev, true)?,
            cq: Dma::new(dev, true)?,
            tail: 0,
            head: 0,
            phase: true,
            cid: 0,
            id,
        })
    }
    // The controller lock is the sole producer and consumer. Only post a
    // bounded set of commands with distinct DMA leases before draining it.
    fn post(&mut self, mut cmd: [u32; 16]) -> u16 {
        self.cid = self.cid.wrapping_add(1);
        cmd[0] |= u32::from(self.cid) << 16;
        for (i, w) in cmd.into_iter().enumerate() {
            self.sq.put(usize::from(self.tail) * 16 + i, w);
        }
        self.tail = (self.tail + 1) % DEPTH;
        self.cid
    }
    fn kick(&self, bar: Bar, stride: usize) {
        let bell = 0x1000 + 2 * usize::from(self.id) * stride;
        fence(Ordering::Release);
        bar.put(bell, self.tail.into());
    }
    fn complete(&mut self, bar: Bar, stride: usize) -> Result<u16> {
        let word = usize::from(self.head) * 4;
        wait(200, || {
            bar.get(0x1c) & 2 != 0 || (self.cq.get(word + 3) >> 16) & 1 == u32::from(self.phase)
        })?;
        if bar.get(0x1c) & 2 != 0 {
            return Err("NVMe fatal status");
        }
        fence(Ordering::Acquire);
        let status = self.cq.get(word + 3);
        if self.cq.get(word + 2) >> 16 != u32::from(self.id) {
            return Err("unexpected NVMe completion");
        }
        self.head = (self.head + 1) % DEPTH;
        if self.head == 0 {
            self.phase = !self.phase;
        }
        bar.put(0x1000 + (2 * usize::from(self.id) + 1) * stride, self.head.into());
        if status >> 17 != 0 {
            return Err("NVMe command failed");
        }
        Ok(status as u16)
    }
    fn submit(&mut self, bar: Bar, stride: usize, cmd: [u32; 16]) -> Result<()> {
        let cid = self.post(cmd);
        self.kick(bar, stride);
        if self.complete(bar, stride)? != cid { return Err("unexpected NVMe completion"); }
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
    second: Dma,
    // Two 8 KiB read slots: one uses data/second, the other this pair.
    lookahead: [Dma; 2],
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
    fn offline(&mut self, reason: &'static str) -> &'static str {
        let _ = self.disable(); // retain all DMA pages while offline
        log::serial_puts("[nvme] offline: ");
        log::serial_puts(reason);
        log::serial_puts("\n");
        reason
    }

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
        if !self.valid_namespace() {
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
    fn valid_namespace(&self) -> bool {
        let format = unsafe { self.data.ptr().add(26).read_volatile() };
        format & !15 == 0
            && self.data.get(32 + usize::from(format)) & 0x00ff_ffff == 9 << 16
            && self.blocks != 0
            && (u64::from(self.data.get(0)) | u64::from(self.data.get(1)) << 32) == self.blocks
    }
    fn io(&mut self, op: u8, lba: u64) -> Result<()> {
        self.transfer(op, lba, 1)
    }
    fn descriptor(&self, op: u8, lba: u64, sectors: u32, slot: usize) -> Result<[u32; 16]> {
        if !self.live {
            return Err("NVMe offline");
        }
        if !(1..=16).contains(&sectors) || (sectors != 1 && op != 2)
            || lba.checked_add(sectors.into()).is_none_or(|end| end > self.blocks) {
            return Err("NVMe LBA outside namespace");
        }
        let [first, second] = self.buffers(slot);
        let prp = if op == 0 { 0 } else { first.addr() };
        let mut cmd = command(op, self.ns, prp, lba as u32, (lba >> 32) as u32);
        cmd[12] = sectors - 1;
        if sectors > 8 {
            // PRP2 is the address of the second, independently owned page.
            cmd[8] = second.addr() as u32;
            cmd[9] = (second.addr() >> 32) as u32;
        }
        Ok(cmd)
    }
    fn buffers(&self, slot: usize) -> [&Dma; 2] {
        if slot == 0 { [&self.data, &self.second] }
        else { [&self.lookahead[0], &self.lookahead[1]] }
    }
    fn transfer(&mut self, op: u8, lba: u64, sectors: u32) -> Result<()> {
        let cmd = self.descriptor(op, lba, sectors, 0)?;
        if let Err(e) = self.io.submit(self.bar, self.stride, cmd) {
            return Err(self.offline(e));
        }
        match op {
            0 => self.flushes += 1,
            1 => self.writes += 1,
            _ => self.reads += u64::from(sectors),
        }
        Ok(())
    }

    /// Validate both commands before publishing either. CID, not CQ order,
    /// determines which consumer may access a DMA slot. On failure retain
    /// both grants and offline the namespace before returning to the caller.
    fn read_batch(&mut self, lba: u64, out: &mut [[u8; 512]]) -> Result<()> {
        assert!((1..=32).contains(&out.len()));
        let first = self.descriptor(2, lba, out.len().min(16) as u32, 0)?;
        let second = if out.len() > 16 {
            Some(self.descriptor(2, lba + 16, (out.len() - 16) as u32, 1)?)
        } else { None };
        let mut pending = [Some(self.io.post(first)), second.map(|cmd| self.io.post(cmd))];
        self.io.kick(self.bar, self.stride);
        for _ in 0..out.len().div_ceil(16) {
            let cid = self.io.complete(self.bar, self.stride).map_err(|e| self.offline(e))?;
            let Some(slot) = pending.iter().position(|v| *v == Some(cid)) else {
                return Err(self.offline("unexpected NVMe completion"));
            };
            pending[slot] = None;
            let end = out.len().min((slot + 1) * 16);
            let chunk = &mut out[slot * 16..end];
            // The matching completion and acquire fence retire DMA before
            // the copy. The other command owns two wholly separate pages.
            for (dst, src) in chunk.chunks_mut(8).zip(self.buffers(slot)) {
                unsafe { dst.as_mut_ptr().cast::<u8>().copy_from_nonoverlapping(src.ptr(), dst.len() * 512) };
            }
            self.reads += chunk.len() as u64;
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
        admin: Queue::new(dev, 0)?,
        io: Queue::new(dev, 1)?,
        data: Dma::new(dev, true)?,
        second: Dma::new(dev, true)?,
        lookahead: [Dma::new(dev, true)?, Dma::new(dev, true)?],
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

/// The driver owns one controller. Never guess between multiple controllers.
#[cfg(feature = "installer-media")]
pub(crate) fn discover() -> Result<()> {
    if let Some(c) = CONTROLLER.lock().as_ref() {
        // A failed command can still own DMA buffers. Never replace them on rescan.
        return c
            .live
            .then_some(())
            .ok_or("NVMe offline; restart to reattach");
    }
    let mut found = None;
    let mut multiple = false;
    pci::enumerate(|b, d, f, _, class| {
        if class >> 8 == 0x010802 {
            multiple |= found.replace(Function(b, d, f)).is_some();
        }
    });
    if multiple {
        return Err("Multiple NVMe controllers; select a single controller.");
    }
    attach(found.ok_or("No NVMe controller")?, 1)
}

#[cfg(feature = "installer-media")]
pub(crate) fn identity() -> Option<(
    usize,
    alloc::string::String,
    alloc::string::String,
    alloc::string::String,
)> {
    with(|c| {
        if !c.live {
            return Err("NVMe offline");
        }
        if let Err(e) = c
            .admin
            .submit(c.bar, c.stride, command(6, 0, c.data.addr(), 1, 0))
        {
            let _ = c.disable();
            return Err(e);
        }
        let field = |offset, len| {
            let bytes = unsafe { core::slice::from_raw_parts(c.data.ptr().add(offset), len) };
            alloc::string::String::from_utf8_lossy(bytes)
                .trim_matches([' ', '\0'])
                .into()
        };
        let model = field(24, 40);
        let serial = field(4, 20);
        if let Err(e) = c
            .admin
            .submit(c.bar, c.stride, command(6, c.ns, c.data.addr(), 0, 0))
        {
            let _ = c.disable();
            return Err(e);
        }
        if !c.valid_namespace() {
            let _ = c.disable();
            return Err("Namespace changed");
        }
        Ok((
            c.blocks as usize,
            model,
            serial,
            alloc::format!(
                "nvme@{:02x}:{:02x}.{:x}/{}",
                c.dev.0,
                c.dev.1,
                c.dev.2,
                c.ns
            ),
        ))
    })
    .ok()
}

#[cfg(feature = "installed-system")]
pub(crate) fn valid_target(s: &str) -> bool {
    s.strip_prefix("nvme@").and_then(parse).is_some()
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
    read_many(lba, core::slice::from_mut(out))
}
pub(crate) fn read_many(lba: u32, out: &mut [[u8; 512]]) -> Result<()> {
    with(|c| {
        let mut next = u64::from(lba);
        if next.checked_add(out.len() as u64).is_none_or(|end| end > c.blocks) {
            return Err("NVMe LBA outside namespace");
        }
        for chunk in out.chunks_mut(32) {
            c.read_batch(next, chunk)?;
            next += chunk.len() as u64;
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
        if c.blocks >= 16 {
            c.io(2, 8)?;
            let expected: [u32; 128] = core::array::from_fn(|i| c.data.get(i));
            for (i, &v) in expected.iter().enumerate() { c.second.put(i, !v); }
            c.transfer(2, 0, 16)?;
            if expected.iter().enumerate().any(|(i, v)| *v != c.second.get(i)) {
                return Err("NVMe scatter read mismatch");
            }
        } else {
            c.io(2, 0)?;
        }
        if c.blocks >= 32 {
            let mut sample = [[0u8; 512]; 32];
            c.read_batch(0, &mut sample)?;
            for (i, sector) in sample.iter().enumerate() {
                c.io(2, i as u64)?;
                if sector != unsafe { &*c.data.ptr().cast::<[u8; 512]>() } {
                    return Err("NVMe queued read mismatch");
                }
            }
            log::serial_puts("[nvme] concurrent PRP reads verified\n");
        }
        c.io(2, c.blocks - 1)
    })
}
pub(crate) fn available() -> bool {
    CONTROLLER.lock().as_ref().is_some_and(|c| c.live)
}
pub(crate) fn capacity() -> Option<usize> {
    CONTROLLER
        .lock()
        .as_ref()
        .filter(|c| c.live)
        .and_then(|c| c.blocks.try_into().ok())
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
