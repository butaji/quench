//! The memo: the one code cache, generic in its key. A key names what a residual was made for; an entry is only ever
//! made by `lifecycle::install` or `lifecycle::publish`, so a memoized residual is live and generation-checked.
//! Retirement is eviction through the registry's index: `retire` bumps the dependency, the registry names the frames
//! that rested on it, and the memo evicts the keys of those frames (one map, frame to key, built at insert). The
//! evicted residuals are returned, so callers run their side effects outside any borrow. Nothing keeps history: an
//! evicted entry is gone.
//!
//! The incremental chain is three instances of this one type: `Memo<Key, FactSet>` (abstract), `Memo<Key, Program>`
//! (specialize on the interpreter), and a code memo whose build specializes on the emitting tier. Code readers are a
//! fourth, keyed by (code, owner).

use std::collections::HashMap;
use std::collections::hash_map::Entry as Slot;
use std::hash::Hash;

use crate::admission::{Admission, CodeBudget, Declined, admit};
use crate::binding::Stamp;
use crate::combinator::Combinator;
use crate::lifecycle::{self, AffectedFrames, Change, Decline, Entry, Live, Pending, Plan, Stale};
use crate::registry::{FrameId, Registry};

/// What a specialized residual is keyed by: the combinator and the stamps it was specialized under. Stamps are kept
/// sorted and unique, so key equality is set equality.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    combinator: Combinator,
    evidence: Evidence,
}

/// A quickened site's single stamp fits inside the key, including in
/// reverse-index entries. Only a group of dependencies needs a slice.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Evidence {
    One(Stamp),
    Group(Box<[Stamp]>),
}

impl Key {
    pub fn single(combinator: Combinator, stamp: Stamp) -> Self {
        Self { combinator, evidence: Evidence::One(stamp) }
    }

    pub fn new(combinator: Combinator, evidence: Vec<Stamp>) -> Self {
        let stamps = Stamp::canonical(evidence);
        match stamps.as_slice() {
            [stamp] => Self::single(combinator, *stamp),
            _ => Self { combinator, evidence: Evidence::Group(stamps.into_boxed_slice()) },
        }
    }
    pub fn combinator(&self) -> &Combinator {
        &self.combinator
    }
    pub fn evidence(&self) -> &[Stamp] {
        match &self.evidence {
            Evidence::One(stamp) => std::slice::from_ref(stamp),
            Evidence::Group(stamps) => stamps,
        }
    }
}

/// Why `get_or_specialize` returned no entry: the specializer declined, the cost model did not admit the plan, the
/// plan's generations no longer hold (nothing is memoized), or the key names evidence the plan does not rest on (a
/// caller's mistake, refused).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoError<F> {
    Declined(Decline<F>),
    Unadmitted(Declined),
    Stale(Stale),
    EvidenceMismatch,
}

/// The memo of residuals of type `R` by key `K`: live entries by key, and the frame-to-key index retirement reads.
pub struct Memo<K, R> {
    entries: HashMap<K, Entry<Live, R>>,
    frames: HashMap<FrameId, K>,
}

impl<K, R> Default for Memo<K, R> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            frames: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash + Clone, R> Memo<K, R> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `key` has a live entry.
    pub fn contains(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    /// The residual of the live entry for `key`, if this memo holds one.
    pub fn get(&self, key: &K) -> Option<&R> {
        self.entries.get(key).map(Entry::residual)
    }

    /// The residual of the live entry whose frame is `frame`, if this memo holds it.
    pub fn residual_of(&self, frame: FrameId) -> Option<&R> {
        let key = self.frames.get(&frame)?;
        self.entries.get(key).map(Entry::residual)
    }

    /// Makes `entry` live under `key`. Only an `Entry<Live, _>` (made by `lifecycle`) can be inserted, and the caller
    /// checks that `key` is absent: a memo holds one entry per key.
    pub fn insert(&mut self, key: K, entry: Entry<Live, R>) -> &Entry<Live, R> {
        debug_assert!(!self.entries.contains_key(&key), "a key is inserted once, after a miss");
        self.frames.insert(entry.frame(), key.clone());
        self.entries.entry(key).or_insert(entry)
    }

    /// Bumps `change`'s dependency once, evicts every entry whose frame the registry retired, and returns the retired
    /// frames with the residuals evicted. The other entries stay.
    pub fn retire(&mut self, registry: &mut impl Registry, change: &Change) -> (AffectedFrames, Vec<R>) {
        let affected = lifecycle::invalidate(*change, registry);
        let evicted = self.follow(&affected);
        (affected, evicted)
    }

    /// Evicts what `affected` retired, for a memo that did not perform the bump (the other memos of one registry).
    pub fn follow(&mut self, affected: &AffectedFrames) -> Vec<R> {
        affected.frames.iter().filter_map(|frame| self.drop_frame(*frame)).collect()
    }

    /// Removes the entry of `frame` and returns its residual. The caller frees the frame in the registry when no change
    /// retired it (a dead consumer's release).
    pub fn drop_frame(&mut self, frame: FrameId) -> Option<R> {
        let key = self.frames.remove(&frame)?;
        self.entries.remove(&key).map(Entry::into_residual)
    }

    /// Removes every entry and returns them, so the caller frees their frames (`Dependencies::release`) when no change
    /// retired them.
    pub fn drain(&mut self) -> Vec<Entry<Live, R>> {
        self.frames.clear();
        self.entries.drain().map(|(_, entry)| entry).collect()
    }

    /// Removes the live entry of `key` and returns it, so the caller frees its frame (`Dependencies::release`) when no
    /// change retired it: a key's entry is replaced by removing it, then inserting the new one.
    pub fn remove(&mut self, key: &K) -> Option<Entry<Live, R>> {
        let entry = self.entries.remove(key)?;
        self.frames.remove(&entry.frame());
        Some(entry)
    }

    /// The bytes of the entries and the frame index: the memo's footprint.
    pub fn memory_bytes(&self) -> usize {
        self.entries.capacity() * size_of::<(K, Entry<Live, R>)>() + self.frames.capacity() * size_of::<(FrameId, K)>()
    }
}

impl<R> Memo<Key, R> {
    /// The live entry for `key`, specializing it with `build` on a miss. A hit never runs `build` and spends no budget.
    /// A miss is admitted by the cost model (`admission`, charged to `budget`) and installed through
    /// `lifecycle::install`: a plan the model refuses, or one that is stale, is an error and nothing is inserted.
    /// A stale plan has already been admitted, so its budget is spent.
    pub fn get_or_specialize<F>(
        &mut self,
        registry: &mut impl Registry,
        admission: &Admission,
        budget: &mut CodeBudget,
        key: Key,
        build: impl FnOnce() -> Result<Plan<Pending, R>, Decline<F>>,
    ) -> Result<&Entry<Live, R>, MemoError<F>> {
        let slot = match self.entries.entry(key) {
            Slot::Occupied(hit) => return Ok(hit.into_mut()),
            Slot::Vacant(slot) => slot,
        };
        let plan = build().map_err(MemoError::Declined)?;
        if plan.stamps() != slot.key().evidence() {
            return Err(MemoError::EvidenceMismatch);
        }
        let admitted = admit(admission, budget).map_err(MemoError::Unadmitted)?;
        let entry = lifecycle::install(plan, admitted, registry).map_err(MemoError::Stale)?;
        self.frames.insert(entry.frame(), slot.key().clone());
        Ok(slot.insert(entry))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abstraction::{FactSet, Proofs};
    use crate::binding::{Dep, Edge, Generation, Space};
    use crate::lifecycle::{abstraction_plan, publish, specialize};
    use crate::projection::Facts;
    use crate::region::Program;
    use crate::snapshot::Snapshot;
    use crate::testing::{Relabel, leaf, observed, profitable, program};
    use crate::dependencies::Dependencies;

    const A: Dep = Dep::owner(Space(9), 1);
    const B: Dep = Dep::owner(Space(9), 2);

    fn no_build<R>() -> Result<Plan<Pending, R>, Decline<()>> {
        unreachable!("a memo hit must not specialize again")
    }

    /// The stamps of a snapshot on `dep` at `generation`, as the key of `leaf(op)` under it.
    fn key_on(op: u16, dep: Dep, generation: Generation, edge: &Edge<'_>) -> (Key, Snapshot) {
        let snapshot = observed(edge, dep, generation);
        (Key::new(leaf(op), snapshot.stamps()), snapshot)
    }

    #[test]
    fn stamps_are_a_set_across_keys_snapshots_and_plans() {
        Edge::scope(|edge| {
            let a = observed(edge, A, Generation::INITIAL);
            let b = observed(edge, B, Generation::INITIAL);
            let snapshot = Snapshot::new(
                vec![],
                vec![b.stable()[0], a.stable()[0]],
                vec![],
                vec![a.proofs()[0], b.proofs()[0]],
            );
            let first = a.proofs()[0].stamp();
            let second = b.proofs()[0].stamp();
            assert_eq!(Key::single(leaf(1), first), Key::new(leaf(1), vec![first, first]));
            let key = Key::new(leaf(1), vec![second, first, second]);
            assert_eq!(key.evidence(), &[first, second]);
            let plan = abstraction_plan(&Proofs, &snapshot);
            assert_eq!(plan.stamps(), key.evidence());
            let newer = Stamp { generation: Generation(2), ..first };
            assert_eq!(Stamp::canonical(vec![newer, first, newer]), [first, newer]);
        });
    }

    #[test]
    fn a_memo_hit_returns_the_entry_without_specializing() {
        Edge::scope(|edge| {
            let (key, snapshot) = key_on(1, A, Generation::INITIAL, edge);
            let mut registry = Dependencies::new();
            let mut memo = Memo::<Key, Program>::new();
            let build = || specialize(&program(leaf(1)), &snapshot, &mut Relabel);
            let first = memo
                .get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key.clone(), build)
                .expect("installs")
                .frame();
            let hit = memo
                .get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key, no_build)
                .expect("a hit");
            assert_eq!(hit.frame(), first);
        });
    }

    #[test]
    fn a_stale_plan_is_refused_and_nothing_is_memoized() {
        Edge::scope(|edge| {
            let (key, snapshot) = key_on(1, A, Generation::INITIAL, edge);
            let mut registry = Dependencies::new();
            lifecycle::invalidate(Change { dependency: A }, &mut registry);
            let mut memo = Memo::<Key, Program>::new();
            let build = || specialize(&program(leaf(1)), &snapshot, &mut Relabel);
            let refused = memo.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key.clone(), build);
            assert!(matches!(refused, Err(MemoError::Stale(_))));
            let declined = memo.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key, || Err(Decline::<()>::NothingToSpecialize));
            assert_eq!(declined.err(), Some(MemoError::Declined(Decline::NothingToSpecialize)));
        });
    }

    #[test]
    fn a_plan_must_rest_on_the_evidence_its_key_names() {
        Edge::scope(|edge| {
            let (_, snapshot) = key_on(1, A, Generation::INITIAL, edge);
            let mut registry = Dependencies::new();
            let mut memo = Memo::<Key, Program>::new();
            let wrong = Key::new(
                leaf(1),
                vec![Stamp {
                    dependency: B,
                    generation: Generation::INITIAL,
                }],
            );
            let build = || specialize(&program(leaf(1)), &snapshot, &mut Relabel);
            let refused = memo.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), wrong, build);
            assert_eq!(refused.err(), Some(MemoError::EvidenceMismatch));
        });
    }

    #[test]
    fn retire_evicts_exactly_the_dependents_across_the_chain() {
        Edge::scope(|edge| {
            let mut registry = Dependencies::new();
            let mut facts = Memo::<Key, FactSet>::new();
            let mut ir = Memo::<Key, Program>::new();
            let (key_a, snap_a) = key_on(1, A, Generation::INITIAL, edge);
            let (key_b, snap_b) = key_on(2, B, Generation::INITIAL, edge);
            let facts_a = || Ok::<_, Decline<()>>(abstraction_plan(&Proofs, &snap_a));
            facts
                .get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key_a.clone(), facts_a)
                .expect("facts on A");
            let facts_b = || Ok::<_, Decline<()>>(abstraction_plan(&Proofs, &snap_b));
            facts
                .get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key_b.clone(), facts_b)
                .expect("facts on B");
            let ir_a = || specialize(&program(leaf(1)), &snap_a, &mut Relabel);
            ir.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key_a.clone(), ir_a)
                .expect("ir on A");
            let ir_b = || specialize(&program(leaf(2)), &snap_b, &mut Relabel);
            ir.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key_b.clone(), ir_b)
                .expect("ir on B");

            let (affected, _) = ir.retire(&mut registry, &Change { dependency: A });
            assert_eq!(
                affected.frames.len(),
                2,
                "the registry lists the A frames of both memos"
            );
            facts.follow(&affected);
            assert_eq!(
                registry.generation(A),
                Generation(2),
                "one change bumps once, however many memos follow"
            );
            // B's entries are still memoized: a hit runs no build.
            assert!(
                facts
                    .get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key_b.clone(), no_build)
                    .is_ok()
            );
            assert!(ir.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key_b, no_build).is_ok());
            // A's are gone: their old key no longer hits, and its generation is stale, so nothing is installed.
            let stale_a = ir.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key_a, || {
                specialize(&program(leaf(1)), &snap_a, &mut Relabel)
            });
            assert!(matches!(stale_a, Err(MemoError::Stale(_))));
        });
    }

    #[test]
    fn a_renewed_generation_installs_after_eviction() {
        Edge::scope(|edge| {
            let mut registry = Dependencies::new();
            let mut facts = Memo::<Key, FactSet>::new();
            let (key, snapshot) = key_on(1, A, Generation::INITIAL, edge);
            facts
                .get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key, || {
                    Ok::<_, Decline<()>>(abstraction_plan(&Proofs, &snapshot))
                })
                .expect("installs");
            facts.retire(&mut registry, &Change { dependency: A });
            let renewed = observed(edge, A, Generation(2));
            let fresh = Key::new(leaf(1), renewed.stamps());
            let entry = facts.get_or_specialize::<()>(&mut registry, &profitable(), &mut CodeBudget(1 << 16), fresh, || {
                Ok(abstraction_plan(&Proofs, &renewed))
            });
            assert!(
                entry
                    .expect("the new generation installs")
                    .residual()
                    .holds(1)
            );
        });
    }

    #[test]
    fn retirement_hands_back_the_evicted_residuals_by_the_registry_index() {
        let mut registry = Dependencies::new();
        let mut memo = Memo::<u16, u32>::new();
        let on_a = Stamp { dependency: A, generation: Generation::INITIAL };
        let on_b = Stamp { dependency: B, generation: Generation::INITIAL };
        memo.insert(1, publish(10, &[on_a], &mut registry).expect("on A"));
        let kept = publish(20, &[on_b], &mut registry).expect("on B");
        let kept_frame = kept.frame();
        memo.insert(2, kept);
        memo.insert(3, publish(30, &[on_a, on_b], &mut registry).expect("on A and B"));
        assert_eq!(memo.residual_of(kept_frame), Some(&20));

        let (affected, mut evicted) = memo.retire(&mut registry, &Change { dependency: A });
        evicted.sort_unstable();
        assert_eq!(affected.frames.len(), 2);
        assert_eq!(evicted, vec![10, 30], "the residuals of the frames resting on A");
        assert!(!memo.contains(&1) && !memo.contains(&3));
        assert!(memo.contains(&2), "B's entry stays");
        assert_eq!(memo.residual_of(kept_frame), Some(&20));
        assert_eq!(memo.drop_frame(kept_frame), Some(20));
        assert!(!memo.contains(&2) && memo.residual_of(kept_frame).is_none());
    }
}
