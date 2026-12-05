//! Runtime hooks for the `zenapp` standard-library port.
use core::{alloc::Layout, ptr};
use linked_list_allocator::LockedHeap;

#[path = "syscall.rs"]
mod syscall;
pub use syscall::call;

pub fn exit(code: usize) -> ! {
    unsafe { call(1, code, 0, 0) };
    std::process::abort()
}

// The lock covers both the free list and the syscall that extends its arena.
static HEAP: LockedHeap = LockedHeap::empty();

#[no_mangle]
unsafe extern "C" fn zen_alloc(size: usize, align: usize) -> *mut u8 {
    let Ok(layout) = Layout::from_size_align(size, align) else { return ptr::null_mut() };
    let mut heap = HEAP.lock();
    if let Ok(p) = heap.allocate_first_fit(layout) { return p.as_ptr(); }
    // Allow room for alignment, plus free-list headers in split blocks.
    let Some(growth) = size.checked_add(align).and_then(|n| n.checked_add(64))
        .and_then(|n| n.checked_next_multiple_of(4096)) else { return ptr::null_mut() };
    let base = call(9, growth, 0, 0);
    if base < 0 { return ptr::null_mut(); }
    if heap.size() == 0 {
        heap.init(base as *mut u8, growth);
    } else {
        assert_eq!(heap.top() as usize, base as usize);
        heap.extend(growth);
    }
    heap.allocate_first_fit(layout).map_or(ptr::null_mut(), |p| p.as_ptr())
}

#[no_mangle]
unsafe extern "C" fn zen_dealloc(p: *mut u8, size: usize, align: usize) {
    // Rust's System allocator passes the original non-null pointer and layout.
    HEAP.lock().deallocate(ptr::NonNull::new_unchecked(p),
        Layout::from_size_align_unchecked(size, align));
}

#[no_mangle]
unsafe extern "C" fn zen_fill_random(mut p: *mut u8, mut count: usize) {
    while count != 0 {
        let n = count.min(256);
        if call(8, p as usize, n, 0) != n as isize {
            exit(2);
        }
        p = p.add(n);
        count -= n;
    }
}
