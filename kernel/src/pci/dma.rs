//! Owned contiguous DMA runs for NICs. The kernel's fixed, page-aligned heap
//! is in the physical ELF image, independent of the Browser and page pools.
use alloc::alloc::{alloc_zeroed, dealloc, Layout};
use core::ptr::NonNull;

pub(crate) struct DmaBuffer {
    ptr: NonNull<u8>,
    phys: u64,
    layout: Layout,
    len: usize,
    mapping: Option<super::iommu::Mapping>,
}

// Exclusive ownership transfers with the device. Never shared with an ISR.
unsafe impl Send for DmaBuffer {}

/// Only integer types with no invalid bit patterns can be read from DMA.
pub(crate) trait Word: Copy {}
impl Word for u8 {}
impl Word for u16 {}
impl Word for u32 {}
impl Word for u64 {}

impl DmaBuffer {
    pub fn for_device(dev: super::device::Function, len: usize) -> Option<Self> {
        let mut buf = Self::new(len)?;
        buf.mapping = super::iommu::Mapping::grant(dev, buf.phys as usize, buf.layout.size()).ok()?;
        Some(buf)
    }

    pub fn new(len: usize) -> Option<Self> {
        if !(1..=4 << 20).contains(&len) {
            return None;
        }
        // Never expose an adjacent heap allocation through the final page.
        let layout = Layout::from_size_align(len.next_multiple_of(4096), 4096).ok()?;
        let ptr = NonNull::new(unsafe { alloc_zeroed(layout) })?;
        let phys = crate::limine::physical(ptr.as_ptr() as usize);
        let buf = Self { ptr, phys, layout, len, mapping: None };
        if phys == 0 || phys & 4095 != 0 || phys.checked_add(len as u64)? > 1 << 46 {
            return None;
        }
        for i in (0..len).step_by(4096) {
            if crate::limine::physical(buf.virt() + i) != phys + i as u64 {
                return None;
            }
        }
        Some(buf)
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn phys(&self) -> u64 {
        self.phys
    }
    pub fn virt(&self) -> usize {
        self.ptr.as_ptr() as usize
    }
    fn at<T: Word>(&self, off: usize) -> *mut T {
        assert!(
            off.is_multiple_of(core::mem::align_of::<T>())
                && off
                    .checked_add(size_of::<T>())
                    .is_some_and(|n| n <= self.len())
        );
        unsafe { self.ptr.as_ptr().add(off).cast() }
    }
    pub fn read<T: Word>(&self, off: usize) -> T {
        unsafe { self.at::<T>(off).read_volatile() }
    }
    pub fn write<T: Word>(&self, off: usize, value: T) {
        unsafe { self.at::<T>(off).write_volatile(value) }
    }
    pub fn zero(&self) {
        unsafe { self.ptr.as_ptr().write_bytes(0, self.len()) }
    }
    pub fn store(&self, off: usize, data: &[u8]) {
        assert!(off.checked_add(data.len()).is_some_and(|n| n <= self.len()));
        unsafe {
            self.ptr
                .as_ptr()
                .add(off)
                .copy_from_nonoverlapping(data.as_ptr(), data.len())
        }
    }
    pub fn load(&self, off: usize, data: &mut [u8]) {
        assert!(off.checked_add(data.len()).is_some_and(|n| n <= self.len()));
        unsafe {
            data.as_mut_ptr()
                .copy_from_nonoverlapping(self.ptr.as_ptr().add(off), data.len())
        }
    }
}

impl Drop for DmaBuffer {
    fn drop(&mut self) {
        // Device owner must quiesce hardware before releasing its buffers.
        use zeroize::Zeroize;
        drop(self.mapping.take());
        unsafe {
            core::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len()).zeroize();
            dealloc(self.ptr.as_ptr(), self.layout);
        }
    }
}
