//! Linear supervisor alias for the single BSP-owned native thread group.
//! Populate 4 KiB leaves from independently reclaimable 64 KiB buddy runs.
//! Never hand a pointer into this window to DMA or to a device callback.
use super::{NX, PAGE, REGIONS};
use crate::{limine, paging::Extent};
use core::{arch::asm, ops::Range, ptr};

const SLOT: usize = 507;
pub(super) const BASE: usize = 0xffff_0000_0000_0000 | SLOT << 39;
const WIDTH: usize = Extent::PAGES;
const PAGES: usize = REGIONS * 512;
const _: () = assert!(WIDTH == u16::BITS as usize);

#[repr(C, align(4096))]
struct Tables {
    pdpt: [u64; 512],
    pd: [u64; 512],
    leaves: [u64; PAGES],
}
// Hardware may set A/D bits. Access live page tables through volatile raw
// pointers, never a shared Rust reference covering the hardware writes.
static mut TABLES: Tables = Tables {
    pdpt: [0; 512], pd: [0; 512], leaves: [0; PAGES],
};

#[cfg(feature = "native-run")]
pub(super) unsafe fn install(root: *mut u64) -> Result<(), &'static str> {
    let dest = root.add(SLOT);
    let top = limine::physical(ptr::addr_of!(TABLES.pdpt) as usize);
    let old = dest.read_volatile();
    if old != 0 {
        // The BSP installs it once. Later launches may see hardware A.
        return if old & !32 == top | 3 | NX { Ok(()) } else { Err("native window occupied") };
    }
    TABLES.pdpt[0] = limine::physical(ptr::addr_of!(TABLES.pd) as usize) | 3 | NX;
    for i in 0..REGIONS {
        TABLES.pd[i] = limine::physical(ptr::addr_of!(TABLES.leaves[i * 512]) as usize) | 3 | NX;
    }
    dest.write_volatile(top | 3 | NX);
    Ok(())
}

fn leaf(i: usize) -> *mut u64 {
    assert!(i < PAGES);
    unsafe { ptr::addr_of_mut!(TABLES.leaves).cast::<u64>().add(i) }
}

fn invalidate(i: usize) {
    unsafe { asm!("invlpg [{}]", in(reg) BASE + i * PAGE, options(nostack)) };
}

fn reload() {
    // Neither PCIDE nor PGE is enabled. AP user slices have restored
    // kernel CR3 and joined; the only AP supervisor use is cleared below.
    unsafe { asm!("mov {r}, cr3", "mov cr3, {r}", r = out(reg) _, options(nostack)) };
}

struct Chunk {
    run: Option<Extent>,
    live: u16,
}

pub(super) struct Window {
    chunks: [Chunk; PAGES / WIDTH],
}

impl Window {
    pub(super) const fn new() -> Self {
        Self { chunks: [const { Chunk { run: None, live: 0 } }; PAGES / WIDTH] }
    }

    /// Reserve an entire operation before changing PTEs. Empty chunks have
    /// no published aliases, so a failed multi-run reservation rolls back.
    pub(super) fn reserve(&mut self, pages: Range<usize>) -> Result<(), &'static str> {
        let chunks = &mut self.chunks[pages.start / WIDTH..pages.end.div_ceil(WIDTH)];
        for i in 0..chunks.len() {
            if chunks[i].run.is_some() { continue; }
            let Some(run) = Extent::acquire() else {
                for chunk in &mut chunks[..i] {
                    if chunk.live == 0 { chunk.run = None; }
                }
                return Err("native frame limit");
            };
            chunks[i].run = Some(run);
        }
        Ok(())
    }

    pub(super) fn physical(&self, i: usize) -> u64 {
        self.chunks[i / WIDTH].run.as_ref().unwrap().physical() + ((i % WIDTH) * PAGE) as u64
    }

    /// A broker read of an untouched reservation needs no private RAM. Only
    /// insert an absent alias; outstanding immutable slices stay valid.
    pub(super) fn zero_alias(&self, i: usize, zero: u64) {
        let pte = leaf(i);
        unsafe {
            if pte.read_volatile() == 0 { pte.write_volatile(zero | NX | 1); }
        }
    }

    /// Map reserved pages to the broker only. The caller must clear them
    /// before making them accessible to the application or another reader.
    pub(super) fn bind(&mut self, pages: Range<usize>) {
        for i in pages {
            let pte = leaf(i);
            let phys = self.physical(i);
            self.chunks[i / WIDTH].live |= 1 << (i % WIDTH);
            unsafe {
                let old = pte.read_volatile();
                if old & 2 == 0 {
                    pte.write_volatile(phys | NX | 3);
                    if old != 0 { invalidate(i); }
                }
            }
        }
    }

    /// Zero through existing direct-map translations, one physical run
    /// at a time. A stack/heap grow does not need to fault in the broker's
    /// entire alias just to initialize its bytes.
    pub(super) fn bind_zeroed(&mut self, pages: Range<usize>) {
        let mut i = pages.start;
        let hhdm = limine::hhdm_offset();
        while i < pages.end {
            let stop = (i | (WIDTH - 1)).saturating_add(1).min(pages.end);
            let address = self.physical(i) + hhdm;
            // SAFETY: sole owner of these reserved pages, not yet published
            // to user space. The end never crosses a physical extent.
            unsafe { (address as *mut u8).write_bytes(0, (stop - i) * PAGE) };
            i = stop;
        }
        self.bind(pages);
    }

    #[cfg(feature = "native-run")]
    pub(super) fn clear_stack(&mut self, pages: Range<usize>) -> Result<(), &'static str> {
        self.reserve(pages.clone())?;
        self.bind(pages.clone());
        let start = BASE + pages.start * PAGE;
        // Workers only receive disjoint writes. Invalidate this one shared
        // range on every CPU before it can ever be repurposed or dropped.
        unsafe { crate::smp::zero_pages(start, pages.len() * PAGE) };
        if crate::interrupt::interrupts_enabled() {
            crate::smp::invalidate_shared(start, pages.len());
        }
        Ok(())
    }

    /// Caller already removed the user translations or retired that root.
    /// Flush both addresses before the first physical run is returned.
    pub(super) fn retire(&mut self, pages: Range<usize>) {
        if pages.is_empty() { return; }
        let bulk = pages.len() >= 32;
        for i in pages.clone() {
            self.chunks[i / WIDTH].live &= !(1 << (i % WIDTH));
            let pte = leaf(i);
            unsafe {
                if pte.read_volatile() != 0 {
                    pte.write_volatile(0);
                    if !bulk { invalidate(i); }
                }
            }
        }
        if bulk { reload(); }
        for chunk in &mut self.chunks[pages.start / WIDTH..pages.end.div_ceil(WIDTH)] {
            if chunk.live == 0 { chunk.run = None; }
        }
    }
}
