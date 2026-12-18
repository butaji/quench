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
#[path = "dynamic_scopes/tests.rs"]
mod tests;
