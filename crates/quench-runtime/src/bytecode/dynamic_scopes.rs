//! Two projections of dynamic resolution over lexical parents. Binding sites
//! propagate down before lookup effects propagate up. Propagating owners back
//! down would incorrectly include siblings of a dynamic function.

use crate::bitset::BitSet;

/// Functions whose own or nested lookups require a complete environment.
#[derive(Default)]
pub(crate) struct CaptureOwners(BitSet);

impl CaptureOwners {
    pub(crate) fn contains(&self, id: usize) -> bool {
        self.0.contains(id)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub(crate) struct DynamicScopes<P> {
    parent: P,
    resolving: BitSet,
    pub(crate) owners: CaptureOwners,
}

impl<P: Fn(usize) -> Option<usize>> DynamicScopes<P> {
    /// Binding sites affect their descendants too. Other lookup effects
    /// such as direct eval originate only at the function that uses them.
    pub(crate) fn derive(
        count: usize,
        parent: P,
        binding_sites: impl Fn(usize) -> bool,
        lookup: impl Fn(usize) -> bool,
    ) -> Self {
        let mut resolving = BitSet::from_fn(count, binding_sites);
        extend_down(&mut resolving, &parent);
        let mut owners = BitSet::new(count);
        for id in 0..count {
            if !resolving.contains(id) {
                if !lookup(id) {
                    continue;
                }
                resolving.insert(id);
            }
            let mut current = Some(id);
            while let Some(owner) = current {
                if !owners.insert(owner) {
                    break;
                }
                current = parent(owner);
            }
        }
        Self { parent, resolving, owners: CaptureOwners(owners) }
    }

    /// Name binding and replay also need descendants of dynamic lookups.
    /// Only those consumers pay for this second projection.
    pub(crate) fn into_layout(mut self) -> (CaptureOwners, BitSet) {
        extend_down(&mut self.resolving, &self.parent);
        self.resolving.union_with(&self.owners.0);
        (self.owners, self.resolving)
    }
}

/// Follow each parent edge at most twice, independent of record order.
/// The first walk marks the path as seen. Only a path ending at a member
/// needs a second walk to publish membership back to its start.
fn extend_down(set: &mut BitSet, parent: &impl Fn(usize) -> Option<usize>) {
    if set.is_empty() {
        return;
    }
    let mut seen = BitSet::new(set.len());
    for start in 0..set.len() {
        let mut current = Some(start);
        while let Some(id) = current {
            if set.contains(id) {
                let mut child = start;
                while set.insert(child) {
                    child = parent(child).expect("walk reached a marked ancestor");
                }
                break;
            }
            if !seen.insert(id) {
                break;
            }
            current = parent(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn projections_match_parent_walks_in_every_three_record_graph() {
        // Independent of record order, including disconnected roots and cycles.
        for graph in 0..64 {
            let parent = |id: usize| match (graph >> (2 * id)) & 3usize {
                3 => None,
                p => Some(p),
            };
            let above = |id| std::iter::successors(Some(id), |&p| parent(p)).take(3);
            for bindings in 0..8usize {
                for lookups in 0..8usize {
                    let binds = |id| bindings & (1usize << id) != 0;
                    let lookup = |id| lookups & (1usize << id) != 0;
                    let dynamic = |id| lookup(id) || above(id).any(binds);
                    let (owners, reachable) =
                        DynamicScopes::derive(3, parent, binds, lookup).into_layout();
                    for id in 0..3 {
                        let owner = (0..3).any(|p| dynamic(p) && above(p).any(|a| a == id));
                        assert_eq!(owners.contains(id), owner);
                        assert_eq!(reachable.contains(id), owner || above(id).any(dynamic));
                    }
                }
            }
        }
    }

    #[test]
    fn deep_chain_visits_linearly_and_inherited_bindings_need_no_scan() {
        const COUNT: usize = 4097;
        let visits = Cell::new(0);
        let parent = |id: usize| {
            visits.set(visits.get() + 1);
            (id + 1 < COUNT).then_some(id + 1)
        };
        let scopes = DynamicScopes::derive(COUNT, parent, |id| id == COUNT - 1, |_| {
            panic!("a binding site already implies dynamic access")
        });
        let (owners, reachable) = scopes.into_layout();
        assert!((0..COUNT).all(|id| owners.contains(id) && reachable.contains(id)));
        assert!(visits.get() <= 5 * COUNT);
    }
}
