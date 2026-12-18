//! Collection of the term store: a non-moving mark from the roots, then the unmarked overlay nodes
//! are freed for reuse. No term moves, so every root and every term a live node holds keeps its
//! index. The mapped base never changes and is never freed. Only the evaluator collects, at a safe
//! point, and passes every term it holds as a root (`eval::gc_roots`); a term held anywhere else
//! would be reused under its holder.

use super::{GROWTH, LOAD_DEN, LOAD_NUM, Node, Store, T};

/// The nodes and cells in use at which a collection is due, at least this many: the pacing floor.
pub(super) const GC_MIN_LIVE: usize = 1 << 16;

/// The cells of the machine's heap. A cell's address is an integer term, so a collection frees every
/// cell no reachable integer names; `free` lists the slots `alloc` takes first. Image cells are
/// pinned: they are roots of every collection and never freed. `in_use` counts the cells in use (the
/// pinned ones, and those allocated and not freed), which the pacing of `Store::collect_due` counts
/// with the nodes.
#[derive(Default)]
pub struct CellLiveness {
    free: Vec<usize>,
    pinned: usize,
    in_use: usize,
}

impl CellLiveness {
    /// The liveness of the `count` cells an image holds: all pinned.
    #[must_use]
    pub fn pinned(count: usize) -> Self {
        Self { free: Vec::new(), pinned: count, in_use: count }
    }

    /// Stores `cell` in a free slot of `heap`, or in a new one, and returns its address.
    pub fn alloc(&mut self, heap: &mut Vec<Vec<T>>, cell: Vec<T>) -> usize {
        self.in_use += 1;
        match self.free.pop() {
            Some(a) => {
                heap[a] = cell;
                a
            }
            None => {
                heap.push(cell);
                heap.len() - 1
            }
        }
    }
}

impl Store {
    /// Whether a collection is due: the nodes and cells in use reach the due point the last
    /// collection set.
    #[must_use]
    pub fn collect_due(&self, cells: &CellLiveness) -> bool {
        self.live + cells.in_use >= self.gc_at
    }

    /// Frees every overlay node not reachable from `roots` or `nil`, and every cell of `heap` that no
    /// reachable integer addresses. A reachable cell's contents are marked too.
    pub fn collect(&mut self, roots: &[T], heap: &mut Vec<Vec<T>>, cells: &mut CellLiveness) {
        let base = self.base_len();
        let mut marked = vec![false; self.nodes.len()];
        let mut cell_marked = vec![false; heap.len()];
        let mut work = roots.to_vec();
        work.push(self.nil);
        for a in 0..cells.pinned {
            cell_marked[a] = true;
            work.extend_from_slice(&heap[a]);
        }
        while let Some(T(t)) = work.pop() {
            let Some(i) = (t as usize).checked_sub(base) else { continue };
            if marked[i] {
                continue;
            }
            marked[i] = true;
            match &self.nodes[i] {
                Node::List(items) => work.extend_from_slice(items),
                Node::Int(addr) => {
                    if let Some(a) = usize::try_from(*addr).ok().filter(|&a| a < cell_marked.len() && !cell_marked[a]) {
                        cell_marked[a] = true;
                        work.extend_from_slice(&heap[a]);
                    }
                }
                _ => {}
            }
        }
        sweep_cells(heap, cells, &cell_marked);
        self.free.clear();
        for i in (0..self.nodes.len()).rev() {
            self.freed[i] = !marked[i];
            if !marked[i] {
                self.nodes[i] = Node::Int(0);
                self.free.push(u32::try_from(i).expect("term store overflow"));
            }
        }
        self.live = self.nodes.len() - self.free.len();
        self.rebuild_index((self.live * LOAD_DEN / LOAD_NUM).next_power_of_two());
        self.gc_at = pace(self.live, heap.len() - cells.pinned);
    }

}

/// Clears the cells no mark reached, and lists them as the free slots (a freed slot is listed
/// again only if no mark reached it, so the list never names a cell twice).
fn sweep_cells(heap: &mut [Vec<T>], cells: &mut CellLiveness, cell_marked: &[bool]) {
    cells.free.clear();
    for a in cells.pinned..heap.len() {
        if !cell_marked[a] {
            heap[a] = Vec::new();
            cells.free.push(a);
        }
    }
    cells.in_use = heap.len() - cells.free.len();
}

/// The in-use count at which the next collection is due: twice the live nodes and run-time cell slots
/// after this one, at least `GC_MIN_LIVE`. The slots, not the cells in use, set the due point: a freed
/// cell does not bring the next collection in.
fn pace(live_nodes: usize, cell_slots: usize) -> usize {
    GC_MIN_LIVE.max(GROWTH * (live_nodes + cell_slots))
}

#[cfg(test)]
mod tests {
    use super::CellLiveness;
    use crate::term::{Store, T};

    const KEPT: i64 = 7;
    const GARBAGE: i64 = 1000;
    const COUNT: i64 = 100;

    #[test]
    fn collect_keeps_roots_and_reuses_the_rest() {
        let mut store = Store::new();
        let nil = store.nil;
        let kept = store.int(KEPT);
        let list = store.list(&[kept, nil]);
        let garbage: Vec<T> = (0..COUNT).map(|i| store.int(GARBAGE + i)).collect();
        let before = store.nodes.len();
        store.collect(&[list], &mut Vec::new(), &mut CellLiveness::default());
        assert_eq!(store.live, before - garbage.len());
        assert_eq!(store.int(KEPT), kept, "a root keeps its index");
        assert_eq!(store.list(&[kept, nil]), list, "the index still finds live terms");
        let reused = store.int(GARBAGE);
        assert_eq!(reused, garbage[0], "the lowest freed slot is reused first");
        assert_eq!(store.nodes.len(), before, "no new slot while a freed one is free");
    }
}
