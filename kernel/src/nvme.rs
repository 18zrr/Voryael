//! NVM command set, one explicitly selected namespace. Stream independent
//! PRP pairs through the I/O ring. Every request drains before a barrier.
use crate::{
    diagnostics as log,
    pci::{
        self,
        device::{wait, Bar, Dma, Engine, Function, Identity, Result},
    },
    sync::SpinLock,
};
use core::sync::atomic::{fence, Ordering};
#[path = "block/nvme_window.rs"]
mod nvme_window;
use nvme_window::{Window, SECTORS, SLOTS};

const DEPTH: u16 = 16;
const _: () = assert!(SLOTS < DEPTH as usize && SECTORS == 2 * 4096 / 512);
const TIMEOUT: u64 = 200;
struct Queue {
    sq: Dma,
    cq: Dma,
    tail: u16,
    head: u16,
    phase: bool,
    cid: u16,
    id: u16,
    irq: bool,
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
            irq: false,
        })
    }
    // The controller lock is the sole producer and consumer. Only post a
    // bounded set of commands with distinct DMA leases before draining it.
    fn post(&mut self, cid: u16, mut cmd: [u32; 16]) {
        cmd[0] |= u32::from(cid) << 16;
        for (i, w) in cmd.into_iter().enumerate() {
            self.sq.put(usize::from(self.tail) * 16 + i, w);
        }
        self.tail = (self.tail + 1) % DEPTH;
    }
    fn kick(&self, bar: Bar, stride: usize) {
        let bell = 0x1000 + 2 * usize::from(self.id) * stride;
        fence(Ordering::Release);
        bar.put(bell, self.tail.into());
    }
    fn pending(&self) -> bool {
        (self.cq.get(usize::from(self.head) * 4 + 3) >> 16) & 1 == u32::from(self.phase)
    }
    fn wait(&self, bar: Bar, ticks: u64) -> Result<()> {
        crate::pci::device::wait_irq(0, self.irq, ticks, || {
            self.pending() || bar.get(0x1c) & 2 != 0
        })?;
        if bar.get(0x1c) & 2 != 0 {
            return Err("NVMe fatal status");
        }
        Ok(())
    }
    // Sample the phase before the acquire fence. Leave the CQ doorbell
    // untouched until the caller has consumed every available completion.
    fn consume(&mut self) -> Result<u16> {
        let word = usize::from(self.head) * 4;
        let status = self.cq.get(word + 3);
        if (status >> 16) & 1 != u32::from(self.phase) {
            return Err("NVMe completion phase changed");
        }
        fence(Ordering::Acquire);
        let source = self.cq.get(word + 2);
        if source >> 16 != u32::from(self.id) || source as u16 >= DEPTH {
            return Err("unexpected NVMe completion");
        }
        if status >> 17 != 0 {
            return Err("NVMe command failed");
        }
        self.head = (self.head + 1) % DEPTH;
        if self.head == 0 {
            self.phase = !self.phase;
        }
        Ok(status as u16)
    }
    fn acknowledge(&self, bar: Bar, stride: usize) {
        fence(Ordering::Release);
        bar.put(
            0x1000 + (2 * usize::from(self.id) + 1) * stride,
            self.head.into(),
        );
    }
    fn submit(&mut self, bar: Bar, stride: usize, cmd: [u32; 16]) -> Result<()> {
        self.cid = self.cid.wrapping_add(1);
        self.post(self.cid, cmd);
        self.kick(bar, stride);
        self.wait(bar, TIMEOUT)?;
        if self.consume()? != self.cid {
            return Err("unexpected NVMe completion");
        }
        self.acknowledge(bar, stride);
        Ok(())
    }
}

struct Controller {
    endpoint: Identity,
    bar: Bar,
    stride: usize,
    timeout: u64,
    admin: Queue,
    io: Queue,
    data: Dma,
    second: Dma,
    // Slot zero also serves Identify. No DMA page is shared by live CIDs.
    lookahead: arrayvec::ArrayVec<[Dma; 2], { SLOTS - 1 }>,
    ns: u32,
    blocks: u64,
    engine: Engine,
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
    fn ready(&mut self) -> Result<()> {
        if !self.engine.live() {
            return Err("NVMe offline");
        }
        if !self.endpoint.memory_mastering() {
            return Err(self.offline("NVMe endpoint unavailable"));
        }
        if self.bar.get(0x1c) & 15 != 1 || self.bar.get(0x14) & 1 == 0 {
            return Err(self.offline("NVMe controller state changed"));
        }
        Ok(())
    }

    fn offline(&mut self, reason: &'static str) -> &'static str {
        let _ = self.disable(); // retain all DMA pages while offline
        log::serial_puts("[nvme] offline: ");
        log::serial_puts(reason);
        log::serial_puts("\n");
        reason
    }

    fn disable(&mut self) -> bool {
        let b = self.bar;
        let timeout = self.timeout;
        self.engine.stop(self.endpoint, || {
            b.put(0x14, 0);
            wait(timeout, || b.get(0x1c) & 1 == 0 && b.get(0x14) & 1 == 0).is_ok()
        })
    }
    fn start(&mut self) -> Result<()> {
        let b = self.bar;
        if !self.endpoint.memory_enabled() {
            return Err("NVMe BAR changed");
        }
        b.put(0x14, 0);
        wait(self.timeout, || {
            b.get(0x1c) & 1 == 0 && b.get(0x14) & 1 == 0
        })?;
        b.put(0x24, u32::from(DEPTH - 1) * 0x10001);
        b.put64(0x28, self.admin.sq.addr());
        b.put64(0x30, self.admin.cq.addr());
        self.endpoint.start()?;
        let irq = self.endpoint.function.interrupt(b, 80);
        self.admin.irq = irq.is_some();
        self.io.irq = irq.is_some();
        b.put(0x14, 1 | (6 << 16) | (4 << 20));
        wait(self.timeout, || b.get(0x1c) & 3 != 0)?;
        if b.get(0x1c) & 3 != 1 {
            return Err("NVMe fatal status");
        }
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
        self.engine = Engine::Live;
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
        if !self.engine.live() {
            return Err("NVMe offline");
        }
        if !(1..=16).contains(&sectors)
            || (sectors != 1 && !matches!(op, 1 | 2))
            || lba
                .checked_add(sectors.into())
                .is_none_or(|end| end > self.blocks)
        {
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
        if slot == 0 {
            [&self.data, &self.second]
        } else {
            let pair = &self.lookahead[slot - 1];
            [&pair[0], &pair[1]]
        }
    }
    fn transfer(&mut self, op: u8, lba: u64, sectors: u32) -> Result<()> {
        let cmd = self.descriptor(op, lba, sectors, 0)?;
        self.ready()?;
        if let Err(e) = self.io.submit(self.bar, self.stride, cmd) {
            return Err(self.offline(e));
        }
        match op {
            0 => self.flushes += 1,
            1 => self.writes += u64::from(sectors),
            _ => self.reads += u64::from(sectors),
        }
        Ok(())
    }

    /// Validate the entire request before publishing its first command.
    /// Fill vacant slots as completions arrive, including behind a delayed
    /// peer. Any hardware error fences the engine with all pages retained.
    fn batch(&mut self, lba: u64, mut io: Batch<'_>) -> Result<usize> {
        let (op, len, addresses) = match &io {
            Batch::Read(out) => (2, out.len(), None),
            Batch::ReadAt(lbas, out) => (2, out.len(), Some(*lbas)),
            Batch::Write(data) => (1, data.len(), None),
        };
        let width = self.lookahead.len() + 1;
        let mut window = if let Some(lbas) = addresses {
            Window::indexed(lbas, len, width, self.blocks).ok_or("NVMe LBA outside namespace")?
        } else {
            if lba.checked_add(len as u64).is_none_or(|end| end > self.blocks.min(1 << 32)) {
                return Err("NVMe LBA outside namespace");
            }
            Window::new(len, width)
        };
        let mut peak = 0;
        let mut active = 0;
        loop {
            let now = crate::timer::ticks();
            let mut posted = false;
            while let Some(c) = window.issue(&mut self.io.cid, now) {
                if !posted { self.ready()?; }
                let at = addresses.map_or_else(|| lba + c.first as u64, |a| u64::from(a[c.first]));
                let cmd = self.descriptor(op, at, (c.end - c.first) as u32, c.slot)
                    .map_err(|e| self.offline(e))?;
                if let Batch::Write(data) = &io {
                    for (src, dst) in data[c.first..c.end].chunks(8).zip(self.buffers(c.slot)) {
                        // SAFETY: this pair has no outstanding command. Both
                        // copies finish before the submission release fence.
                        unsafe { dst.ptr().copy_from_nonoverlapping(src.as_ptr().cast(), src.len() * 512) };
                    }
                }
                self.io.post(c.cid, cmd);
                active += 1;
                posted = true;
            }
            if active == 0 { return Ok(peak); }
            if posted {
                peak = peak.max(active);
                self.io.kick(self.bar, self.stride);
            }
            let left = window.timeout(crate::timer::ticks(), TIMEOUT).unwrap();
            if left == 0 && !self.io.pending() { return Err(self.offline("controller timeout")); }
            self.io.wait(self.bar, left).map_err(|e| self.offline(e))?;
            loop {
                let cid = self.io.consume().map_err(|e| self.offline(e))?;
                let Some(c) = window.retire(cid) else {
                    return Err(self.offline("unexpected NVMe completion"));
                };
                let count = (c.end - c.first) as u64;
                if let Batch::Read(out) | Batch::ReadAt(_, out) = &mut io {
                    for (dst, src) in out[c.first..c.end].chunks_mut(8).zip(self.buffers(c.slot)) {
                        // SAFETY: the matching CQE and acquire fence retire
                        // this pair. Only disjoint pages can still be active.
                        unsafe { dst.as_mut_ptr().cast::<u8>().copy_from_nonoverlapping(src.ptr(), dst.len() * 512) };
                    }
                    self.reads += count;
                } else {
                    self.writes += count;
                }
                active -= 1;
                if active == 0 || !self.io.pending() { break; }
            }
            self.io.acknowledge(self.bar, self.stride);
            if window.timeout(crate::timer::ticks(), TIMEOUT) == Some(0) {
                return Err(self.offline("controller timeout"));
            }
        }
    }
}

enum Batch<'a> {
    Read(&'a mut [[u8; 512]]),
    ReadAt(&'a [u32], &'a mut [[u8; 512]]),
    Write(&'a [[u8; 512]]),
}

fn attach(dev: Function, ns: u32) -> Result<()> {
    let mut slot = CONTROLLER.lock();
    if slot.is_some() {
        return Err("NVMe controller already owned");
    }
    let endpoint = Identity::prepare(dev, 0x010802)?;
    let b = dev.bar0()?;
    if !endpoint.memory_enabled() {
        return Err("NVMe BAR changed");
    }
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
    let mut lookahead = arrayvec::ArrayVec::new();
    // Keep the original two-command footprint below 16 MiB free.
    // All grants precede bus mastering and unwind together on failure.
    let width = if crate::paging::available() < 4096 { 2 } else { SLOTS };
    for _ in 1..width {
        lookahead.push([Dma::new(dev, true)?, Dma::new(dev, true)?]);
    }
    let mut c = Controller {
        endpoint,
        bar: b,
        stride,
        timeout: (u64::from(cap >> 24) + 1) * 50,
        admin: Queue::new(dev, 0)?,
        io: Queue::new(dev, 1)?,
        data: Dma::new(dev, true)?,
        second: Dma::new(dev, true)?,
        lookahead,
        ns,
        blocks: 0,
        engine: Engine::Programming,
        reads: 0,
        writes: 0,
        flushes: 0,
    };
    let result = c.start();
    if result.is_err() {
        let _ = c.disable();
    }
    *slot = Some(c);
    result
}

#[cfg(feature = "installer-media")]
pub(crate) fn selected(dev: Function, ns: u32) -> bool {
    CONTROLLER
        .lock()
        .as_mut()
        .is_some_and(|c| c.endpoint.function == dev && c.ns == ns && c.ready().is_ok())
}

/// The driver owns one controller. Never guess between multiple controllers.
#[cfg(feature = "installer-media")]
pub(crate) fn discover() -> Result<()> {
    if let Some(c) = CONTROLLER.lock().as_ref() {
        // A failed command can still own DMA buffers. Never replace them on rescan.
        return c
            .engine
            .live()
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
        c.ready()?;
        if let Err(e) = c
            .admin
            .submit(c.bar, c.stride, command(6, 0, c.data.addr(), 1, 0))
        {
            let _ = c.disable();
            return Err(e);
        }
        let field = |offset, len| -> Result<alloc::string::String> {
            let bytes = unsafe { core::slice::from_raw_parts(c.data.ptr().add(offset), len) };
            let s = core::str::from_utf8(bytes).map_err(|_| "Invalid NVMe identity")?;
            crate::allocator::try_format(format_args!("{}", s.trim_matches([' ', '\0'])))
        };
        let model = field(24, 40)?;
        let serial = field(4, 20)?;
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
            crate::allocator::try_format(format_args!(
                "nvme@{:02x}:{:02x}.{:x}/{}",
                c.endpoint.function.0, c.endpoint.function.1, c.endpoint.function.2, c.ns
            ))?,
        ))
    })
    .ok()
}

pub(crate) fn init(dev: Function, ns: u32) -> Result<()> {
    if pci::read(dev.0, dev.1, dev.2, 8) >> 8 != 0x010802 {
        Err("selected function is not NVMe")
    } else {
        attach(dev, ns)
    }
}
fn with<T>(f: impl FnOnce(&mut Controller) -> Result<T>) -> Result<T> {
    f(CONTROLLER.lock().as_mut().ok_or("no NVMe controller")?)
}
pub(crate) fn read(lba: u32, out: &mut [u8; 512]) -> Result<()> {
    read_many(lba, core::slice::from_mut(out))
}
pub(crate) fn read_many(lba: u32, out: &mut [[u8; 512]]) -> Result<()> {
    with(|c| c.batch(lba.into(), Batch::Read(out)).map(|_| ()))
}
/// Queue one sector per supplied address, with independent DMA leases.
#[cfg(feature = "installed-system")]
pub(crate) fn read_at(lbas: &[u32], out: &mut [[u8; 512]]) -> Result<()> {
    with(|c| c.batch(0, Batch::ReadAt(lbas, out)).map(|_| ()))
}
pub(crate) fn write(lba: u32, data: &[u8; 512]) -> Result<()> {
    write_many(lba, core::slice::from_ref(data))
}
pub(crate) fn write_many(lba: u32, data: &[[u8; 512]]) -> Result<()> {
    with(|c| c.batch(lba.into(), Batch::Write(data)).map(|_| ()))
}
pub(crate) fn flush() -> Result<()> {
    with(|c| c.io(0, 0))
}
/// Non-destructive range check on the selected namespace. Do not expose its contents.
pub(crate) fn check() -> Result<()> {
    with(|c| {
        if !c.engine.live() {
            return Err("NVMe offline");
        }
        if c.io(2, c.blocks) != Err("NVMe LBA outside namespace") {
            return Err("invalid namespace bounds");
        }
        if c.blocks >= 16 {
            c.io(2, 8)?;
            let expected: [u32; 128] = core::array::from_fn(|i| c.data.get(i));
            for (i, &v) in expected.iter().enumerate() {
                c.second.put(i, !v);
            }
            c.transfer(2, 0, 16)?;
            if expected
                .iter()
                .enumerate()
                .any(|(i, v)| *v != c.second.get(i))
            {
                return Err("NVMe scatter read mismatch");
            }
        } else {
            c.io(2, 0)?;
        }
        if c.blocks >= 32 {
            let count = c.blocks.min(2 * u64::from(DEPTH) * SECTORS as u64 + 11) as usize;
            // Use one complete window at a time under pressure. The
            // controller lock prevents heap reclamation on this path.
            let mut sample = alloc::vec::Vec::new();
            let window = ((c.lookahead.len() + 1) * SECTORS).min(count);
            let mut chunk = count;
            if window < SLOTS * SECTORS || sample.try_reserve_exact(chunk).is_err() {
                chunk = window;
                sample.try_reserve_exact(chunk).map_err(|_| "no NVMe test memory")?;
            }
            sample.resize(chunk, [0u8; 512]);
            let start = c.blocks.min(1 << 32) - count as u64;
            let last = c.io.tail;
            let overrun = start + (count - chunk) as u64 + 1;
            if c.batch(overrun, Batch::Read(&mut sample)) != Err("NVMe LBA outside namespace")
                || c.io.tail != last { return Err("NVMe range preflight failed"); }
            let first = start as u32;
            let end = (start + count as u64 - 1) as u32;
            let addresses = [end, first, end, first + 11];
            if c.batch(0, Batch::ReadAt(&addresses, &mut sample[..3])).is_ok()
                || c.io.tail != last { return Err("NVMe indexed preflight failed"); }
            let depth = addresses.len().min(c.lookahead.len() + 1);
            if c.batch(0, Batch::ReadAt(&addresses, &mut sample[..4]))? != depth {
                return Err("NVMe indexed queue depth");
            }
            for (&addr, sector) in addresses.iter().zip(&sample) {
                c.io(2, addr.into())?;
                // SAFETY: the single read is complete and no slot owns the page.
                if sector != unsafe { &*c.data.ptr().cast::<[u8; 512]>() } {
                    return Err("NVMe indexed read mismatch");
                }
            }
            log::serial_puts("[nvme] indexed reads verified\n");
            let mut peak = 0;
            for first in (0..count).step_by(chunk) {
                let at = start + first as u64;
                let out = &mut sample[..chunk.min(count - first)];
                peak = peak.max(c.batch(at, Batch::Read(out))?);
                for (i, data) in out.chunks(8).enumerate() {
                    c.transfer(2, at + (8 * i) as u64, data.len() as u32)?;
                    for (j, sector) in data.iter().enumerate() {
                        // SAFETY: single-PRP transfer has completed.
                        if sector != unsafe { &*c.data.ptr().cast::<[u8; 512]>().add(j) } {
                            return Err("NVMe queued read mismatch");
                        }
                    }
                }
            }
            log::serial_puts("[nvme] queued sectors=");
            log::serial_put_dec(count as u64);
            log::serial_puts(" peak=");
            log::serial_put_dec(peak as u64);
            log::serial_puts("\n");
            log::serial_puts("[nvme] concurrent PRP reads verified\n");
        }
        c.io(2, c.blocks - 1)
    })
}
pub(crate) fn available() -> bool {
    CONTROLLER.lock().as_ref().is_some_and(|c| c.engine.live())
}
pub(crate) fn capacity() -> Option<usize> {
    CONTROLLER
        .lock()
        .as_ref()
        .filter(|c| c.engine.live())
        .and_then(|c| c.blocks.try_into().ok())
}
pub(crate) fn counts() -> (u64, u64, u64) {
    CONTROLLER
        .lock()
        .as_ref()
        .map_or((0, 0, 0), |c| (c.reads, c.writes, c.flushes))
}
pub(crate) fn shutdown() {
    let mut slot = CONTROLLER.lock();
    let Some(c) = slot.as_mut() else { return };
    let mut clean = false;
    if c.engine.live() {
        if c.endpoint.memory_mastering() && c.io(0, 0).is_ok() && c.endpoint.memory_mastering() {
            c.bar.put(0x14, (c.bar.get(0x14) & !(3 << 14)) | 1 << 14);
            clean = wait(c.timeout, || c.bar.get(0x1c) & 14 == 8).is_ok();
            if !clean {
                log::serial_puts("[nvme] shutdown notification timeout\n");
            }
        } else {
            log::serial_puts("[nvme] shutdown flush failed\n");
        }
    }
    // A failed flush must still attempt both controller and PCI fences.
    // Failed I/O never authorizes reuse of an unconfirmed queue.
    if c.disable() {
        *slot = None;
        if clean {
            log::serial_puts("[nvme] flushed and shut down\n");
        }
        log::serial_puts("[nvme] stopped, DMA retired\n");
    } else {
        log::serial_puts("[nvme] stop uncertain; DMA retained\n");
    }
}

pub(crate) fn check_suspend() -> Result<()> {
    if CONTROLLER
        .lock()
        .as_ref()
        .is_some_and(|c| c.engine == Engine::Quarantined)
    {
        return Err("NVMe DMA ownership uncertain; restart required");
    }
    Ok(())
}
