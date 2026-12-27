//! Bootstrap-safe physical buddy trees. A node stores one plus its largest
//! available order (zero means unavailable). Physical alignment, not an
//! arbitrary memory-map origin, defines buddy relationships.
pub(crate) const ORDER: usize = 10;
pub(super) const WIDTH: usize = 1 << ORDER;

pub(super) struct Zone {
    base: usize,
    tree: [u8; 2 * WIDTH],
    // Sharing a read-only executable or a COW image must not stop at the
    // 255th process. Overflow is still a fallible, checked operation.
    references: [u16; WIDTH],
}

impl Zone {
    #[cfg(test)]
    pub(super) const EMPTY: Self = Self { base: 0, tree: [0; 2 * WIDTH], references: [0; WIDTH] };

    fn update(&mut self, node: usize, order: usize) {
        let a = self.tree[2 * node];
        let b = self.tree[2 * node + 1];
        self.tree[node] = if a == order as u8 && a == b { a + 1 } else { a.max(b) };
    }

    fn set(&mut self, mut node: usize, mut order: usize, size: u8) {
        self.tree[node] = size;
        while node > 1 {
            order += 1;
            node /= 2;
            self.update(node, order);
        }
    }
}

pub(crate) struct Buddy<'a> {
    zones: &'a mut [Zone],
    // Lower bound on the next usable zone at each order. Releasing a
    // block can coalesce its ancestors and move several bounds backwards.
    first: [usize; ORDER + 1],
    count: usize,
    free: usize,
    end: usize,
}

impl<'a> Buddy<'a> {
    pub(crate) const fn new(zones: &'a mut [Zone]) -> Self {
        Self { zones, first: [0; ORDER + 1], count: 0, free: 0, end: 0 }
    }

    pub(super) fn capacity(&self) -> usize { self.zones.len() }

    pub(super) fn refs(&mut self, zone: usize, page: usize) -> &mut u16 {
        let zone = &mut self.zones[zone];
        &mut zone.references[page - zone.base]
    }

    /// Add sorted, disjoint half-open physical page ranges at bootstrap.
    /// Return the first page left for the next bank, or `end` if done.
    /// Never overwrite metadata of a previously accepted interval.
    pub(crate) fn add(&mut self, mut start: usize, end: usize) -> usize {
        if start < self.end || start >= end { return end; }
        self.end = end;
        while start < end && self.count < self.zones.len() {
            let zone = &mut self.zones[self.count];
            zone.base = start & !(WIDTH - 1);
            let stop = (zone.base + WIDTH).min(end);
            zone.tree[WIDTH + start - zone.base..WIDTH + stop - zone.base].fill(1);
            for order in 1..=ORDER {
                let first = WIDTH >> order;
                for node in first..2 * first { zone.update(node, order); }
            }
            self.free += stop - start;
            self.count += 1;
            start = stop;
        }
        start
    }

    pub(crate) fn available(&self) -> usize { self.free }

    /// Return the zone token as well as the aligned physical frame number.
    pub(crate) fn take(&mut self, order: usize, ceiling: usize) -> Option<(usize, usize)> {
        if order > ORDER { return None; }
        let cursor = &mut self.first[order];
        while *cursor < self.count && self.zones[*cursor].tree[1] as usize <= order {
            *cursor += 1;
        }
        if *cursor == self.count { return None; }
        let index = *cursor;
        let zone = &mut self.zones[index];
        if zone.base >= ceiling { return None; }
        let mut node = 1;
        while node < WIDTH >> order {
            node *= 2;
            if zone.tree[node] as usize <= order { node += 1; }
        }
        let page = zone.base + (node << order) - WIDTH;
        if page.checked_add(1 << order)? > ceiling { return None; }
        zone.set(node, order, 0);
        self.free -= 1 << order;
        Some((index, page))
    }

    /// Break an exclusively allocated compound block into allocated leaves.
    /// Taking a whole block hid its children without updating them. Clear
    /// every level first so releasing one leaf can never expose its siblings.
    /// No pages change hands and neither free count nor cursors move.
    pub(super) fn split(&mut self, index: usize, page: usize, order: usize) {
        let zone = &mut self.zones[index];
        let offset = page - zone.base;
        let count = 1 << order;
        assert!(order > 0 && offset.is_multiple_of(count));
        assert_eq!(zone.tree[(WIDTH + offset) >> order], 0);
        assert_eq!(zone.references[offset], 1);
        for level in 0..order {
            let first = (WIDTH + offset) >> level;
            zone.tree[first..first + (count >> level)].fill(0);
        }
        zone.references[offset..offset + count].fill(1);
    }

    /// Caller supplies the unique token, base and order from `take`.
    pub(crate) fn release(&mut self, (index, page): (usize, usize), order: usize) {
        let zone = &mut self.zones[index];
        let node = (WIDTH + page - zone.base) >> order;
        assert_eq!(zone.tree[node], 0);
        zone.set(node, order, order as u8 + 1);
        for cursor in &mut self.first[..zone.tree[1] as usize] {
            *cursor = (*cursor).min(index);
        }
        self.free += 1 << order;
    }
}
