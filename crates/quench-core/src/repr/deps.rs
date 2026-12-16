//! Dependents of layouts. Code specialized on a layout subscribes to it; when a table leaves the
//! layout (by adding a key or widening a representation), the layout's dependents are retired
//! (marked dead, removed from the list). Nothing checks the layout on use: the retirement is the
//! check.

use crate::repr::layout::LayoutId;

/// A dependent: compiled code or a site's link that rests on a layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DepId(pub u32);

/// The subscription lists (one per layout, indexed by layout id) and the liveness bitset over
/// dependents.
#[derive(Default)]
pub struct Dependents {
    by_layout: Vec<Vec<DepId>>,
    /// Bit `d` set when dependent `d` is live.
    live: Vec<u64>,
    made: u32,
}

const fn word_and_mask(dep: DepId) -> (usize, u64) {
    let i = dep.0 as usize;
    (i / u64::BITS as usize, 1 << (i % u64::BITS as usize))
}

impl Dependents {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A new live dependent.
    pub fn new_dep(&mut self) -> DepId {
        let dep = DepId(self.made);
        self.made += 1;
        let (word, _) = word_and_mask(dep);
        if word == self.live.len() {
            self.live.push(0);
        }
        self.revive(dep);
        dep
    }

    /// Subscribes a live dependent to `layout`.
    pub fn subscribe(&mut self, layout: LayoutId, dep: DepId) {
        debug_assert!(self.is_live(dep), "subscribe of a retired dependent");
        let i = layout.index();
        if self.by_layout.len() <= i {
            self.by_layout.resize_with(i + 1, Vec::new);
        }
        self.by_layout[i].push(dep);
    }

    /// Removes the dependents of `layout`, marks them dead and returns those that were live.
    pub fn retire(&mut self, layout: LayoutId) -> Vec<DepId> {
        let Some(list) = self.by_layout.get_mut(layout.index()) else {
            return Vec::new();
        };
        let deps = std::mem::take(list);
        deps.into_iter().filter(|&d| self.cancel(d)).collect()
    }

    #[must_use]
    pub fn is_live(&self, dep: DepId) -> bool {
        let (word, mask) = word_and_mask(dep);
        self.live.get(word).is_some_and(|bits| bits & mask != 0)
    }

    /// Marks `dep` dead without touching any subscription list; returns whether it was live.
    pub fn cancel(&mut self, dep: DepId) -> bool {
        let was = self.is_live(dep);
        let (word, mask) = word_and_mask(dep);
        self.live[word] &= !mask;
        was
    }

    fn revive(&mut self, dep: DepId) {
        let (word, mask) = word_and_mask(dep);
        self.live[word] |= mask;
    }
}

/// A table moves from layout `from` to layout `to`. When the layout changes, the dependents of
/// `from` are retired; the same layout retires nothing. Returns `to`.
pub fn leave(deps: &mut Dependents, from: LayoutId, to: LayoutId) -> LayoutId {
    if to != from {
        deps.retire(from);
    }
    to
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repr::layout::{A, B, EMPTY, Layouts};
    use crate::repr::lattice::Repr;

    #[test]
    fn retire_kills_only_that_layouts_dependents() {
        let mut layouts = Layouts::new();
        let mut deps = Dependents::new();
        let a = layouts.add(EMPTY, A, Repr::I64);
        let b = layouts.add(EMPTY, B, Repr::I64);
        let (d1, d2) = (deps.new_dep(), deps.new_dep());
        deps.subscribe(a, d1);
        deps.subscribe(b, d2);
        assert_eq!(deps.retire(a), vec![d1]);
        assert!(!deps.is_live(d1));
        assert!(deps.is_live(d2));
        assert!(deps.retire(a).is_empty());
    }

    #[test]
    fn leave_retires_only_on_a_layout_change() {
        let mut layouts = Layouts::new();
        let mut deps = Dependents::new();
        let a = layouts.add(EMPTY, A, Repr::I64);
        let d = deps.new_dep();
        deps.subscribe(a, d);
        assert_eq!(leave(&mut deps, a, a), a);
        assert!(deps.is_live(d));
        let next = layouts.add(a, B, Repr::I64);
        assert_eq!(leave(&mut deps, a, next), next);
        assert!(!deps.is_live(d));
    }
}
