//! RESOURCE_ATTACH_BACKING takes a list of physical segments. Split the
//! upload into 256 KiB runs; even a 12 MiB scanout fits the control packet.
use super::queue::Queue;
use crate::pci::{device::{Function, Result}, dma::DmaBuffer};
use alloc::vec::Vec;

const RUN_PIXELS: usize = 1 << 16;
pub(super) const MAX_PIXELS: usize = 3_145_728;
const MAX_RUNS: usize = MAX_PIXELS.div_ceil(RUN_PIXELS);
const _: () = assert!(24 + 4 * (2 + 4 * MAX_RUNS) <= 2048);

#[derive(Default)]
pub(super) struct Scanout(Vec<DmaBuffer>);

impl Scanout {
    pub(super) fn new(device: Function, pixels: usize) -> Result<Self> {
        if !(1..=MAX_PIXELS).contains(&pixels) { return Err("unsupported scanout size"); }
        let mut runs = Vec::new();
        runs.try_reserve_exact(pixels.div_ceil(RUN_PIXELS)).map_err(|_| "no scanout metadata")?;
        for i in (0..pixels).step_by(RUN_PIXELS) {
            runs.push(DmaBuffer::for_device(device, 4 * (pixels - i).min(RUN_PIXELS))
                .ok_or("insufficient scanout memory")?);
        }
        Ok(Self(runs))
    }

    pub(super) fn attach(&self, queue: &mut Queue, resource: u32) -> Result<()> {
        let mut args = [0; 2 + 4 * MAX_RUNS];
        args[0] = resource;
        args[1] = self.0.len() as u32;
        for (run, entry) in self.0.iter().zip(args[2..].chunks_exact_mut(4)) {
            let addr = run.phys();
            entry.copy_from_slice(&[addr as u32, (addr >> 32) as u32, run.len() as u32, 0]);
        }
        queue.cmd(0x106, 0, &args[..2 + 4 * self.0.len()], 0x1100, 24)
    }

    pub(super) fn read(&self, i: usize) -> u32 {
        self.0[i / RUN_PIXELS].read(4 * (i % RUN_PIXELS))
    }

    pub(super) fn row(&mut self, start: usize, source: &[u32], scale: usize) {
        let mut done = 0;
        while done < source.len() * scale {
            let index = start + done;
            let run = &mut self.0[index / RUN_PIXELS];
            let off = index % RUN_PIXELS;
            let count = (RUN_PIXELS - off).min(source.len() * scale - done);
            assert!(4 * (off + count) <= run.len());
            // SAFETY: queue commands are fenced before the next CPU write.
            // Only the upload resource uses this run; readback uses probe.
            let dst = unsafe { core::slice::from_raw_parts_mut((run.virt() as *mut u32).add(off), count) };
            if scale == 1 {
                dst.copy_from_slice(&source[done..done + count]);
            } else {
                for (j, pixel) in dst.iter_mut().enumerate() { *pixel = source[(done + j) / scale]; }
            }
            done += count;
        }
    }
}
