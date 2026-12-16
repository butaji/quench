//! The first-demand order of entries: the order in which a run first demanded them. The store
//! persists it at publish, and the next run prefetches along the last run's order, one step ahead
//! of each demand.

use std::cell::RefCell;
use std::collections::BTreeSet;

use crate::store::EntryId;

/// The last run's order (read-only) and this run's first demands (recorded through `&self`).
#[derive(Debug, Default)]
pub struct FirstUse {
    last: Vec<EntryId>,
    /// `last`'s entries sorted by id, each with its position in `last`: a lookup by id.
    rank: Vec<(EntryId, u32)>,
    run: RefCell<Run>,
}

#[derive(Debug, Default)]
struct Run {
    order: Vec<EntryId>,
    seen: BTreeSet<EntryId>,
}

impl FirstUse {
    /// The order of the last run, with repeated entries kept at their first position.
    pub fn from_last_run(order: Vec<EntryId>) -> Self {
        let last = unique(order.into_iter());
        Self {
            rank: rank_of(&last),
            last,
            run: RefCell::default(),
        }
    }

    /// Records `entry` as demanded this run, once. Returns the entry ranked right after `entry`
    /// in the last run's order: the one to prefetch next.
    pub fn note(&self, entry: EntryId) -> Option<EntryId> {
        {
            let mut run = self.run.borrow_mut();
            if run.seen.insert(entry) {
                run.order.push(entry);
            }
        }
        self.successor(entry)
    }

    /// The first `n` entries of the last run's order.
    pub fn head(&self, n: usize) -> &[EntryId] {
        &self.last[..n.min(self.last.len())]
    }

    /// This run's first-demand order, then the last run's entries this run never demanded, in
    /// their last-run order, so a short run does not erase the order.
    pub fn this_run(&self) -> Vec<EntryId> {
        let run = self.run.borrow();
        let mut order = run.order.clone();
        order.extend(
            self.last
                .iter()
                .copied()
                .filter(|id| !run.seen.contains(id)),
        );
        order
    }

    /// Renumbers entries after store compaction. Entries `map` drops leave both orders.
    pub fn remap(&mut self, map: impl Fn(EntryId) -> Option<EntryId>) {
        self.last = unique(self.last.iter().copied().filter_map(&map));
        self.rank = rank_of(&self.last);
        let run = self.run.get_mut();
        run.order = unique(run.order.iter().copied().filter_map(&map));
        run.seen = run.order.iter().copied().collect();
    }

    fn successor(&self, entry: EntryId) -> Option<EntryId> {
        let at = self.rank.binary_search_by_key(&entry, |&(id, _)| id).ok()?;
        self.last.get(self.rank[at].1 as usize + 1).copied()
    }
}

/// `ids` with repeats dropped, each kept at its first position.
fn unique(ids: impl Iterator<Item = EntryId>) -> Vec<EntryId> {
    let mut seen = BTreeSet::new();
    ids.filter(|id| seen.insert(*id)).collect()
}

/// `last`'s entries sorted by id, each with its position in `last`. `last` has no repeats.
fn rank_of(last: &[EntryId]) -> Vec<(EntryId, u32)> {
    let mut rank: Vec<(EntryId, u32)> = last
        .iter()
        .enumerate()
        .map(|(at, &id)| (id, at as u32))
        .collect();
    rank.sort_unstable();
    rank
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(raw: &[u32]) -> Vec<EntryId> {
        raw.iter().map(|&n| EntryId(n)).collect()
    }

    #[test]
    fn note_returns_successor_in_last_order() {
        let first_use = FirstUse::from_last_run(ids(&[3, 1, 2]));
        assert_eq!(first_use.note(EntryId(3)), Some(EntryId(1)));
        assert_eq!(first_use.note(EntryId(1)), Some(EntryId(2)));
        assert_eq!(first_use.note(EntryId(2)), None);
    }

    #[test]
    fn note_of_unknown_entry_has_no_successor() {
        let first_use = FirstUse::from_last_run(ids(&[3, 1]));
        assert_eq!(first_use.note(EntryId(9)), None);
    }

    #[test]
    fn head_is_prefix_of_last_order() {
        let first_use = FirstUse::from_last_run(ids(&[3, 1, 2]));
        assert_eq!(first_use.head(2), ids(&[3, 1]).as_slice());
        assert_eq!(first_use.head(0), &[] as &[EntryId]);
        assert_eq!(first_use.head(99), ids(&[3, 1, 2]).as_slice());
    }

    #[test]
    fn from_last_run_keeps_first_position_of_repeats() {
        let first_use = FirstUse::from_last_run(ids(&[1, 2, 1, 3]));
        assert_eq!(first_use.head(4), ids(&[1, 2, 3]).as_slice());
        assert_eq!(first_use.note(EntryId(1)), Some(EntryId(2)));
    }

    #[test]
    fn this_run_records_first_demands_once() {
        let first_use = FirstUse::from_last_run(Vec::new());
        first_use.note(EntryId(5));
        first_use.note(EntryId(2));
        first_use.note(EntryId(5));
        assert_eq!(first_use.this_run(), ids(&[5, 2]));
    }

    #[test]
    fn this_run_appends_undemanded_last_entries_in_last_order() {
        let first_use = FirstUse::from_last_run(ids(&[3, 1, 2, 4]));
        first_use.note(EntryId(1));
        first_use.note(EntryId(3));
        assert_eq!(first_use.this_run(), ids(&[1, 3, 2, 4]));
    }

    #[test]
    fn remap_renumbers_and_drops_entries() {
        let mut first_use = FirstUse::from_last_run(ids(&[3, 1, 2]));
        first_use.note(EntryId(3));
        first_use.note(EntryId(1));
        first_use.remap(|id| {
            if id == EntryId(1) {
                None
            } else {
                Some(EntryId(id.0 * 10))
            }
        });
        assert_eq!(first_use.head(2), ids(&[30, 20]).as_slice());
        assert_eq!(first_use.this_run(), ids(&[30, 20]));
        assert_eq!(first_use.note(EntryId(30)), Some(EntryId(20)));
        assert_eq!(first_use.note(EntryId(20)), None);
    }
}
