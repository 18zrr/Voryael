//! Each native address space owns a distinct supervisor alias. Grow the
//! supervisor directories in groups of 512 independently retired windows.
//! Populate 4 KiB leaves from sparse pages or divisible 64 KiB buddy runs.
//! Never hand a pointer into this window to DMA or to a device callback.
use super::{NX, PAGE, REGIONS};
use crate::{limine, paging::{Extent, Frame, PageRun}, sync::SpinLock};
use alloc::vec::Vec;
use core::{arch::asm, ops::{Deref, DerefMut, Index, IndexMut, Range}};

const HIGH: usize = 0xffff_0000_0000_0000;
const WIDTH: usize = Extent::PAGES;
const PAGES: usize = REGIONS * 512;
const DIRECTORY: usize = 1024 + (super::BASE >> 21) as usize;
const CHUNKS: usize = 512 / WIDTH;
const _: () = assert!(WIDTH == u16::BITS as usize);
const _: () = assert!(DIRECTORY + REGIONS <= 1536 && super::BASE.is_multiple_of(2 << 20));

/// Clear whole private pages without using the interrupted task's SIMD
/// registers. The caller owns an unpublished contiguous direct-map range.
unsafe fn clear_pages(address: u64, count: usize) {
    debug_assert!(address.is_multiple_of(PAGE as u64) && count <= WIDTH);
    // SAFETY: all x86_64 kernel entry paths clear DF. The range is an
    // integral number of words, and both modified registers are outputs.
    asm!("rep stosq", inout("rdi") address => _, inout("rcx") count * (PAGE / 8) => _,
         in("rax") 0u64, options(nostack, preserves_flags));
}

#[repr(C, align(4096))]
struct Table([u64; 512]);
const _: () = assert!(size_of::<Table>() == PAGE && PAGES <= 512 * 512);

/// Stable page-aligned hardware tables. Allocate directly into their final
/// location; each physical page is looked up separately.
pub(super) struct Tables(Vec<Table>);

impl Tables {
    pub(super) fn new(count: usize) -> Result<Self, &'static str> {
        let mut pages = Vec::new();
        pages.try_reserve_exact(count).map_err(|_| "no page table memory")?;
        pages.resize_with(count, || Table([0; 512]));
        Ok(Self(pages))
    }

    pub(super) fn physical(&self, index: usize) -> u64 {
        limine::physical(self.0[index].0.as_ptr() as usize)
    }
}

impl Deref for Tables {
    type Target = [u64];
    fn deref(&self) -> &[u64] {
        // SAFETY: Table is exactly 512 contiguous words including alignment.
        unsafe { core::slice::from_raw_parts(self.0.as_ptr().cast(), self.0.len() * 512) }
    }
}

impl DerefMut for Tables {
    fn deref_mut(&mut self) -> &mut [u64] {
        unsafe { core::slice::from_raw_parts_mut(self.0.as_mut_ptr().cast(), self.0.len() * 512) }
    }
}

/// One private hardware table. Unlike data pages these are never shared,
/// even between a fork parent and child. Access by Rust only occurs while
/// all user contexts are stopped, or on the sole lane's kernel stack.
struct Leaf(PageRun);

impl Leaf {
    fn new() -> Result<Self, &'static str> {
        let frame = Extent::single().ok_or("no page table frame")?;
        // SAFETY: this page is exclusively owned and has not been linked.
        unsafe { frame.pointer().write_bytes(0, PAGE); }
        Ok(Self(frame))
    }

    fn entry(&self, flags: u64) -> u64 { self.0.physical() as u64 | flags }

    fn words(&self) -> &[u64; 512] {
        // SAFETY: zero-initialized, page-aligned and owned until drop.
        unsafe { &*self.0.pointer().cast() }
    }

    fn words_mut(&mut self) -> &mut [u64; 512] {
        // SAFETY: exclusive owner of a stopped user page table.
        unsafe { &mut *self.0.pointer().cast() }
    }
}

/// An absent 2 MiB region reads as unmapped. Writers must preflight their
/// whole range before modifying even one entry. No fallible allocation in
/// IndexMut, and no fabricated contiguous slice across unrelated frames.
pub(super) struct Leaves(Vec<Option<Leaf>>);

impl Leaves {
    pub(super) fn new() -> Result<Self, &'static str> {
        let mut v = Vec::new();
        v.try_reserve_exact(REGIONS).map_err(|_| "no directory metadata")?;
        v.resize_with(REGIONS, || None);
        Ok(Self(v))
    }

    pub(super) fn len(&self) -> usize { PAGES }

    pub(super) fn last_used(&self, pages: Range<usize>) -> Option<usize> {
        let mut end = pages.end;
        while end > pages.start {
            let region = (end - 1) / 512;
            let base = region * 512;
            if let Some(leaf) = &self.0[region] {
                let first = pages.start.max(base);
                let range = &leaf.words()[first - base..end - base];
                if let Some(k) = range.iter().rposition(|pte| *pte != 0) { return Some(first + k); }
            }
            end = base;
        }
        None
    }

    pub(super) fn fill(&mut self, pages: Range<usize>, value: u64) {
        let mut first = pages.start;
        while first < pages.end {
            let base = first & !511;
            let end = (base + 512).min(pages.end);
            if let Some(leaf) = &mut self.0[base / 512] {
                leaf.words_mut()[first - base..end - base].fill(value);
            } else {
                assert_eq!(value, 0);
            }
            first = end;
        }
    }
}

impl Index<usize> for Leaves {
    type Output = u64;
    fn index(&self, i: usize) -> &u64 {
        match &self.0[i / 512] {
            Some(table) => &table.words()[i % 512],
            None => &0,
        }
    }
}

impl IndexMut<usize> for Leaves {
    fn index_mut(&mut self, i: usize) -> &mut u64 {
        &mut self.0[i / 512].as_mut().expect("unprepared user table").words_mut()[i % 512]
    }
}

/// Each hardware directory is shared by the kernel root and only those
/// process roots that own a slot in it. A vacant directory can therefore be
/// removed without leaving dangling copies in longer-lived user roots.
struct Bank {
    pml4: usize,
    kernel_entry: usize,
    pdpt: Leaf,
    free: [u64; 8],
}

static BANKS: SpinLock<Vec<Bank>> = SpinLock::new(Vec::new());

impl Bank {
    fn claim(&mut self, entry: u64) -> Option<usize> {
        let word = self.free.iter().position(|&bits| bits != 0)?;
        let bit = self.free[word].trailing_zeros() as usize;
        let index = 64 * word + bit;
        self.free[word] &= !(1 << bit);
        // SAFETY: this unused slot has no outstanding translations. A/D
        // updates to other entries must not alias an exclusive table slice.
        unsafe { self.pdpt.0.pointer().cast::<u64>().add(index).write_volatile(entry); }
        Some(HIGH | self.pml4 << 39 | index << 30)
    }

    #[cfg(feature = "native-run")]
    unsafe fn publish(root: *mut u64, entry: u64) -> Result<usize, &'static str> {
        let mut banks = BANKS.lock();
        for bank in &mut *banks {
            if let Some(base) = bank.claim(entry) { return Ok(base); }
        }
        // Prefer the original slot, then unused high-half slots. Exclude
        // heap (506), MMIO, SMP scratch, the kernel and any Limine mappings,
        // including the randomized direct map.
        let pml4 = core::iter::once(507).chain((256..506).rev())
            .find(|&i| root.add(i).read_volatile() == 0).ok_or("no supervisor window")?;
        // Take the page first: if the frame reserve rejects even the first
        // directory, no vacant Vec allocation should survive the load error.
        let pdpt = Leaf::new()?;
        banks.try_reserve(1).map_err(|_| "no supervisor directory metadata")?;
        let mut bank = Bank {
            pml4, kernel_entry: root.add(pml4) as usize, pdpt, free: [u64::MAX; 8],
        };
        let base = bank.claim(entry).unwrap();
        root.add(pml4).write_volatile(bank.pdpt.entry(NX | 3));
        banks.push(bank);
        Ok(base)
    }

    fn retire(base: usize) {
        let mut banks = BANKS.lock();
        let pos = banks.iter().position(|b| b.pml4 == (base >> 39) & 511).unwrap();
        let bank = &mut banks[pos];
        let index = (base >> 30) & 511;
        let bit = 1u64 << (index % 64);
        assert_eq!(bank.free[index / 64] & bit, 0);
        bank.free[index / 64] |= bit;
        let empty = bank.free == [u64::MAX; 8];
        // SAFETY: the kernel root persists for the entire boot. Each AP
        // loaded kernel CR3 after user execution. Only the BSP accessed
        // the supervisor aliases while constructing the process.
        unsafe {
            bank.pdpt.0.pointer().cast::<u64>().add(index).write_volatile(0);
            if empty { (bank.kernel_entry as *mut u64).write_volatile(0); }
        }
        reload();
        if empty {
            banks.swap_remove(pos);
            if banks.is_empty() { *banks = Vec::new(); }
        }
    }
}

/// SAFETY: `parent` is the permanent kernel PML4. `dest` is a private,
/// unpublished page. The caller retains `owner` for the root's lifetime.
#[cfg(feature = "native-run")]
pub(super) unsafe fn supervisor_entries(parent: *const u64, dest: *mut u64, owner: Option<&Window>) {
    let banks = BANKS.lock();
    for i in 256..512 {
        dest.add(i).write(parent.add(i).read_volatile() & !4);
    }
    let keep = owner.map(|w| (w.base >> 39) & 511);
    for bank in &*banks {
        if Some(bank.pml4) != keep { dest.add(bank.pml4).write(0); }
    }
}

fn reload() {
    // Neither PCIDE nor PGE is enabled. AP user slices have restored
    // kernel CR3 and joined. Supervisor copies run on the BSP.
    unsafe { asm!("mov {r}, cr3", "mov cr3, {r}", r = out(reg) _, options(nostack)) };
}

enum Backing {
    Empty,
    // Keep an isolated fault or a small stack's first page allocation-free
    // apart from the frame itself. Promote only on a second page.
    Single { offset: u8, frame: Frame },
    Dense(Extent),
    Sparse(Vec<Option<Frame>>),
}

struct Chunk {
    backing: Backing,
    live: u16,
}

impl Chunk {
    /// A sequential fill usually needs one physical claim. Isolated writes
    /// pay for a single page, as do faults after a partial discard. If RAM
    /// is fragmented even a full chunk may be backed by individual pages.
    fn reserve(&mut self, range: Range<usize>, dense: bool) -> Option<()> {
        if matches!(self.backing, Backing::Empty) {
            if dense || range.len() == WIDTH {
                if let Some(run) = Extent::acquire() {
                    self.backing = Backing::Dense(run);
                    return Some(());
                }
            }
            if range.len() == 1 {
                self.backing = Backing::Single { offset: range.start as u8, frame: Frame::private()? };
                return Some(());
            }
        }
        if let Backing::Single { offset, .. } = self.backing {
            if range.len() == 1 && range.start == offset as usize { return Some(()); }
        }
        if !matches!(self.backing, Backing::Dense(_)) {
            self.individual_pages().ok()?;
        }
        if let Backing::Sparse(pieces) = &mut self.backing {
            for p in &mut pieces[range] {
                if p.is_none() { *p = Some(Frame::private()?); }
            }
        }
        Some(())
    }

    /// Change the granularity of ownership without moving any page.
    fn individual_pages(&mut self) -> Result<(), &'static str> {
        if matches!(self.backing, Backing::Sparse(_)) { return Ok(()); }
        let mut pieces = Vec::new();
        pieces.try_reserve_exact(WIDTH).map_err(|_| "no page metadata")?;
        // No fallible operation follows the transfer of ownership.
        match core::mem::replace(&mut self.backing, Backing::Empty) {
            Backing::Empty => pieces.resize_with(WIDTH, || None),
            Backing::Single { offset, frame } => {
                pieces.resize_with(WIDTH, || None);
                pieces[offset as usize] = Some(frame);
            }
            Backing::Dense(run) => pieces.extend(run.split().map(Some)),
            Backing::Sparse(_) => unreachable!(),
        }
        self.backing = Backing::Sparse(pieces);
        Ok(())
    }

    /// Called only after invalidation, or to roll back unpublished pages.
    /// Splitting is optional if no memory remains for the page tokens; the
    /// original owner still releases the whole run on last unmap.
    fn prune(&mut self, split: bool) {
        if self.live == 0 {
            self.backing = Backing::Empty;
            return;
        }
        if self.live == u16::MAX { return; }
        // A single survivor needs no sparse vector. This path can return
        // the other 15 frames even when allocating metadata would fail.
        if split && self.live.is_power_of_two() && matches!(self.backing, Backing::Dense(_)) {
            let offset = self.live.trailing_zeros() as u8;
            let Backing::Dense(run) = core::mem::replace(&mut self.backing, Backing::Empty)
                else { unreachable!() };
            let frame = run.split().into_iter().nth(offset as usize).unwrap();
            self.backing = Backing::Single { offset, frame };
            return;
        }
        if split && matches!(self.backing, Backing::Dense(_)) && self.individual_pages().is_err() { return; }
        if let Backing::Sparse(pieces) = &mut self.backing {
            if self.live.is_power_of_two() {
                let offset = self.live.trailing_zeros() as u8;
                let frame = pieces[offset as usize].take().expect("missing live frame");
                self.backing = Backing::Single { offset, frame };
                return;
            }
            for (i, p) in pieces.iter_mut().enumerate() {
                if self.live & (1 << i) == 0 { *p = None; }
            }
        }
    }
}

struct Region {
    alias: Leaf,
    chunks: Vec<Chunk>,
}

impl Region {
    fn new() -> Result<(Leaf, Self), &'static str> {
        let mut chunks = Vec::new();
        chunks.try_reserve_exact(CHUNKS).map_err(|_| "no window metadata")?;
        chunks.resize_with(CHUNKS, || Chunk { backing: Backing::Empty, live: 0 });
        Ok((Leaf::new()?, Self { alias: Leaf::new()?, chunks }))
    }
}

pub(super) struct Window {
    regions: Vec<Option<Region>>,
    directory: Tables,
    base: usize,
}

impl super::Space {
    /// Reserve both sets of page tables plus the backing records in
    /// lockstep. Leave both directories untouched on allocation failure.
    pub(super) fn prepare_tables(&mut self, pages: Range<usize>) -> Result<(), &'static str> {
        if pages.is_empty() { return Ok(()); }
        let regions = pages.start / 512..pages.end.div_ceil(512);
        for i in regions.clone() {
            if self.ptes.0[i].is_some() { continue; }
            let (user, region) = match Region::new() {
                Ok(pair) => pair,
                Err(e) => {
                    for j in regions.start..i {
                        if self.root[DIRECTORY + j] == 0 {
                            self.ptes.0[j] = None;
                            self.window.regions[j] = None;
                        }
                    }
                    return Err(e);
                }
            };
            self.ptes.0[i] = Some(user);
            self.window.regions[i] = Some(region);
        }
        for i in regions {
            if self.root[DIRECTORY + i] != 0 { continue; }
            self.root[DIRECTORY + i] = self.ptes.0[i].as_ref().unwrap().entry(7);
            let alias = &self.window.regions[i].as_ref().unwrap().alias;
            self.window.directory[i] = alias.entry(NX | 3);
        }
        Ok(())
    }

    /// Reclaim an empty pair on explicit unmap. Keep recently used stack
    /// tables for subsequent spawns. Never free a page-table page before
    /// invalidating the paging-structure caches that can refer to it.
    pub(super) fn trim_tables(&mut self, pages: Range<usize>) {
        if pages.is_empty() { return; }
        let regions = pages.start / 512..pages.end.div_ceil(512);
        let mut removed = false;
        for i in regions.clone() {
            let Some(user) = &self.ptes.0[i] else { continue };
            if user.words().iter().any(|&v| v != 0) { continue; }
            debug_assert!(self.window.regions[i].as_ref().unwrap().chunks.iter().all(|c| c.live == 0));
            self.root[DIRECTORY + i] = 0;
            self.window.directory[i] = 0;
            removed = true;
        }
        if !removed { return; }
        reload();
        for i in regions {
            if self.root[DIRECTORY + i] == 0 {
                self.ptes.0[i] = None;
                self.window.regions[i] = None;
            }
        }
    }

    #[cfg(feature = "native-run")]
    pub(super) fn copy_tables(&self, child: &mut Self) -> Result<(), &'static str> {
        for (i, leaf) in self.ptes.0.iter().enumerate() {
            let Some(leaf) = leaf else { continue };
            if leaf.words().iter().all(|&pte| pte == 0) { continue; }
            child.prepare_tables(i * 512..(i + 1) * 512)?;
            child.ptes.0[i].as_mut().unwrap().words_mut().copy_from_slice(leaf.words());
        }
        Ok(())
    }

    #[cfg(feature = "native-run")]
    pub(super) fn table_pages(&self) -> usize {
        4 + 2 * self.ptes.0.iter().filter(|v| v.is_some()).count()
    }

    /// Resolve a full, aligned fault-around interval with one walk of the
    /// user and supervisor tables. Only brand new, non-present reservations
    /// qualify. A previous supervisor copy may already have read the zeros.
    pub(super) fn zero_run(&mut self, first: usize, reservation: u64, flags: u64) -> bool {
        debug_assert!(first.is_multiple_of(WIDTH) && reservation & 1 == 0);
        let ptes = self.ptes.0[first / 512].as_mut().unwrap().words_mut();
        let entries = &mut ptes[first % 512..first % 512 + WIDTH];
        if !entries.iter().all(|&pte| pte == reservation) { return false; }
        let chunk = self.window.chunk_mut(first);
        if !matches!(chunk.backing, Backing::Empty) { return false; }
        let Some(run) = Extent::acquire() else { return false };
        let physical = run.physical();
        // SAFETY: this new run is exclusively owned and unpublished.
        unsafe { clear_pages(physical + limine::hhdm_offset(), WIDTH); }
        chunk.backing = Backing::Dense(run);
        chunk.live = u16::MAX;
        let aliases = self.window.leaf(first);
        for (i, pte) in entries.iter_mut().enumerate() {
            let frame = physical + (i * PAGE) as u64;
            // SAFETY: aligned chunk within one leaf, no concurrent user
            // lane. Only a read-only zero alias can exist at this point.
            unsafe {
                let alias = aliases.add(i);
                let old = alias.read_volatile();
                debug_assert_eq!(old & 2, 0);
                alias.write_volatile(frame | NX | 3);
                if old != 0 { self.window.invalidate(first + i); }
            }
            *pte = frame | flags;
        }
        true
    }
}

impl Window {
    /// The BSP broker installs the alias on kernel CR3 before dispatch.
    /// Hardware may set A/D bits; no shared reference spans a live edit.
    #[cfg(feature = "native-run")]
    pub(super) unsafe fn new(root: *mut u64) -> Result<Self, &'static str> {
        assert_eq!(crate::cpu::slot(), 0);
        let mut regions = Vec::new();
        regions.try_reserve_exact(REGIONS).map_err(|_| "no window directory")?;
        regions.resize_with(REGIONS, || None);
        let directory = Tables::new(1)?;
        let base = Bank::publish(root, directory.physical(0) | 3 | NX)?;
        Ok(Self { regions, directory, base })
    }

    pub(super) fn address(&self, offset: usize) -> usize {
        assert!(offset < PAGES * PAGE);
        self.base + offset
    }

    fn leaf(&self, i: usize) -> *mut u64 {
        assert!(i < PAGES);
        // This live alias table is written only through raw pointers. The
        // slot owner is the sole broker, including zero-alias insertion.
        let region = self.regions[i / 512].as_ref().expect("unprepared alias");
        unsafe { region.alias.0.pointer().cast::<u64>().add(i % 512) }
    }

    fn chunk(&self, i: usize) -> &Chunk {
        &self.regions[i / 512].as_ref().unwrap().chunks[i % 512 / WIDTH]
    }

    fn chunk_mut(&mut self, i: usize) -> &mut Chunk {
        &mut self.regions[i / 512].as_mut().unwrap().chunks[i % 512 / WIDTH]
    }

    /// Find a contiguous set of live broker-owned pages in one chunk.
    /// Walk over absent directories and empty masks without dereferencing
    /// any user PTE. A live bit alone does not grant reclamation rights.
    #[cfg(feature = "native-run")]
    pub(super) fn next_live(&self, range: Range<usize>) -> Option<Range<usize>> {
        let mut i = range.start;
        while i < range.end {
            let Some(region) = &self.regions[i / 512] else {
                i = (i | 511) + 1;
                continue;
            };
            let mask = region.chunks[i % 512 / WIDTH].live >> (i % WIDTH);
            if mask == 0 {
                i = (i | (WIDTH - 1)) + 1;
                continue;
            }
            let skip = mask.trailing_zeros();
            i += skip as usize;
            if i >= range.end { return None; }
            return Some(i..range.end.min(i + (mask >> skip).trailing_ones() as usize));
        }
        None
    }

    fn invalidate(&self, i: usize) {
        unsafe { asm!("invlpg [{}]", in(reg) self.address(i * PAGE), options(nostack)) };
    }

    /// Stack, image and contiguous heap initializations prefer whole runs.
    pub(super) fn reserve(&mut self, pages: Range<usize>) -> Result<(), &'static str> {
        self.claim(pages, true)
    }

    pub(super) fn reserve_private(&mut self, pages: Range<usize>) -> Result<(), &'static str> {
        self.claim(pages, false)
    }

    /// Reserve only data pages in a sorted sparse file view. No mapping
    /// is published until the final reservation succeeds. On failure,
    /// prune unpublished frames but preserve every old MAP_FIXED occupant.
    pub(super) fn reserve_scattered(&mut self, pages: impl Iterator<Item = usize> + Clone)
        -> Result<(), &'static str>
    {
        for i in pages.clone() {
            let offset = i % WIDTH;
            if self.chunk_mut(i).reserve(offset..offset + 1, false).is_none() {
                for j in pages.take_while(|&j| j <= i) { self.chunk_mut(j).prune(false); }
                crate::diagnostics::trace::record(crate::diagnostics::trace::Event::Oom, 1);
                return Err("native frame limit");
            }
        }
        Ok(())
    }

    /// Reserve the whole operation before publishing even its first PTE.
    /// Existing live pages survive rollback, including a failure partway
    /// through the final sparse chunk.
    fn claim(&mut self, pages: Range<usize>, dense: bool) -> Result<(), &'static str> {
        if pages.is_empty() { return Ok(()); }
        let first = pages.start & !(WIDTH - 1);
        for base in (first..pages.end).step_by(WIDTH) {
            let range = pages.start.saturating_sub(base)..(pages.end - base).min(WIDTH);
            if self.chunk_mut(base).reserve(range, dense).is_none() {
                for j in (first..=base).step_by(WIDTH) { self.chunk_mut(j).prune(false); }
                crate::diagnostics::trace::record(crate::diagnostics::trace::Event::Oom, 1);
                return Err("native frame limit");
            }
        }
        Ok(())
    }

    pub(super) fn physical(&self, i: usize) -> u64 {
        match &self.chunk(i).backing {
            Backing::Single { offset, frame } => {
                assert_eq!(*offset as usize, i % WIDTH);
                frame.physical() as u64
            }
            Backing::Dense(run) => run.physical() + ((i % WIDTH) * PAGE) as u64,
            Backing::Sparse(pages) => pages[i % WIDTH].as_ref().unwrap().physical() as u64,
            Backing::Empty => unreachable!("missing private page"),
        }
    }

    /// Physical cost to this process, including unused capacity in dense
    /// runs. Excludes supervisor tables, kernel metadata and the zero page.
    pub(super) fn resident(&self) -> usize {
        self.regions.iter().flatten().flat_map(|r| &r.chunks).map(|c| match &c.backing {
            Backing::Empty => 0,
            Backing::Single { .. } => 1,
            Backing::Dense(_) => WIDTH,
            Backing::Sparse(pages) => pages.iter().filter(|p| p.is_some()).count(),
        }).sum()
    }

    /// Map an immutable zero or file page. The caller retains its physical
    /// owner until unbind. Never disturb an outstanding immutable slice.
    pub(super) fn readonly_alias(&self, i: usize, physical: u64) {
        let pte = self.leaf(i);
        unsafe {
            if pte.read_volatile() == 0 { pte.write_volatile(physical | NX | 1); }
        }
    }

    #[cfg(feature = "native-run")]
    pub(super) fn shared_alias(&mut self, i: usize, physical: u64, write: bool) {
        let pte = self.leaf(i);
        // SAFETY: this unused leaf is independently owned by a shared
        // segment. The segment outlives the supervisor window.
        unsafe {
            assert_eq!(pte.read_volatile(), 0);
            pte.write_volatile(physical | NX | if write { 3 } else { 1 });
        }
    }

    /// Remove an externally owned alias without pruning a private frame
    /// reserved for its replacement in the same chunk. The user root is
    /// stopped and its old PTE has already been removed.
    #[cfg(feature = "native-run")]
    pub(super) fn detach_alias(&mut self, i: usize) {
        debug_assert_eq!(self.chunk(i).live & (1 << (i % WIDTH)), 0);
        // SAFETY: the stopped root owns this alias table exclusively.
        unsafe { self.leaf(i).write_volatile(0); }
        self.invalidate(i);
    }

    /// Build a stopped child's private page set. A partial failure retires
    /// with the child's window. The parent still has its original access
    /// until all frame references and metadata have been acquired.
    #[cfg(feature = "native-run")]
    pub(super) fn fork_into(&mut self, child: &mut Self, ptes: &mut Leaves,
                            child_ptes: &mut Leaves) -> Result<(), &'static str> {
        for (index, chunk) in self.regions.iter_mut().enumerate().flat_map(|(r, entry)| {
            entry.iter_mut().flat_map(move |region| region.chunks.iter_mut().enumerate()
                .map(move |(j, chunk)| (r * CHUNKS + j, chunk)))
        }) {
            if chunk.live == 0 { continue; }
            if matches!(chunk.backing, Backing::Dense(_)) {
                chunk.individual_pages()?;
                chunk.prune(false);
            }
            if let Backing::Single { offset, frame } = &chunk.backing {
                let shared = frame.share().ok_or("too many frame owners")?;
                child.readonly_alias(index * WIDTH + *offset as usize, shared.physical() as u64);
                *child.chunk_mut(index * WIDTH) = Chunk {
                    backing: Backing::Single { offset: *offset, frame: shared }, live: chunk.live,
                };
                continue;
            }
            let Backing::Sparse(pages) = &chunk.backing else { unreachable!() };
            let mut owned = Vec::new();
            owned.try_reserve_exact(WIDTH).map_err(|_| "no child page metadata")?;
            for (j, page) in pages.iter().enumerate() {
                let Some(page) = page else { owned.push(None); continue };
                let shared = page.share().ok_or("too many frame owners")?;
                child.readonly_alias(index * WIDTH + j, shared.physical() as u64);
                owned.push(Some(shared));
            }
            *child.chunk_mut(index * WIDTH) = Chunk { backing: Backing::Sparse(owned), live: chunk.live };
        }
        // No fallible work follows. Both CR3s are inactive. Downgrade
        // writable supervisor aliases too, then retire local translations.
        for (index, chunk) in self.regions.iter().enumerate().flat_map(|(r, entry)| {
            entry.iter().flat_map(move |region| region.chunks.iter().enumerate()
                .map(move |(j, chunk)| (r * CHUNKS + j, chunk)))
        }) {
            let mut live = chunk.live;
            while live != 0 {
                let i = index * WIDTH + live.trailing_zeros() as usize;
                live &= live - 1;
                ptes[i] = super::inherit::downgrade(ptes[i]);
                child_ptes[i] = ptes[i];
                let p = self.leaf(i);
                unsafe { p.write_volatile(p.read_volatile() & !2); }
            }
        }
        reload();
        Ok(())
    }

    /// Promote an exclusive page, or take an initialized copy. A user
    /// translation is removed by the caller before releasing the old frame.
    #[cfg(feature = "native-run")]
    pub(super) fn unshare(&mut self, i: usize, user: &mut u64, address: u64) -> Result<(), &'static str> {
        let alias = self.leaf(i);
        let owner = match &mut self.chunk_mut(i).backing {
            Backing::Single { offset, frame } if *offset as usize == i % WIDTH => frame,
            Backing::Sparse(pieces) => pieces[i % WIDTH].as_mut().expect("private COW frame"),
            _ => unreachable!("fork shares individual pages"),
        };
        let old = if owner.exclusive() { None } else {
            let copy = Frame::private().ok_or("native frame limit")?;
            // SAFETY: all private aliases to the previous backing are
            // read-only. The new page has no published translation yet.
            unsafe { copy.pointer().copy_from_nonoverlapping(owner.pointer(), PAGE); }
            Some(core::mem::replace(owner, copy))
        };
        let physical = owner.physical() as u64;
        *user = physical | NX | (*user & super::anonymous::OWNED) | 7;
        // SAFETY: the owner is the only executing lane or all CPUs joined.
        unsafe {
            alias.write_volatile(physical | NX | 3);
            asm!("invlpg [{}]", in(reg) address, options(nostack));
        }
        self.invalidate(i);
        drop(old);
        Ok(())
    }

    /// Map reserved pages to the broker only. The caller must clear them
    /// before making them accessible to the application or another reader.
    pub(super) fn bind(&mut self, pages: Range<usize>) {
        for i in pages {
            let pte = self.leaf(i);
            let phys = self.physical(i);
            self.chunk_mut(i).live |= 1 << (i % WIDTH);
            unsafe {
                let old = pte.read_volatile();
                if old & 2 == 0 {
                    pte.write_volatile(phys | NX | 3);
                    if old != 0 { self.invalidate(i); }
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
            let stop = if matches!(self.chunk(i).backing, Backing::Dense(_)) {
                ((i | (WIDTH - 1)) + 1).min(pages.end)
            } else { i + 1 };
            let address = self.physical(i) + hhdm;
            // SAFETY: sole owner of these reserved pages, not yet published
            // to user space. The end never crosses a physical extent.
            unsafe { clear_pages(address, stop - i); }
            i = stop;
        }
        self.bind(pages);
    }

    /// Caller already removed the user translations or retired that root.
    /// Flush both addresses before the first physical run is returned.
    pub(super) fn retire(&mut self, pages: Range<usize>) {
        self.unbind(pages, true);
    }

    /// Short-lived worker stacks repeatedly reuse their neighbours' runs.
    /// Never allocate demotion metadata on the thread-exit interrupt path.
    pub(super) fn retire_stack(&mut self, pages: Range<usize>) {
        self.unbind(pages, false);
    }

    fn unbind(&mut self, pages: Range<usize>, split: bool) {
        if pages.is_empty() { return; }
        if pages.len() >= 32 {
            // Work one leaf table at a time. Avoid repeatedly translating
            // the same table and rewriting the same chunk's mask per page.
            for index in pages.start / 512..pages.end.div_ceil(512) {
                let Some(region) = &mut self.regions[index] else { continue };
                let first = pages.start.saturating_sub(index * 512);
                let end = (pages.end - index * 512).min(512);
                let leaf = region.alias.0.pointer().cast::<u64>();
                for i in first..end {
                    // SAFETY: this stopped window owns the entire leaf.
                    // No frame is released until after the CR3 reload.
                    unsafe { leaf.add(i).write_volatile(0); }
                }
                for i in first / WIDTH..end.div_ceil(WIDTH) {
                    let low = first.saturating_sub(i * WIDTH);
                    let high = (end - i * WIDTH).min(WIDTH);
                    region.chunks[i].live &= !((u16::MAX << low) & (u16::MAX >> (WIDTH - high)));
                }
            }
            reload();
        } else {
            for i in pages.clone() {
                if self.regions[i / 512].is_none() { continue; }
                self.chunk_mut(i).live &= !(1 << (i % WIDTH));
                let pte = self.leaf(i);
                unsafe {
                    if pte.read_volatile() != 0 {
                        pte.write_volatile(0);
                        self.invalidate(i);
                    }
                }
            }
        }
        for i in ((pages.start & !(WIDTH - 1))..pages.end).step_by(WIDTH) {
            if self.regions[i / 512].is_some() { self.chunk_mut(i).prune(split); }
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // Every user CPU has returned through a serializing CR3 load.
        // Unpublish and evict this CPU's paging caches before either the
        // chunks or the table pages can be recycled, including load errors.
        let _guard = crate::cpu::Pin::new();
        assert_eq!(crate::cpu::slot(), 0);
        Bank::retire(self.base);
    }
}
