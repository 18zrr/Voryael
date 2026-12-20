//! Reclaiming allocator for the fixed kernel heap, including compositor surfaces.
use core::alloc::{GlobalAlloc, Layout};
use core::ptr;
mod slab;

use crate::{interrupt::without_interrupts, sync::SpinLock};

// The installed compositor reserves 95 MiB. Keep space for concurrent
// Gen3 rings/firmware and a login KDF or signed system review, without
// taking frames from the physical buddy allocator.
pub const HEAP_SIZE: usize = if cfg!(feature = "installed-system") {
    160
} else {
    128
} << 20;

#[repr(align(4096))]
struct Arena([u8; HEAP_SIZE]);

static mut ARENA: Arena = Arena([0; HEAP_SIZE]);
static HEAP: SpinLock<slab::Pool> = SpinLock::new(slab::Pool::new());

struct KernelAllocator;

unsafe impl GlobalAlloc for KernelAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() > HEAP_SIZE || layout.align() > HEAP_SIZE {
            return ptr::null_mut();
        }
        without_interrupts(|| {
            let mut heap = HEAP.lock();
            if heap.heap.size() == 0 {
                // One permanent, page-aligned backing region. Only this
                // lock's owner initializes or manipulates its free list.
                heap.heap.init(ptr::addr_of_mut!(ARENA.0).cast(), HEAP_SIZE);
            }
            let p = heap.alloc(layout);
            if p.is_null() {
                crate::diagnostics::trace::record(crate::diagnostics::trace::Event::Oom, 2);
            }
            p
        })
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // GlobalAlloc callers supply the live pointer and its original layout.
        without_interrupts(|| {
            HEAP.lock().free(pointer, layout)
        });
    }
}

#[global_allocator]
static ALLOCATOR: KernelAllocator = KernelAllocator;

/// Bytes currently occupied, including the allocator's alignment overhead.
pub fn used() -> usize {
    without_interrupts(|| HEAP.lock().heap.used())
}
