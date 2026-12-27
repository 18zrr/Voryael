//! Bootstrap/PVH arena, per-CPU small-object arenas and a guarded virtual
//! heap. After the private root is installed, capacity follows demand.
use core::alloc::{GlobalAlloc, Layout};
use core::ptr;
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use alloc::{boxed::Box, vec::Vec};
mod mapped;
mod slab;
mod small;
mod spans;
#[cfg(all(feature = "native-run", not(feature = "installed-system")))]
mod exercise;
#[cfg(all(feature = "native-run", not(feature = "installed-system")))]
pub(crate) use exercise::{soak, test};
pub(crate) use mapped::{huge_pages, install, physical, reclaim, RESERVE};

use crate::sync::SpinLock;

const BOOT_SIZE: usize = 4 << 20;
static COMMITTED: AtomicUsize = AtomicUsize::new(BOOT_SIZE);
static USED: AtomicUsize = AtomicUsize::new(0);

#[repr(align(4096))]
struct Arena([u8; BOOT_SIZE]);

static mut ARENA: Arena = Arena([0; BOOT_SIZE]);
static BOOT: SpinLock<slab::Pool> = SpinLock::new(slab::Pool::new());

struct KernelAllocator;

unsafe impl GlobalAlloc for KernelAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let large = layout.size().max(layout.align()) > small::MAX;
        let dynamic = mapped::ready();
        let mut p = ptr::null_mut::<u8>();
        if !dynamic || (!large && crate::cpu::slot() == 0) {
            if layout.size().max(layout.align()) > BOOT_SIZE { return p; }
            p = BOOT.with_irqs_masked(|heap| {
                if heap.heap.size() == 0 {
                    heap.heap.init(ptr::addr_of_mut!(ARENA.0).cast(), BOOT_SIZE);
                }
                heap.alloc(layout)
            });
        }
        if p.is_null() && dynamic {
            p = if large { mapped::alloc(layout) } else { small::alloc(layout) };
        }
        if p.is_null() {
            crate::diagnostics::trace::record(crate::diagnostics::trace::Event::Oom, 2);
        } else {
            USED.fetch_add(layout.size(), Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // GlobalAlloc callers supply the live pointer and its original layout.
        USED.fetch_sub(layout.size(), Relaxed);
        let start = ptr::addr_of_mut!(ARENA.0) as usize;
        if (pointer as usize).wrapping_sub(start) < BOOT_SIZE {
            BOOT.with_irqs_masked(|pool| pool.free(pointer, layout));
        } else if mapped::contains(pointer as usize) {
            mapped::free(pointer as usize);
        } else {
            small::free(pointer, layout);
        }
    }
}

#[cfg(not(test))]
#[global_allocator]
static ALLOCATOR: KernelAllocator = KernelAllocator;

/// Live allocation payload, excluding alignment and idle slab capacity.
pub fn used() -> usize { USED.load(Relaxed) }
/// Physical capacity including bootstrap, arenas, mapped tails and tables.
pub fn committed() -> usize { COMMITTED.load(Relaxed) }

/// Allocate before running initialization. A driver can publish rings from
/// `init` without a later allocation failure dropping its DMA owner.
pub(crate) fn try_box_with<T, E>(oom: E, init: impl FnOnce() -> Result<T, E>) -> Result<Box<T>, E> {
    let mut data = Vec::new();
    data.try_reserve_exact(1).map_err(|_| oom)?;
    data.push(init()?);
    let single: Box<[T; 1]> = data.into_boxed_slice().try_into().ok().unwrap();
    // SAFETY: [T; 1] has the same layout, alignment and sole element as T.
    Ok(unsafe { Box::from_raw(Box::into_raw(single).cast()) })
}

/// Return an existing owner to the caller if its allocation fails. Some
/// resources (e.g. mounted filesystems) need an explicit close on rollback.
pub(crate) fn try_box<T>(value: T) -> Result<Box<T>, T> {
    let mut pending = Some(value);
    try_box_with((), || Ok(pending.take().unwrap())).map_err(|_| pending.unwrap())
}

/// Format variable-length diagnostics without an infallible String growth.
pub(crate) fn try_format(args: core::fmt::Arguments<'_>) -> Result<alloc::string::String, &'static str> {
    try_write(|w| w.write_fmt(args))
}

/// Keep every write fallible, including fields formatted by Display.
pub(crate) fn try_write(
    emit: impl FnOnce(&mut dyn core::fmt::Write) -> core::fmt::Result,
) -> Result<alloc::string::String, &'static str> {
    struct Writer(alloc::string::String);
    impl core::fmt::Write for Writer {
        fn write_str(&mut self, text: &str) -> core::fmt::Result {
            self.0.try_reserve(text.len()).map_err(|_| core::fmt::Error)?;
            self.0.push_str(text);
            Ok(())
        }
    }
    let mut writer = Writer(alloc::string::String::new());
    emit(&mut writer).map_err(|_| "Insufficient memory for diagnostic")?;
    Ok(writer.0)
}
