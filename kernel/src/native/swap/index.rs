//! Sparse, broker-owned paging metadata. Blocks never move while in use.
//! Reserving space and publishing a value are separate: an I/O failure
//! cannot leave a visible slot or require memory to roll back.
use alloc::vec::Vec;

struct Leaf<T> {
    data: Vec<T>,
    live: usize,
}

pub(super) struct Index<T> {
    leaves: Vec<Leaf<T>>,
    len: usize,
}

impl<T: Copy + Default> Index<T> {
    const PER_LEAF: usize = 4096 / size_of::<T>();

    pub(super) fn new(len: usize) -> Result<Self, &'static str> {
        let count = len.div_ceil(Self::PER_LEAF);
        let mut leaves = Vec::new();
        leaves.try_reserve_exact(count).map_err(|_| "paging metadata unavailable")?;
        leaves.resize_with(count, || Leaf { data: Vec::new(), live: 0 });
        Ok(Self { leaves, len })
    }

    pub(super) fn len(&self) -> usize { self.len }

    pub(super) fn get(&self, index: usize) -> T {
        assert!(index < self.len);
        self.leaves[index / Self::PER_LEAF].data.get(index % Self::PER_LEAF)
            .copied().unwrap_or_default()
    }

    pub(super) fn reserve(&mut self, index: usize) -> Result<(), i64> {
        assert!(index < self.len);
        let start = index / Self::PER_LEAF * Self::PER_LEAF;
        let leaf = &mut self.leaves[index / Self::PER_LEAF];
        if leaf.data.is_empty() {
            let count = (self.len - start).min(Self::PER_LEAF);
            leaf.data.try_reserve_exact(count).map_err(|_| -12i64)?;
            leaf.data.resize(count, T::default());
        }
        Ok(())
    }

    pub(super) fn publish(&mut self, index: usize, value: T) {
        let leaf = &mut self.leaves[index / Self::PER_LEAF];
        leaf.data[index % Self::PER_LEAF] = value;
        leaf.live += 1;
    }

    pub(super) fn remove(&mut self, index: usize) {
        let leaf = &mut self.leaves[index / Self::PER_LEAF];
        assert_ne!(leaf.live, 0);
        leaf.data[index % Self::PER_LEAF] = T::default();
        leaf.live -= 1;
        self.release_empty(index);
    }

    /// Also valid for an unallocated leaf during reservation rollback.
    pub(super) fn release_empty(&mut self, index: usize) {
        let leaf = &mut self.leaves[index / Self::PER_LEAF];
        if leaf.live == 0 { leaf.data = Vec::new(); }
    }

    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        self.leaves.iter().map(|leaf| leaf.data.capacity() * size_of::<T>()).sum()
    }
}
