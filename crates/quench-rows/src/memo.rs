//! The memo: the one code cache, generic in its key. A key names what a residual was made for; an entry is only ever
//! made by `lifecycle::install` or `lifecycle::publish`, so a memoized residual is live and generation-checked.
//! Retirement is eviction through the registry's index: `retire` bumps the dependency, the registry names the frames
//! that rested on it, and the memo evicts the keys of those frames (one map, frame to key, built at insert). The
//! evicted residuals are returned, so callers run their side effects outside any borrow. Nothing keeps history: an
//! evicted entry is gone.
//!
//! The incremental chain is three instances of this one type: `Memo<Key, Full, FactSet>` (abstract), `Memo<Key, Full, Program>`
//! (specialize on the interpreter), and a code memo whose build specializes on the emitting tier. Code readers are a
//! fourth, keyed by (code, owner).

use std::collections::HashMap;
use std::hash::Hash;

use crate::admission::{Admission, Admitted, CodeBudget, Declined, admit};
use crate::binding::{Evidence, Stamp};
use crate::combinator::Combinator;
use crate::depth_state::DepthLevel;
use crate::lifecycle::{self, AffectedFrames, Change, Decline, Entry, Plan, Stale};
use crate::registry::{FrameId, Registry};
use crate::residual::{CensusLease, Certificate, Installed};

/// What a specialized residual is keyed by: the combinator and the stamps it was specialized under. Stamps are kept
/// sorted and unique, so key equality is set equality.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key<C = Combinator> {
    combinator: C,
    evidence: Evidence,
}

impl<C> Key<C> {
    pub fn single(combinator: C, stamp: Stamp) -> Self {
        Self { combinator, evidence: Evidence::One(stamp) }
    }

    pub fn new(combinator: C, evidence: Vec<Stamp>) -> Self {
        let stamps = Stamp::canonical(evidence);
        Self { combinator, evidence: Evidence::new(stamps.into()) }
    }
    pub fn combinator(&self) -> &C {
        &self.combinator
    }
    pub fn evidence(&self) -> &[Stamp] {
        self.evidence.as_slice()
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

/// The memo of residuals of type `R` at depth `D` by key `K`: live entries by key, and the frame-to-key index retirement reads.
pub struct Memo<K, D: DepthLevel, R> {
    entries: HashMap<K, Live<D, R>>,
    frames: HashMap<FrameId, K>,
    installed: Installed,
}

/// A live entry with the census lease its exits hold: evicting the entry releases them.
struct Live<D: DepthLevel, R> {
    entry: Entry<D, R>,
    _census: CensusLease,
}

impl<D: DepthLevel, R> Live<D, R> {
    fn new(entry: Entry<D, R>, installed: &Installed) -> Self {
        let census = installed.add(entry.certificate());
        Self { entry, _census: census }
    }
}

impl<K, D: DepthLevel, R> Default for Memo<K, D, R> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            frames: HashMap::new(),
            installed: Installed::default(),
        }
    }
}

impl<K: Eq + Hash + Clone, D: DepthLevel, R> Memo<K, D, R> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `key` has a live entry.
    pub fn contains(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    /// The residual of the live entry for `key`, if this memo holds one.
    pub fn get(&self, key: &K) -> Option<&R> {
        self.entries.get(key).map(|live| live.entry.residual())
    }

    /// The residual of the live entry whose frame is `frame`, if this memo holds it.
    pub fn residual_of(&self, frame: FrameId) -> Option<&R> {
        let key = self.frames.get(&frame)?;
        self.entries.get(key).map(|live| live.entry.residual())
    }

    /// The Jones census of the live entries: the exit edges of the classified `Exiting` residuals they keep.
    pub fn jones_count(&self) -> usize {
        self.installed.jones_count()
    }

    /// Makes `entry` live under `key`. Only an `Entry<D, _>` (made by `lifecycle`) can be inserted, and the caller
    /// checks that `key` is absent: a memo holds one entry per key.
    pub fn insert(&mut self, key: K, entry: Entry<D, R>) -> &Entry<D, R> {
        // A different consumer may have retired this slot without forwarding the change.
        // Reuse proves the old occupant is dead. Evict it before the slot names its new key.
        if let Some(previous) = self.frames.insert(entry.frame(), key.clone()) {
            self.entries.remove(&previous);
        }
        &self.entries.entry(key).or_insert_with(|| Live::new(entry, &self.installed)).entry
    }

    /// Installs `plan` under `key` with its exit `certificate`, admitted by the cost model (`admitted`), through
    /// `lifecycle::install`. A stale plan is an error and nothing is inserted. The caller checks that `key` is absent.
    pub fn install_keyed(
        &mut self,
        key: K,
        plan: Plan<D, R>,
        certificate: Certificate,
        admitted: Admitted,
        registry: &mut impl Registry,
    ) -> Result<&Entry<D, R>, Stale> {
        let entry = lifecycle::install(plan, certificate, admitted, registry)?;
        Ok(self.insert(key, entry))
    }

    /// Bumps `change`'s dependency once, evicts every entry whose frame the registry retired, and returns the retired
    /// frames with the keys and residuals evicted. The other entries stay.
    pub fn retire(&mut self, registry: &mut impl Registry, change: &Change) -> (AffectedFrames, Vec<(K, R)>) {
        let affected = lifecycle::invalidate(*change, registry);
        let evicted = self.follow(&affected);
        (affected, evicted)
    }

    /// Evicts what `affected` retired, for a memo that did not perform the bump (the other memos of one registry).
    pub fn follow(&mut self, affected: &AffectedFrames) -> Vec<(K, R)> {
        affected.frames.iter().filter_map(|frame| self.drop_frame(*frame)).collect()
    }

    /// Evicts the entries whose frame `live` no longer holds, and returns their residuals: what a change retired in the
    /// registry without this memo following it, so the memo frees them.
    pub fn sweep(&mut self, live: impl Fn(FrameId) -> bool) -> Vec<R> {
        let dead: Vec<FrameId> = self.frames.keys().copied().filter(|frame| !live(*frame)).collect();
        dead.into_iter().filter_map(|frame| self.drop_frame(frame).map(|(_, residual)| residual)).collect()
    }

    /// Removes the entry of `frame` and returns its key and residual. The caller frees the frame in the registry when
    /// no change retired it (a dead consumer's release).
    pub fn drop_frame(&mut self, frame: FrameId) -> Option<(K, R)> {
        let key = self.frames.remove(&frame)?;
        let live = self.entries.remove(&key)?;
        Some((key, live.entry.retire().into_residual()))
    }

    /// Removes every entry and returns them, so the caller frees their frames (`Dependencies::release`) when no change
    /// retired them.
    pub fn drain(&mut self) -> Vec<Entry<D, R>> {
        self.frames.clear();
        self.entries.drain().map(|(_, live)| live.entry).collect()
    }

    /// Removes the live entry of `key` and returns it, so the caller frees its frame (`Dependencies::release`) when no
    /// change retired it: a key's entry is replaced by removing it, then inserting the new one.
    pub fn remove(&mut self, key: &K) -> Option<Entry<D, R>> {
        let live = self.entries.remove(key)?;
        self.frames.remove(&live.entry.frame());
        Some(live.entry)
    }

    /// The bytes of the entries and the frame index: the memo's footprint.
    pub fn memory_bytes(&self) -> usize {
        self.entries.capacity() * size_of::<(K, Live<D, R>)>() + self.frames.capacity() * size_of::<(FrameId, K)>()
    }
}

impl<C: Clone + Eq + Hash, D: DepthLevel, R> Memo<Key<C>, D, R> {
    /// The live entry for `key`, specializing it with `build` on a miss. A hit never runs `build` and spends no budget.
    /// A miss is admitted by the cost model (`admission`, charged to `budget`) and installed with its exit
    /// `certificate` through `lifecycle::install`: a plan the model refuses, or one that is stale, is an error and
    /// nothing is inserted. A stale plan has already been admitted, so its budget is spent.
    pub fn get_or_specialize<F>(
        &mut self,
        registry: &mut impl Registry,
        admission: &Admission,
        budget: &mut CodeBudget,
        key: Key<C>,
        certificate: Certificate,
        build: impl FnOnce() -> Result<Plan<D, R>, Decline<F>>,
    ) -> Result<&Entry<D, R>, MemoError<F>> {
        if self.entries.contains_key(&key) {
            return Ok(&self.entries[&key].entry);
        }
        let plan = build().map_err(MemoError::Declined)?;
        if plan.stamps() != key.evidence() {
            return Err(MemoError::EvidenceMismatch);
        }
        let admitted = admit(admission, budget).map_err(MemoError::Unadmitted)?;
        self.install_keyed(key, plan, certificate, admitted, registry).map_err(MemoError::Stale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abstraction::{FactSet, Proofs};
    use crate::binding::{Dep, Generation, Space};
    use crate::depth_state::Full;
    use crate::lifecycle::{abstraction_plan, publish, specialize};
    use crate::projection::Facts;
    use crate::region::Program;
    use crate::snapshot::Snapshot;
    use crate::spec::Staged;
    use crate::testing::{Relabel, leaf, observed, profitable, program};
    use crate::dependencies::Dependencies;

    const A: Dep = Dep::owner(Space::from_raw(9), 1);
    const B: Dep = Dep::owner(Space::from_raw(9), 2);

    fn no_build<D: DepthLevel, R>() -> Result<Plan<D, R>, Decline<()>> {
        unreachable!("a memo hit must not specialize again")
    }

    /// The stamps of a snapshot on `dep` at `generation`, as the key of `leaf(op)` under it.
    fn key_on(op: u16, dep: Dep, generation: Generation) -> (Key, Snapshot) {
        let snapshot = observed(dep, generation);
        (Key::new(leaf(op), snapshot.stamps()), snapshot)
    }

    #[test]
    fn stamps_are_a_set_across_keys_snapshots_and_plans() {
        let a = observed(A, Generation::INITIAL);
        let b = observed(B, Generation::INITIAL);
        let snapshot = Snapshot::new(
            vec![],
            vec![b.stable()[0], a.stable()[0]],
            vec![],
            vec![a.proofs()[0].share(), b.proofs()[0].share()],
        );
        let first = a.proofs()[0].stamp();
        let second = b.proofs()[0].stamp();
        assert_eq!(Key::single(leaf(1), first), Key::new(leaf(1), vec![first, first]));
        let key = Key::new(leaf(1), vec![second, first, second]);
        assert_eq!(key.evidence(), &[first, second]);
        let plan = abstraction_plan::<Full, _>(&Proofs, &snapshot);
        assert_eq!(plan.stamps(), key.evidence());
        let newer = Stamp { generation: Generation(2), ..first };
        assert_eq!(Stamp::canonical(vec![newer, first, newer]), [first, newer]);
    }

    #[test]
    fn a_memo_hit_returns_the_entry_without_specializing() {
        let (key, snapshot) = key_on(1, A, Generation::INITIAL);
        let code = program(leaf(1));
        let mut registry = Dependencies::new();
        let mut memo = Memo::<Key, Full, Program>::new();
        let build = move || specialize(Staged::new(&code, snapshot), &mut Relabel);
        let first = memo
            .get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key.clone(), Certificate::exact(), build)
            .expect("installs")
            .frame();
        let hit = memo
            .get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key, Certificate::exact(), no_build)
            .expect("a hit");
        assert_eq!(hit.frame(), first);
    }

    #[test]
    fn a_stale_plan_is_refused_and_nothing_is_memoized() {
        let (key, snapshot) = key_on(1, A, Generation::INITIAL);
        let code = program(leaf(1));
        let mut registry = Dependencies::new();
        lifecycle::invalidate(Change { dependency: A }, &mut registry);
        let mut memo = Memo::<Key, Full, Program>::new();
        let build = move || specialize(Staged::new(&code, snapshot), &mut Relabel);
        let refused = memo.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key.clone(), Certificate::exact(), build);
        assert!(matches!(refused, Err(MemoError::Stale(_))));
        let declined = memo.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key, Certificate::exact(), || Err(Decline::<()>::NothingToSpecialize));
        assert_eq!(declined.err(), Some(MemoError::Declined(Decline::NothingToSpecialize)));
    }

    #[test]
    fn a_plan_must_rest_on_the_evidence_its_key_names() {
        let (_, snapshot) = key_on(1, A, Generation::INITIAL);
        let mut registry = Dependencies::new();
        let mut memo = Memo::<Key, Full, Program>::new();
        let wrong = Key::new(
            leaf(1),
            vec![Stamp {
                dependency: B,
                generation: Generation::INITIAL,
            }],
        );
        let code = program(leaf(1));
        let build = move || specialize(Staged::new(&code, snapshot), &mut Relabel);
        let refused = memo.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), wrong, Certificate::exact(), build);
        assert_eq!(refused.err(), Some(MemoError::EvidenceMismatch));
    }

    fn seed_chain(
        registry: &mut Dependencies,
        facts: &mut Memo<Key, Full, FactSet>,
        ir: &mut Memo<Key, Full, Program>,
        key: Key,
        snapshot: Snapshot,
    ) {
        let admission = profitable();
        let mut budget = CodeBudget(1 << 16);
        let abstract_facts = || Ok::<_, Decline<()>>(abstraction_plan(&Proofs, &snapshot));
        facts.get_or_specialize(registry, &admission, &mut budget, key.clone(), Certificate::exact(), abstract_facts).expect("facts");
        let code = program(key.combinator().clone());
        let project = move || specialize(Staged::new(&code, snapshot), &mut Relabel);
        ir.get_or_specialize(registry, &admission, &mut budget, key.clone(), Certificate::exact(), project).expect("ir");
    }

    fn assert_hit<R>(memo: &mut Memo<Key, Full, R>, registry: &mut Dependencies, key: Key) {
        let hit = memo.get_or_specialize(registry, &profitable(), &mut CodeBudget(0), key, Certificate::exact(), no_build);
        assert!(hit.is_ok(), "a surviving entry runs no build and needs no budget");
    }

    #[test]
    fn retire_evicts_exactly_the_dependents_across_the_chain() {
        let mut registry = Dependencies::new();
        let mut facts = Memo::new();
        let mut ir = Memo::new();
        let a = key_on(1, A, Generation::INITIAL).0;
        let b = key_on(2, B, Generation::INITIAL).0;
        seed_chain(&mut registry, &mut facts, &mut ir, a.clone(), observed(A, Generation::INITIAL));
        seed_chain(&mut registry, &mut facts, &mut ir, b.clone(), observed(B, Generation::INITIAL));
        let (affected, _) = ir.retire(&mut registry, &Change { dependency: A });
        assert_eq!(affected.frames.len(), 2, "both A frames");
        facts.follow(&affected);
        assert_eq!(registry.generation(A), Generation(2), "one change bumps once");
        assert_hit(&mut facts, &mut registry, b.clone());
        assert_hit(&mut ir, &mut registry, b);
        let code = program(leaf(1));
        let snapshot = observed(A, Generation::INITIAL);
        let rebuild = move || specialize(Staged::new(&code, snapshot), &mut Relabel);
        let stale = ir.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), a, Certificate::exact(), rebuild);
        assert!(matches!(stale, Err(MemoError::Stale(_))));
    }

    #[test]
    fn a_renewed_generation_installs_after_eviction() {
        let mut registry = Dependencies::new();
        let mut facts = Memo::<Key, Full, FactSet>::new();
        let (key, snapshot) = key_on(1, A, Generation::INITIAL);
        facts
            .get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), key, Certificate::exact(), || {
                Ok::<_, Decline<()>>(abstraction_plan(&Proofs, &snapshot))
            })
            .expect("installs");
        facts.retire(&mut registry, &Change { dependency: A });
        let renewed = observed(A, Generation(2));
        let fresh = Key::new(leaf(1), renewed.stamps());
        let entry = facts.get_or_specialize::<()>(&mut registry, &profitable(), &mut CodeBudget(1 << 16), fresh, Certificate::exact(), || {
            Ok(abstraction_plan(&Proofs, &renewed))
        });
        assert!(
            entry
                .expect("the new generation installs")
                .residual()
                .holds(crate::snapshot::ProvenFact::Site(crate::specialization::SiteFact::Target(4)))
        );
    }

    #[test]
    fn a_reused_frame_evicts_its_old_key_after_an_external_change() {
        let mut registry = Dependencies::new();
        let mut memo = Memo::<u16, Full, u32>::new();
        let first = Stamp::at(A, &registry);
        let old = publish(10, Certificate::exact(), &[first], &mut registry).expect("on A");
        let frame = old.frame();
        memo.insert(1, old);
        lifecycle::invalidate(Change { dependency: A }, &mut registry);
        let next = Stamp::at(B, &registry);
        let new = publish(20, Certificate::exact(), &[next], &mut registry).expect("on B");
        assert_eq!(new.frame(), frame);
        memo.insert(2, new);
        assert!(memo.remove(&1).is_none());
        assert_eq!(memo.residual_of(frame), Some(&20));
        assert_eq!(memo.retire(&mut registry, &Change { dependency: B }).1, [(2, 20)]);
    }

    #[test]
    fn retirement_hands_back_the_evicted_residuals_by_the_registry_index() {
        let mut registry = Dependencies::new();
        let mut memo = Memo::<u16, Full, u32>::new();
        let on_a = Stamp { dependency: A, generation: Generation::INITIAL };
        let on_b = Stamp { dependency: B, generation: Generation::INITIAL };
        memo.insert(1, publish(10, Certificate::exact(), &[on_a], &mut registry).expect("on A"));
        let kept = publish(20, Certificate::exact(), &[on_b], &mut registry).expect("on B");
        let kept_frame = kept.frame();
        memo.insert(2, kept);
        memo.insert(3, publish(30, Certificate::exact(), &[on_a, on_b], &mut registry).expect("on A and B"));
        assert_eq!(memo.residual_of(kept_frame), Some(&20));

        let (affected, mut evicted) = memo.retire(&mut registry, &Change { dependency: A });
        evicted.sort_unstable();
        assert_eq!(affected.frames.len(), 2);
        assert_eq!(evicted, vec![(1, 10), (3, 30)], "the keys and residuals of the frames resting on A");
        assert!(!memo.contains(&1) && !memo.contains(&3));
        assert!(memo.contains(&2), "B's entry stays");
        assert_eq!(memo.residual_of(kept_frame), Some(&20));
        assert_eq!(memo.drop_frame(kept_frame), Some((2, 20)));
        assert!(!memo.contains(&2) && memo.residual_of(kept_frame).is_none());
    }

    #[test]
    fn the_jones_census_sums_the_live_exiting_entries() {
        use crate::residual::{Either, ExitClass, Exiting, Residual, ResidualExit};
        let exiting = |exits: Vec<ResidualExit>| match Residual::classify(7u32, exits) {
            Either::Right(residual) => residual,
            Either::Left(_) => panic!("a residual with exits classified as exact"),
        };
        let mut registry = Dependencies::new();
        let mut memo = Memo::<u16, Full, Residual<Exiting, u32>>::new();
        let on_a = Stamp { dependency: A, generation: Generation::INITIAL };
        let on_b = Stamp { dependency: B, generation: Generation::INITIAL };
        let two = exiting(vec![ResidualExit::new(ExitClass::Guard); 2]);
        memo.insert(1, lifecycle::publish_classified(two, &[on_a], &mut registry).expect("on A"));
        let one = exiting(vec![ResidualExit::new(ExitClass::Miss)]);
        memo.insert(2, lifecycle::publish_classified(one, &[on_b], &mut registry).expect("on B"));
        assert_eq!(memo.jones_count(), 3);
        memo.retire(&mut registry, &Change { dependency: A });
        assert_eq!(memo.jones_count(), 1, "the evicted entry's exits leave the census");
    }
}
