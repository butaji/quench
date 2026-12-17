//! Collection of the term store: a non-moving mark from the roots, then the unmarked overlay nodes
//! are freed for reuse. No term moves, so every root and every term a live node holds keeps its
//! index. The mapped base never changes and is never freed. Only the evaluator collects, at a safe
//! point, and passes every term it holds as a root (`eval::gc_roots`); a term held anywhere else
//! would be reused under its holder.

use super::{GROWTH, LOAD_DEN, LOAD_NUM, Node, Store, T};

/// The live count before the first collection is due, and the least it is set to after one.
const GC_MIN_LIVE: usize = 1 << 16;

impl Store {
    /// Whether the live count has reached the level at which a collection is due.
    #[must_use]
    pub fn collect_due(&self) -> bool {
        self.live >= self.gc_due_at.max(GC_MIN_LIVE)
    }

    /// Frees every overlay node not reachable from `roots` or `nil`.
    pub fn collect(&mut self, roots: &[T]) {
        let base = self.base_len();
        let mut marked = vec![false; self.nodes.len()];
        let mut work = roots.to_vec();
        work.push(self.nil);
        while let Some(T(t)) = work.pop() {
            let Some(i) = (t as usize).checked_sub(base) else { continue };
            if marked[i] {
                continue;
            }
            marked[i] = true;
            if let Node::List(items) = &self.nodes[i] {
                work.extend_from_slice(items);
            }
        }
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
        self.gc_due_at = self.live * GROWTH;
    }
}

#[cfg(test)]
mod tests {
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
        store.collect(&[list]);
        assert_eq!(store.live, before - garbage.len());
        assert_eq!(store.int(KEPT), kept, "a root keeps its index");
        assert_eq!(store.list(&[kept, nil]), list, "the index still finds live terms");
        let reused = store.int(GARBAGE);
        assert_eq!(reused, garbage[0], "the lowest freed slot is reused first");
        assert_eq!(store.nodes.len(), before, "no new slot while a freed one is free");
    }
}
