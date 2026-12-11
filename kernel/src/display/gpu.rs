//! Opt-in secondary VirtIO GPU scanout. CPU composition remains authoritative.
use super::queue::Queue;
use crate::{
    framebuffer as fb, limine,
    pci::device::{Dma, Result},
    sync::SpinLock,
};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use voryael_ui::geometry::Rect;

const OK: u32 = 0x1100;
const RESOURCE: u32 = 1;
const DISCONNECTED: &str = "no enabled scanout";
static GPU: SpinLock<Option<Gpu>> = SpinLock::new(None);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static LISTENING: AtomicBool = AtomicBool::new(false);
static RECOVER: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Gpu {
    queue: Queue,
    backing: Vec<u32>,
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
    enabled_heads: u16,
}
impl Gpu {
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
    fn configure(&mut self) -> Result<()> {
        self.queue.start()?;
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
            || self.width * self.height > 3_145_728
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
        self.backing.clear();
        let pixels = self.width * self.height;
        self.backing
            .try_reserve_exact(pixels)
            .map_err(|_| "insufficient scanout memory")?;
        self.backing.resize(pixels, 0);
        let w = self.width as u32;
        let h = self.height as u32;
        self.queue.cmd(0x101, 0, &[RESOURCE, 2, w, h], OK, 24)?;
        // The global allocator's arena is in the contiguous Limine kernel image.
        let phys = limine::physical(self.backing.as_ptr() as usize);
        self.queue.cmd(
            0x106,
            0,
            &[RESOURCE, 1, phys as u32, (phys >> 32) as u32, w * h * 4, 0],
            OK,
            24,
        )?;
        self.queue
            .cmd(0x103, 0, &[0, 0, w, h, self.head, RESOURCE], OK, 24)?;
        Ok(())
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
        for row in 0..r.h {
            let src = (r.y as usize + row) * stride + r.x as usize;
            let src = &frame[src..src + r.w];
            for sub in 0..self.scale {
                let dst = (y + row * self.scale + sub) * self.width + x;
                let dst = &mut self.backing[dst..dst + width];
                if self.scale == 1 {
                    dst.copy_from_slice(src)
                } else {
                    for (&pixel, block) in src.iter().zip(dst.chunks_exact_mut(self.scale)) {
                        block.fill(pixel);
                    }
                }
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
fn halt(g: &Gpu) {
    LISTENING.store(false, Ordering::Release);
    ACTIVE.store(false, Ordering::Release);
    let _ = g.queue.reset();
    // Queue, probe and scanout backing remain owned, even on reset timeout.
    RECOVER.store(true, Ordering::Release);
}
pub fn paint(frame: &[u32], stride: usize, r: Rect) {
    let mut slot = GPU.lock();
    if let Some(g) = slot.as_mut() {
        if let Err(e) = g.paint(frame, stride, r) {
            halt(g);
            crate::diagnostics::serial_puts(e);
        }
    }
}
fn configure(g: &mut Gpu) -> Result<(usize, usize)> {
    match g.configure() {
        Ok(()) => {
            LISTENING.store(true, Ordering::Release);
            fb::clear(0);
            RECOVER.store(false, Ordering::Release);
            ACTIVE.store(true, Ordering::Release);
            Ok(g.geometry())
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
        *slot = Some(Gpu {
            queue: Queue::discover()?,
            probe: Dma::new(true)?,
            backing: Vec::new(),
            width: 0,
            height: 0,
            head: 0,
            scale: 1,
            firmware_scale: 1,
            extend: false,
            left: false,
            edid: false,
            submissions: 0,
            enabled_heads: 0,
        });
    }
    let g = slot.as_mut().unwrap();
    match args {
        "status" => {
            return Ok(format!(
                "GPU head {} {}x{} at {}x, EDID {}, flushes {}, VirGL {}; enabled mask {:#06x}",
                g.head,
                g.width,
                g.height,
                g.scale,
                g.edid,
                g.submissions,
                g.queue.features & 1 != 0,
                g.enabled_heads
            ))
        }
        "clear" if active() => {
            if g.queue.features & 1 == 0 {
                return Err("VirGL not negotiated");
            }
            let result = g.clear_test();
            if result.is_err() {
                halt(g)
            }
            return result;
        }
        "off" => {
            halt(g);
            return Ok("CPU firmware output".into());
        }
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
        _ => return Err("gpu on|extend|off|left|right|1x|2x|status|clear"),
    }
    let size = configure(g)?;
    drop(slot);
    crate::wm::on_display_change(size.0, size.1);
    Ok(format!("VirtIO desktop {}x{}", size.0, size.1))
}
pub fn poll() {
    if RECOVER.swap(false, Ordering::AcqRel) {
        let (w, h) = fb::dimensions();
        crate::wm::on_display_change(w, h);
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
        if let Ok((w, h)) = size {
            crate::wm::on_display_change(w, h)
        }
    }
}
/// Direct firmware UIs (including the session lock) must revoke both scanouts.
pub(crate) fn firmware_console() {
    if LISTENING.load(Ordering::Acquire) {
        if let Some(g) = GPU.lock().as_ref() {
            halt(g);
        }
        poll();
    }
}
