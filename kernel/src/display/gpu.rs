//! Opt-in secondary VirtIO GPU scanout. CPU composition remains authoritative.
use super::{queue::Queue, scanout::{Scanout, MAX_PIXELS}};
use crate::{
    framebuffer as fb, wm::Viewport,
    pci::device::{Dma, Identity, Result},
    sync::SpinLock,
};
use alloc::{format, string::String};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use voryael_ui::geometry::Rect;

const OK: u32 = 0x1100;
const RESOURCE: u32 = 1;
// Separate from the transient diagnostic context/resource (1/2).
const DESKTOP: u32 = 3;
const TEXTURE: u32 = 4;
const DISCONNECTED: &str = "no enabled scanout";
static GPU: SpinLock<Option<Gpu>> = SpinLock::new(None);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static LISTENING: AtomicBool = AtomicBool::new(false);
static RECOVER: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Gpu {
    queue: Queue,
    backing: Scanout,
    probe: Dma,
    width: usize,
    height: usize,
    head: u32,
    scale: usize,
    firmware_scale: usize,
    extend: bool,
    left: bool,
    edid: bool,
    submissions: u64,
    blit: bool,
    blits: u64,
    enabled_heads: u16,
    quarantined: bool,
}
impl Gpu {
    fn new(queue: Queue) -> Result<Self> {
        Ok(Self {
            probe: Dma::new(queue.identity.function, true)?,
            queue, backing: Scanout::default(),
            width: 0, height: 0, head: 0, scale: 1, firmware_scale: 1,
            extend: false, left: false, edid: false, submissions: 0,
            blit: false, blits: 0, enabled_heads: 0, quarantined: false,
        })
    }

    fn geometry(&self) -> (usize, usize) {
        let (w, h) = (self.width / self.scale, self.height / self.scale);
        if self.extend {
            let (fw, fh) = fb::dimensions();
            (
                fw / self.firmware_scale + w,
                (fh / self.firmware_scale).min(h),
            )
        } else {
            (w, h)
        }
    }
    fn origin(&self) -> usize {
        if self.extend && !self.left {
            fb::dimensions().0 / self.firmware_scale
        } else {
            0
        }
    }
    fn configure(&mut self) -> Result<Viewport> {
        self.queue.start()?;
        // start() successfully reset the previous queue and all resources.
        self.backing = Scanout::default();
        self.queue.cmd(0x100, 0, &[], 0x1101, 408)?;
        self.enabled_heads = (0..16)
            .filter(|i| self.queue.response(6 + 6 * i + 4) != 0)
            .fold(0, |mask, i| mask | (1 << i));
        if self.enabled_heads == 0 {
            return Err(DISCONNECTED);
        }
        let head = if self.enabled_heads & (1 << self.head) != 0 {
            self.head as usize
        } else {
            self.enabled_heads.trailing_zeros() as usize
        };
        self.head = head as u32;
        self.width = self.queue.response(8 + 6 * head) as usize;
        self.height = self.queue.response(9 + 6 * head) as usize;
        let (w, h) = self.geometry();
        if !(640..=super::MAX_WIDTH).contains(&w)
            || !(480..=super::MAX_HEIGHT).contains(&h)
            || self.width > 3840
            || self.height > 2160
            || self.width * self.height > MAX_PIXELS
        {
            return Err("unsupported output geometry");
        }
        self.edid = false;
        if self.queue.features & 2 != 0 {
            self.queue.cmd(0x10a, 0, &[self.head, 0], 0x1104, 160)?;
            let size = self.queue.response(6);
            let mut edid = [0; 128];
            for (i, c) in edid.chunks_exact_mut(4).enumerate() {
                c.copy_from_slice(&self.queue.response(8 + i).to_le_bytes())
            }
            self.edid = (128..=1024).contains(&size)
                && edid[..8] == [0, 255, 255, 255, 255, 255, 255, 0]
                && edid.iter().fold(0u8, |a, b| a.wrapping_add(*b)) == 0;
        }
        let viewport = Viewport::prepare(w, h, true)?;
        let scale = if self.blit { self.scale } else { 1 };
        let pixels = (self.width / scale) * (self.height / scale);
        self.backing = Scanout::new(self.queue.identity.function, pixels)?;
        let w = self.width as u32;
        let h = self.height as u32;
        self.queue.cmd(0x101, 0, &[RESOURCE, 2, w, h], OK, 24)?;
        let upload = if self.blit {
            if self.queue.features & 1 == 0
                || !w.is_multiple_of(scale as u32)
                || !h.is_multiple_of(scale as u32)
            {
                return Err("unsupported VirGL layout");
            }
            let mut context = [0; 18];
            context[0] = 4;
            context[2] = u32::from_le_bytes(*b"desk");
            self.queue.cmd(0x200, DESKTOP, &context, OK, 24)?;
            // BGRX8 2D texture, sampler view + render target, Y zero at top.
            self.queue.cmd(
                0x204,
                0,
                &[
                    TEXTURE,
                    2,
                    2,
                    10,
                    w / scale as u32,
                    h / scale as u32,
                    1,
                    1,
                    0,
                    0,
                    1,
                    0,
                ],
                OK,
                24,
            )?;
            for id in [RESOURCE, TEXTURE] {
                self.queue.cmd(0x202, DESKTOP, &[id, 0], OK, 24)?;
            }
            TEXTURE
        } else {
            RESOURCE
        };
        self.backing.attach(&mut self.queue, upload)?;
        self.queue
            .cmd(0x103, 0, &[0, 0, w, h, self.head, RESOURCE], OK, 24)?;
        Ok(viewport)
    }
    fn paint(&mut self, frame: &[u32], stride: usize, r: Rect) -> Result<()> {
        if stride == 0 {
            return Ok(());
        }
        let Some(r) = r.intersection(Rect::new(0, 0, stride, frame.len() / stride)) else {
            return Ok(());
        };
        let origin = self.origin();
        let bounds = Rect::new(
            origin as i32,
            0,
            self.width / self.scale,
            self.height / self.scale,
        );
        if self.extend {
            let fw_x = if self.left { bounds.w } else { 0 };
            fb::present_scaled(frame, stride, r, fw_x, self.firmware_scale);
        }
        let Some(r) = r.intersection(bounds) else {
            return Ok(());
        };
        let x = (r.x as usize - origin) * self.scale;
        let y = r.y as usize * self.scale;
        let width = r.w * self.scale;
        if self.blit {
            let pitch = bounds.w;
            let sx = r.x as usize - origin;
            let sy = r.y as usize;
            for j in 0..r.h {
                let src = (sy + j) * stride + r.x as usize;
                let dst = (sy + j) * pitch + sx;
                self.backing.row(dst, &frame[src..src + r.w], 1);
            }
            let offset = ((sy * pitch + sx) * 4) as u32;
            let (sx, sy, sw, sh) = (sx as u32, sy as u32, r.w as u32, r.h as u32);
            self.queue.cmd(
                0x205,
                DESKTOP,
                &[
                    sx,
                    sy,
                    0,
                    sw,
                    sh,
                    1,
                    offset,
                    0,
                    TEXTURE,
                    0,
                    pitch as u32 * 4,
                    0,
                ],
                OK,
                24,
            )?;
            let (dx, dy, dw, dh) = (x as u32, y as u32, width as u32, (r.h * self.scale) as u32);
            // VIRGL_CCMD_BLIT, nearest, RGBA mask. All three commands are
            // fenced before recycling the upload rectangle or changing mode.
            self.queue.cmd(
                0x207,
                DESKTOP,
                &[
                    22 * 4,
                    0,
                    (21 << 16) | 16,
                    15,
                    0,
                    0,
                    RESOURCE,
                    0,
                    2,
                    dx,
                    dy,
                    0,
                    dw,
                    dh,
                    1,
                    TEXTURE,
                    0,
                    2,
                    sx,
                    sy,
                    0,
                    sw,
                    sh,
                    1,
                ],
                OK,
                24,
            )?;
            self.queue
                .cmd(0x104, 0, &[dx, dy, dw, dh, RESOURCE, 0], OK, 24)?;
            self.blits += 1;
            self.submissions += 1;
            return Ok(());
        }
        for row in 0..r.h {
            let src = (r.y as usize + row) * stride + r.x as usize;
            let src = &frame[src..src + r.w];
            for sub in 0..self.scale {
                let dst = (y + row * self.scale + sub) * self.width + x;
                self.backing.row(dst, src, self.scale);
            }
        }
        let rect = [x as u32, y as u32, width as u32, (r.h * self.scale) as u32];
        let [x, y, w, h] = rect;
        let offset = (y * self.width as u32 + x) * 4;
        self.queue
            .cmd(0x105, 0, &[x, y, w, h, offset, 0, RESOURCE, 0], OK, 24)?;
        self.queue
            .cmd(0x104, 0, &[x, y, w, h, RESOURCE, 0], OK, 24)?;
        self.submissions += 1;
        Ok(())
    }
    fn verify_blit(&mut self) -> Result<String> {
        // EGL scanouts have no QMP CPU surface. Read small, tightly packed
        // tiles back from the actual output texture, not the upload buffer.
        let phys = self.probe.addr();
        let q = &mut self.queue;
        q.cmd(
            0x106,
            0,
            &[RESOURCE, 1, phys as u32, (phys >> 32) as u32, 4096, 0],
            OK,
            24,
        )?;
        let mut errors = 0;
        let mut varied = false;
        let mut first = None;
        for (u, v) in [(1, 1), (3, 2), (4, 4), (5, 6), (7, 7)] {
            let x = self.width * u / 8;
            let y = self.height * v / 8;
            q.cmd(
                0x206,
                DESKTOP,
                &[
                    x as u32, y as u32, 0, 32, 32, 1, 0, 0, RESOURCE, 0, 128, 4096,
                ],
                OK,
                24,
            )?;
            for i in 0..1024 {
                let src = (y + i / 32) / self.scale * (self.width / self.scale)
                    + (x + i % 32) / self.scale;
                let rgb = self.probe.get(i) & 0xffffff;
                varied |= *first.get_or_insert(rgb) != rgb;
                errors += usize::from(rgb != self.backing.read(src) & 0xffffff);
            }
        }
        q.cmd(0x107, 0, &[RESOURCE, 0], OK, 24)?;
        if errors != 0 || !varied {
            return Err("VirGL desktop readback mismatch");
        }
        Ok("VirGL desktop: 5120 scaled pixels verified".into())
    }
    fn clear_test(&mut self) -> Result<String> {
        if self.queue.features & 1 == 0 {
            return Err("VirGL not negotiated");
        }
        // A private 4x4 BGRA render target, fenced clear, then GPU-to-guest readback.
        let q = &mut self.queue;
        let mut name = [0u32; 18];
        name[0] = 4;
        name[2] = u32::from_le_bytes(*b"test");
        q.cmd(0x200, 1, &name, OK, 24)?;
        q.cmd(0x204, 0, &[2, 2, 1, 2, 4, 4, 1, 1, 0, 0, 0, 0], OK, 24)?;
        for i in 0..16 {
            self.probe.put(i, 0)
        }
        let phys = self.probe.addr();
        q.cmd(
            0x106,
            0,
            &[2, 1, phys as u32, (phys >> 32) as u32, 64, 0],
            OK,
            24,
        )?;
        q.cmd(0x202, 1, &[2, 0], OK, 24)?;
        let start = unsafe { core::arch::x86_64::_rdtsc() };
        // CREATE_OBJECT(surface 1), SET_FRAMEBUFFER_STATE, CLEAR(color0 = red).
        let cmds = [
            19 * 4,
            0,
            0x00050801,
            1,
            2,
            1,
            0,
            0,
            0x00030005,
            1,
            0,
            1,
            0x00080007,
            4,
            0x3f800000,
            0,
            0,
            0x3f800000,
            0,
            0,
            0,
        ];
        q.cmd(0x207, 1, &cmds, OK, 24)?;
        let cycles = unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(start);
        q.cmd(0x206, 1, &[0, 0, 0, 4, 4, 1, 0, 0, 2, 0, 0, 0], OK, 24)?;
        let matched = (0..16).all(|i| self.probe.get(i) == 0xffff0000);
        q.cmd(0x203, 1, &[2, 0], OK, 24)?;
        q.cmd(0x201, 1, &[], OK, 24)?;
        q.cmd(0x102, 0, &[2, 0], OK, 24)?;
        if !matched {
            return Err("VirGL clear readback mismatch");
        }
        Ok(format!(
            "VirGL: 16 red pixels verified; fenced submit {cycles} guest TSC ticks"
        ))
    }
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}
/// True only for a configured, active VirGL presentation path.
pub fn blitting() -> bool {
    active() && GPU.lock().as_ref().is_some_and(|g| g.blit)
}
pub fn split() -> Option<usize> {
    if !active() {
        return None;
    }
    let slot = GPU.lock();
    let g = slot.as_ref()?;
    g.extend.then(|| {
        if g.left {
            g.width / g.scale
        } else {
            fb::dimensions().0 / g.firmware_scale
        }
    })
}
fn halt(g: &mut Gpu) -> bool {
    LISTENING.store(false, Ordering::Release);
    ACTIVE.store(false, Ordering::Release);
    // Keep DMA storage pinned on timeout. A completed reset releases the
    // large scanout allocation before the next credential KDF.
    let stopped = !g.quarantined && g.queue.reset().is_ok();
    if stopped {
        g.backing = Scanout::default();
    } else if !g.quarantined {
        g.quarantined = true;
        crate::diagnostics::serial_puts("[gpu] reset uncertain; DMA retained\n");
    }
    g.blit = false;
    RECOVER.store(true, Ordering::Release);
    stopped
}
pub fn paint(frame: &[u32], stride: usize, r: Rect) {
    if !active() { return; }
    let mut slot = GPU.lock();
    if let Some(g) = slot.as_mut() {
        if let Err(e) = g.paint(frame, stride, r) {
            halt(g);
            crate::diagnostics::serial_puts(e);
        }
    }
}
fn configure(g: &mut Gpu) -> Result<Viewport> {
    if g.quarantined { return Err("GPU DMA ownership uncertain; restart required"); }
    match g.configure() {
        Ok(viewport) => {
            LISTENING.store(true, Ordering::Release);
            fb::clear(0);
            RECOVER.store(false, Ordering::Release);
            ACTIVE.store(true, Ordering::Release);
            Ok(viewport)
        }
        Err(DISCONNECTED) => {
            ACTIVE.store(false, Ordering::Release);
            LISTENING.store(true, Ordering::Release);
            RECOVER.store(true, Ordering::Release);
            Err(DISCONNECTED)
        }
        Err(e) => {
            halt(g);
            Err(e)
        }
    }
}
pub fn command(args: &str) -> Result<String> {
    if (crate::wm::safe_mode() || !crate::wm::initialized()) && args != "status" {
        return Err("safe graphics: firmware only");
    }
    let mut slot = GPU.lock();
    if args == "status" && !active() {
        return Ok("CPU firmware output".into());
    }
    if slot.is_none() {
        if !matches!(args, "on" | "extend") {
            return Err("gpu on|extend|off|left|right|1x|2x|status|clear");
        }
        *slot = Some(Gpu::new(Queue::discover()?)?);
    }
    let g = slot.as_mut().unwrap();
    if g.quarantined { return Err("GPU DMA ownership uncertain; restart required"); }
    match args {
        "status" => {
            return Ok(format!(
                "GPU head {} {}x{} at {}x, EDID {}, flushes {}, VirGL {}; enabled mask {:#06x}; blit {} ({})",
                g.head,
                g.width,
                g.height,
                g.scale,
                g.edid,
                g.submissions,
                g.queue.features & 1 != 0,
                g.enabled_heads, g.blit, g.blits
            ))
        }
        "verify" if active() && g.blit && g.width >= 256 && g.height >= 256 => {
            let result = g.verify_blit();
            if result.is_err() { halt(g); }
            return result;
        }
        "clear" if active() => {
            if g.queue.features & 1 == 0 {
                return Err("VirGL not negotiated");
            }
            let result = g.clear_test();
            if result.is_err() {
                halt(g);
            }
            return result;
        }
        "off" => {
            if !halt(g) { return Err("GPU reset unconfirmed"); }
            return Ok("CPU firmware output".into());
        }
        "blit" if active() && g.queue.features & 1 != 0 => g.blit = true,
        "blit" => return Err("enable a VirGL display first"),
        "2d" if active() => g.blit = false,
        "on" => g.extend = false,
        "extend" => g.extend = true,
        "left" => g.left = true,
        "right" => g.left = false,
        "1x" => g.scale = 1,
        "2x" => g.scale = 2,
        "primary 1x" => g.firmware_scale = 1,
        "primary 2x" => g.firmware_scale = 2,
        s if s.starts_with("head ") && active() => {
            let id = s[5..].parse::<u32>().map_err(|_| "invalid scanout ID")?;
            if id >= 16 || (g.enabled_heads & (1 << id)) == 0 {
                return Err("scanout not enabled");
            }
            g.head = id;
        }
        _ => return Err("gpu on|extend|off|left|right|1x|2x|status|clear|blit|verify|2d"),
    }
    let viewport = configure(g)?;
    let size = g.geometry();
    drop(slot);
    crate::wm::on_display_change(viewport);
    Ok(format!("VirtIO desktop {}x{}", size.0, size.1))
}
pub fn poll() {
    if RECOVER.swap(false, Ordering::AcqRel) {
        let (w, h) = fb::dimensions();
        if let Ok(plan) = Viewport::prepare(w, h, false) {
            crate::wm::on_display_change(plan);
        }
    }
    let now = crate::timer::ticks();
    if !LISTENING.load(Ordering::Acquire) || now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + 50, Ordering::Relaxed);
    let mut slot = GPU.lock();
    let g = slot.as_mut().unwrap();
    if g.queue.device.get(0) & 1 != 0 {
        g.queue.device.put(4, 1);
        let size = configure(g);
        drop(slot);
        if let Ok(plan) = size {
            crate::wm::on_display_change(plan)
        }
    }
}
/// Direct firmware UIs (including the session lock) must revoke both scanouts.
pub(crate) fn firmware_console() {
    if let Err(e) = suspend() {
        crate::diagnostics::record(format_args!("[gpu] {e}\n"), false);
    }
}

/// Preserve only presentation policy. Even the three command, response
/// and probe pages must lose their translations before standby.
struct Selection {
    identity: Identity,
    head: u32,
    scale: usize,
    firmware_scale: usize,
    extend: bool,
    left: bool,
    blit: bool,
    submissions: u64,
    blits: u64,
}

pub(crate) struct Suspended(Option<Selection>);

pub(crate) fn check_suspend() -> Result<()> {
    if GPU.lock().as_ref().is_some_and(|g| g.quarantined) {
        return Err("GPU DMA ownership uncertain; restart required");
    }
    Ok(())
}

impl Suspended {
    pub(crate) fn resume(self) -> Result<()> {
        let Some(s) = self.0 else { return Ok(()) };
        let viewport = {
            let mut slot = GPU.lock();
            if slot.is_some() { return Err("GPU already assigned"); }
            let g = slot.insert(Gpu::new(Queue::open(s.identity)?)?);
            g.head = s.head;
            g.scale = s.scale;
            g.firmware_scale = s.firmware_scale;
            g.extend = s.extend;
            g.left = s.left;
            g.blit = s.blit;
            g.submissions = s.submissions;
            g.blits = s.blits;
            configure(g)?
        };
        crate::wm::on_display_change(viewport);
        Ok(())
    }
}

/// Explicitly revoke the scanout before reset: a reset alone can leave
/// the last image visible. A failed reset keeps all DMA backing pinned.
pub(crate) fn suspend() -> Result<Suspended> {
    let (selection, ok) = {
        let mut slot = GPU.lock();
        let Some(g) = slot.as_mut() else { return Ok(Suspended(None)) };
        if g.quarantined { return Err("GPU DMA ownership uncertain; restart required"); }
        let selection = LISTENING.load(Ordering::Acquire).then_some(Selection {
            identity: g.queue.identity, head: g.head, scale: g.scale,
            firmware_scale: g.firmware_scale, extend: g.extend, left: g.left,
            blit: g.blit, submissions: g.submissions, blits: g.blits,
        });
        let revoked = !active() || (g.queue.identity.memory_enabled() &&
            g.queue.cmd(0x103, 0, &[0, 0, 0, 0, g.head, 0], OK, 24).is_ok());
        let stopped = halt(g);
        if stopped { *slot = None; }
        (selection, stopped && revoked)
    };
    poll();
    if !ok { return Err("scanout retirement unconfirmed"); }
    Ok(Suspended(selection))
}
