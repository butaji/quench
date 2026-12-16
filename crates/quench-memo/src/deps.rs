//! Which entries assume which dependency: the reactive index behind `Store::retire`. A mutation
//! that refutes a dependency retires exactly the entries listed under it. The index is a compressed
//! sparse row (CSR) layout, so a lookup is a binary search over the dependencies plus a slice.

use crate::assume::{Assumption, DepId};
use crate::store::EntryId;

/// A CSR map from dependency to the entries that assumed it. `keys` is sorted and unique, and the
/// entries of `keys[i]` are `targets[offsets[i]..offsets[i + 1]]`, ascending and unique.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DepIndex {
    keys: Vec<DepId>,
    offsets: Vec<usize>,
    targets: Vec<EntryId>,
}

impl DepIndex {
    /// The index of every `(entry, assumptions)` pair.
    pub fn build(entries: impl IntoIterator<Item = (EntryId, Vec<Assumption>)>) -> Self {
        let mut pairs = Vec::new();
        for (entry, assumptions) in entries {
            pairs.extend(assumptions.iter().map(|a| (a.dep, entry)));
        }
        Self::from_pairs(pairs)
    }

    /// Adds one entry's assumptions. The index stays sorted and deduplicated.
    pub fn add(&mut self, entry: EntryId, assumptions: &[Assumption]) {
        if assumptions.is_empty() {
            return;
        }
        let mut pairs: Vec<(DepId, EntryId)> = self.pairs().collect();
        pairs.extend(assumptions.iter().map(|a| (a.dep, entry)));
        *self = Self::from_pairs(pairs);
    }

    /// Every entry that assumed `dep`, ascending and unique.
    pub fn dependents(&self, dep: DepId) -> Vec<EntryId> {
        match self.keys.binary_search(&dep) {
            Ok(at) => self.targets[self.offsets[at]..self.offsets[at + 1]].to_vec(),
            Err(_) => Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    fn pairs(&self) -> impl Iterator<Item = (DepId, EntryId)> + '_ {
        self.keys
            .iter()
            .zip(self.offsets.windows(2))
            .flat_map(move |(&dep, range)| {
                self.targets[range[0]..range[1]]
                    .iter()
                    .map(move |&entry| (dep, entry))
            })
    }

    fn from_pairs(mut pairs: Vec<(DepId, EntryId)>) -> Self {
        pairs.sort_unstable();
        pairs.dedup();
        let mut index = Self {
            keys: Vec::new(),
            offsets: Vec::new(),
            targets: Vec::with_capacity(pairs.len()),
        };
        for (dep, entry) in pairs {
            if index.keys.last() != Some(&dep) {
                index.keys.push(dep);
                index.offsets.push(index.targets.len());
            }
            index.targets.push(entry);
        }
        index.offsets.push(index.targets.len());
        index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(dep: u64) -> Assumption {
        Assumption {
            dep: DepId(dep),
            observed: 0,
        }
    }

    #[test]
    fn build_groups_entries_by_dependency() {
        let index = DepIndex::build([
            (EntryId(1), vec![a(5), a(7)]),
            (EntryId(2), vec![a(5)]),
            (EntryId(3), vec![]),
        ]);
        assert_eq!(index.dependents(DepId(5)), vec![EntryId(1), EntryId(2)]);
        assert_eq!(index.dependents(DepId(7)), vec![EntryId(1)]);
        assert_eq!(index.dependents(DepId(9)), Vec::<EntryId>::new());
        assert!(!index.is_empty());
    }

    #[test]
    fn build_deduplicates_repeated_pairs() {
        let index = DepIndex::build([(EntryId(1), vec![a(5), a(5)])]);
        assert_eq!(index.dependents(DepId(5)), vec![EntryId(1)]);
    }

    #[test]
    fn build_sorts_entries_within_a_dependency() {
        let index = DepIndex::build([(EntryId(9), vec![a(5)]), (EntryId(2), vec![a(5)])]);
        assert_eq!(index.dependents(DepId(5)), vec![EntryId(2), EntryId(9)]);
    }

    #[test]
    fn empty_index_has_no_dependents() {
        let index = DepIndex::build(std::iter::empty());
        assert!(index.is_empty());
        assert_eq!(index.dependents(DepId(1)), Vec::<EntryId>::new());
    }

    #[test]
    fn add_merges_into_sorted_index() {
        let mut index = DepIndex::build([(EntryId(1), vec![a(5)])]);
        index.add(EntryId(0), &[a(5), a(3)]);
        assert_eq!(index.dependents(DepId(5)), vec![EntryId(0), EntryId(1)]);
        assert_eq!(index.dependents(DepId(3)), vec![EntryId(0)]);
    }

    #[test]
    fn add_to_default_index() {
        let mut index = DepIndex::default();
        index.add(EntryId(4), &[a(2)]);
        assert_eq!(index.dependents(DepId(2)), vec![EntryId(4)]);
        assert!(!index.is_empty());
    }

    #[test]
    fn add_same_pair_twice_is_idempotent() {
        let mut index = DepIndex::build([(EntryId(1), vec![a(5)])]);
        index.add(EntryId(1), &[a(5)]);
        assert_eq!(index.dependents(DepId(5)), vec![EntryId(1)]);
    }

    #[test]
    fn add_without_assumptions_keeps_index() {
        let mut index = DepIndex::build([(EntryId(1), vec![a(5)])]);
        let before = index.clone();
        index.add(EntryId(9), &[]);
        assert_eq!(index, before);
    }
}
