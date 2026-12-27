//! Exclusive, physically contiguous runs for bus mastering. The allocator
//! never has to promise physical contiguity for arbitrary kernel pointers.
use crate::paging::{PageRun, PAGE_SIZE};

pub(crate) struct DmaBuffer {
    mapping: Option<super::iommu::Mapping>,
    run: PageRun,
    len: usize,
    // Volatile access through &self is for one driver on one CPU at a time.
    _exclusive: core::marker::PhantomData<core::cell::Cell<()>>,
}

/// Only integer types with no invalid bit patterns can be read from DMA.
pub(crate) trait Word: Copy {}
impl Word for u8 {}
impl Word for u16 {}
impl Word for u32 {}
impl Word for u64 {}

impl DmaBuffer {
    /// Discretionary packet and scanout buffers must not consume the last
    /// 2 MiB needed for mount, interrupt and allocator progress. Admit each
    /// physical run against the same global floor as the mapped heap.
    pub fn for_device(dev: super::device::Function, len: usize) -> Option<Self> {
        Self::mapped(dev, len, (1 << 46) - 1)
    }

    pub(crate) fn below_4g(dev: super::device::Function, len: usize) -> Option<Self> {
        Self::mapped(dev, len, u32::MAX as usize)
    }

    fn mapped(dev: super::device::Function, len: usize, mask: usize) -> Option<Self> {
        let mut buf = Self::allocate(len, mask)?;
        buf.mapping = super::iommu::Mapping::grant(dev, buf.run.physical(), len.next_multiple_of(PAGE_SIZE)).ok()?;
        Some(buf)
    }

    pub fn new(len: usize) -> Option<Self> {
        // Only the unremapped Gen3 radio uses this entry point. Fail
        // closed if firmware or future hotplug puts it under translation.
        if super::iommu::active() { return None; }
        Self::allocate(len, (1 << 46) - 1)
    }

    fn allocate(len: usize, mask: usize) -> Option<Self> {
        if !(1..=4 << 20).contains(&len) {
            return None;
        }
        let run = PageRun::take(len, mask, crate::allocator::RESERVE)?;
        if run.physical() == 0 { return None; }
        // Include padding on the last page, never grant the buddy tail.
        unsafe { run.pointer().write_bytes(0, len.next_multiple_of(PAGE_SIZE)); }
        Some(Self { run, len, mapping: None, _exclusive: core::marker::PhantomData })
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn phys(&self) -> u64 {
        self.run.physical() as u64
    }
    pub fn virt(&self) -> usize {
        self.run.pointer() as usize
    }
    fn at<T: Word>(&self, off: usize) -> *mut T {
        assert!(
            off.is_multiple_of(core::mem::align_of::<T>())
                && off
                    .checked_add(size_of::<T>())
                    .is_some_and(|n| n <= self.len())
        );
        unsafe { self.run.pointer().add(off).cast() }
    }
    pub fn read<T: Word>(&self, off: usize) -> T {
        unsafe { self.at::<T>(off).read_volatile() }
    }
    pub fn write<T: Word>(&self, off: usize, value: T) {
        unsafe { self.at::<T>(off).write_volatile(value) }
    }
    pub fn zero(&self) {
        unsafe { self.run.pointer().write_bytes(0, self.len()) }
    }
    pub fn store(&self, off: usize, data: &[u8]) {
        assert!(off.checked_add(data.len()).is_some_and(|n| n <= self.len()));
        unsafe {
            self.run.pointer()
                .add(off)
                .copy_from_nonoverlapping(data.as_ptr(), data.len())
        }
    }
    pub fn load(&self, off: usize, data: &mut [u8]) {
        assert!(off.checked_add(data.len()).is_some_and(|n| n <= self.len()));
        unsafe {
            data.as_mut_ptr()
                .copy_from_nonoverlapping(self.run.pointer().add(off), data.len())
        }
    }
}

impl Drop for DmaBuffer {
    fn drop(&mut self) {
        // Device owner must quiesce hardware before releasing its buffers.
        use zeroize::Zeroize;
        drop(self.mapping.take());
        unsafe {
            core::slice::from_raw_parts_mut(self.run.pointer(), self.len().next_multiple_of(PAGE_SIZE)).zeroize();
        }
    }
}
