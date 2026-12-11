//! Memory management for Voryael kernel

use crate::diagnostics::debug;

/// Physical memory region structure
#[derive(Debug, Clone, Copy)]
pub struct MemoryRegion {
    pub start: usize,
    pub end: usize,
    pub size: usize,
}

impl MemoryRegion {
    /// Create a new memory region
    pub fn new(start: usize, end: usize) -> Self {
        MemoryRegion {
            start,
            end,
            size: end - start,
        }
    }
}

/// Simple memory allocator structure 
pub struct MemoryAllocator {
    heap_start: usize,
    heap_end: usize,
    next_free_addr: usize,
}

impl MemoryAllocator {
    /// Create new memory allocator
    pub const fn new(heap_start: usize, heap_end: usize) -> Self {
        MemoryAllocator {
            heap_start,
            heap_end,
            next_free_addr: heap_start,
        }
    }

    /// Allocate memory (simplified)
    pub fn allocate(&mut self, size: usize) -> Option<usize> {
        // Align to an 8-byte boundary without overflowing on huge requests.
        let aligned_size = match size.checked_add(7) {
            Some(value) => value & !7,
            None => return None,
        };

        match self.next_free_addr.checked_add(aligned_size) {
            Some(next) if next <= self.heap_end => {
                let addr = self.next_free_addr;
                self.next_free_addr = next;
                Some(addr)
            }
            _ => None, // Out of memory
        }
    }

    /// Deallocate memory (placeholder for now - just moves the pointer back)
    pub fn deallocate(&mut self, _addr: usize, _size: usize) {
        // For simplicity in this basic implementation, we don't track actual free blocks
        // In a real system, this would mark blocks as available
    }

    /// Get current heap usage statistics  
    pub fn get_stats(&self) -> (usize, usize, usize) {
        let used = self.next_free_addr - self.heap_start;
        let remaining = self.heap_end - self.next_free_addr;
        (used, remaining, self.heap_end - self.heap_start)
    }
}

/// Initialize memory management system
pub fn init_memory_management() {
    crate::paging::init_paging();
    debug("Memory management initialized");
}
