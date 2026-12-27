//! Virtual reservations in units of one page directory entry. Each span
//! ends with a guard. A retired span can only be reused with its identical
//! mapping or after a grace period covering every CPU's paging caches.
const PAGES: usize = 512;
const RETIRED: u32 = 1 << 31;

pub(super) struct Spans<const N: usize> {
    // Only the first slot of a reservation is nonzero. The scan always
    // advances past the entire reservation, including its trailing guard.
    pages: [u32; N],
    pending: usize,
}

impl<const N: usize> Spans<N> {
    pub(super) const fn new() -> Self {
        assert!(N > 2 && N * PAGES < RETIRED as usize);
        Self { pages: [0; N], pending: 0 }
    }

    pub(super) fn reserve(&mut self, pages: usize, align: usize) -> Option<(usize, bool)> {
        if pages == 0 || pages > (N - 2) * PAGES || !align.is_power_of_two() || align > N {
            return None;
        }
        let length = pages.div_ceil(PAGES) + 1;
        let mut start = 1usize; // Guard before first allocation.
        let mut i = 1usize;
        let mut first = None;
        while i <= N {
            if i != N && self.pages[i] == 0 {
                i += 1;
                if self.pending == 0 && start.next_multiple_of(align) + length <= i {
                    first = Some(start.next_multiple_of(align));
                    break;
                }
                continue;
            }
            let aligned = start.next_multiple_of(align);
            if first.is_none() && aligned + length <= i {
                first = Some(aligned);
                if self.pending == 0 { break; }
            }
            if i == N { break; }
            if self.pages[i] == (pages as u32 | RETIRED) && i.is_multiple_of(align) {
                self.pages[i] = pages as u32;
                self.pending -= pages;
                return Some((i, true));
            }
            i += ((self.pages[i] & !RETIRED) as usize).div_ceil(PAGES) + 1;
            start = i;
        }
        let index = first?;
        self.pages[index] = pages as u32;
        Some((index, false))
    }

    pub(super) fn retire(&mut self, index: usize) -> usize {
        let value = &mut self.pages[index];
        assert!(*value != 0 && *value & RETIRED == 0);
        self.pending += *value as usize;
        *value |= RETIRED;
        self.pending
    }

    /// The caller exclusively owns each returned interval until `release`.
    /// Detach the entire batch before clearing the first PDE.
    pub(super) fn collect(&mut self, mut take: impl FnMut(usize, usize)) {
        if self.pending == 0 { return; }
        for (i, pages) in self.pages.iter_mut().enumerate() {
            if *pages & RETIRED != 0 {
                *pages &= !RETIRED;
                take(i, (*pages as usize).div_ceil(PAGES));
            }
        }
        self.pending = 0;
    }

    pub(super) fn release(&mut self, index: usize) {
        let pages = core::mem::take(&mut self.pages[index]);
        assert!(pages != 0 && pages & RETIRED == 0);
    }
}
