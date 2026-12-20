//! Small object slabs. Page headers and free slots are exclusively owned by
//! the heap lock. Full pages leave the list; empty pages go back to Heap.
use core::{alloc::Layout, ptr::{self, NonNull}};
use linked_list_allocator::Heap;

const PAGE: usize = 4096;
const CLASSES: usize = 6; // 16, 32, 64, 128, 256, 512
#[repr(align(4096))]
struct Page { _bytes: [u8; PAGE] }
const PAGE_LAYOUT: Layout = Layout::new::<Page>();

struct Header {
    next: *mut Header,
    prev: *mut Header,
    free: *mut u8,
    used: usize,
}

pub(super) struct Pool {
    pub(super) heap: Heap,
    heads: [*mut Header; CLASSES],
}

// SAFETY: all pointers link private regions inside the immovable arena;
// every list mutation is serialized by the owning allocator.
unsafe impl Send for Pool {}

fn class(layout: Layout) -> Option<usize> {
    let size = layout.size().max(layout.align()).max(16);
    if size > 512 { return None; }
    Some(size.next_power_of_two().ilog2() as usize - 4)
}

impl Pool {
    pub(super) const fn new() -> Self {
        Self { heap: Heap::empty(), heads: [ptr::null_mut(); CLASSES] }
    }

    unsafe fn push(&mut self, i: usize, h: *mut Header) {
        (*h).next = self.heads[i];
        (*h).prev = ptr::null_mut();
        if !(*h).next.is_null() { (*(*h).next).prev = h; }
        self.heads[i] = h;
    }

    unsafe fn unlink(&mut self, i: usize, h: *mut Header) {
        let (prev, next) = ((*h).prev, (*h).next);
        if prev.is_null() { self.heads[i] = next; } else { (*prev).next = next; }
        if !next.is_null() { (*next).prev = prev; }
    }

    /// The arena is initialized and exclusively locked. Free slots store
    /// their list link in the first machine word, never in a live object.
    pub(super) unsafe fn alloc(&mut self, layout: Layout) -> *mut u8 {
        let Some(i) = class(layout) else {
            return self.heap.allocate_first_fit(layout).map_or(ptr::null_mut(), NonNull::as_ptr);
        };
        if self.heads[i].is_null() {
            let Ok(page) = self.heap.allocate_first_fit(PAGE_LAYOUT) else { return ptr::null_mut() };
            let base = page.as_ptr();
            let size = 16 << i;
            let mut free = ptr::null_mut::<u8>();
            for off in (size_of::<Header>().next_multiple_of(size)..PAGE).step_by(size) {
                let slot = base.add(off);
                slot.cast::<*mut u8>().write(free);
                free = slot;
            }
            let h = base.cast::<Header>();
            h.write(Header { next: ptr::null_mut(), prev: ptr::null_mut(), free, used: 0 });
            self.push(i, h);
        }
        let h = self.heads[i];
        let slot = (*h).free;
        (*h).free = slot.cast::<*mut u8>().read();
        (*h).used += 1;
        if (*h).free.is_null() { self.unlink(i, h); }
        slot
    }

    /// `p` must be a live allocation from this pool with the original layout.
    pub(super) unsafe fn free(&mut self, p: *mut u8, layout: Layout) {
        let Some(i) = class(layout) else {
            self.heap.deallocate(NonNull::new_unchecked(p), layout);
            return;
        };
        let h = p.map_addr(|addr| addr & !(PAGE - 1)).cast::<Header>();
        if (*h).free.is_null() { self.push(i, h); }
        p.cast::<*mut u8>().write((*h).free);
        (*h).free = p;
        (*h).used -= 1;
        if (*h).used == 0 {
            self.unlink(i, h);
            self.heap.deallocate(NonNull::new_unchecked(h.cast()), PAGE_LAYOUT);
        }
    }
}
