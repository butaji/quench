//! Collection of the term store: a non-moving mark from the roots, then the unmarked overlay nodes
//! are freed for reuse. No term moves, so every root and every term a live node holds keeps its
//! index. The mapped base never changes and is never freed. Only the evaluator collects, at a safe
//! point, and passes every term it holds as a root (`eval::gc_roots`); a term held anywhere else
//! would be reused under its holder.

use super::{GROWTH, LOAD_DEN, LOAD_NUM, Node, NodeRef, Store, T};

/// The smallest live set worth a collection: the in-use count below which no collection is due. A
/// collection marks everything live, so one that reclaims less than this is not worth its marking.
pub(super) const GC_MIN_LIVE: usize = 1 << 12;

/// The cells of the machine's heap. A cell's address is an integer term, so a collection frees every
/// cell no reachable integer names; `free` lists the slots `alloc` takes first. Image cells are
/// pinned: they are roots of every collection and never freed.
#[derive(Default)]
pub struct CellLiveness {
    free: Vec<usize>,
    pinned: usize,
}

impl CellLiveness {
    /// The liveness of the `count` cells an image holds: all pinned.
    #[must_use]
    pub fn pinned(count: usize) -> Self {
        Self { free: Vec::new(), pinned: count }
    }

    /// Stores `cell` in a free slot of `heap` (not counted), or in a new one (counted in `store`'s
    /// `in_use`), and returns its address.
    pub fn alloc(&mut self, store: &mut Store, heap: &mut Vec<Vec<T>>, cell: Vec<T>) -> usize {
        match self.free.pop() {
            Some(a) => {
                heap[a] = cell;
                a
            }
            None => {
                heap.push(cell);
                store.in_use += 1;
                heap.len() - 1
            }
        }
    }
}

impl Store {
    /// Whether a collection is due: the count of nodes and run-time cell slots in use has reached the
    /// due point. The safe point's whole check.
    #[must_use]
    pub fn collect_due(&self) -> bool {
        self.in_use >= self.gc_at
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
            let Some(i) = (t as usize).checked_sub(base) else {
                // A base-layer integer can be a cell's address too: `int` returns the base's node.
                if let NodeRef::Int(addr) = self.node(T(t)) {
                    reach_cell(addr, heap, &mut cell_marked, &mut work);
                }
                continue;
            };
            if marked[i] {
                continue;
            }
            marked[i] = true;
            match &self.nodes[i] {
                Node::List(items) => work.extend_from_slice(items),
                Node::Int(addr) => reach_cell(*addr, heap, &mut cell_marked, &mut work),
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
        self.in_use = self.live + (heap.len() - cells.pinned);
        self.gc_at = pace(self.in_use);
    }

}

/// Marks the cell at address `addr`, if it is one not yet marked, and queues what it holds.
fn reach_cell(addr: i64, heap: &[Vec<T>], cell_marked: &mut [bool], work: &mut Vec<T>) {
    if let Some(a) = usize::try_from(addr).ok().filter(|&a| a < cell_marked.len() && !cell_marked[a]) {
        cell_marked[a] = true;
        work.extend_from_slice(&heap[a]);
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
}

/// The in-use count at which the next collection is due: twice the count in use after a collection,
/// at least `GC_MIN_LIVE`. Freed cell slots stay in the count, so freeing a cell does not bring the
/// next collection in.
fn pace(in_use: usize) -> usize {
    GC_MIN_LIVE.max(GROWTH * in_use)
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
