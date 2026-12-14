//! The memo: the one code cache. A key is what was specialized (`Combinator`) and what it rested on (`Stamp`s). An
//! entry is only ever made by `lifecycle::install`, so a memoized residual is live and generation-checked. Retirement
//! is eviction: `retire` bumps the dependency and evicts every entry whose stamps include it, found through one index
//! built at insert. Nothing keeps history: an evicted entry is gone.
//!
//! The incremental chain is three instances of this one type: `Memo<FactSet>` (abstract), `Memo<Program>` (specialize
//! on the interpreter), and a code memo whose build specializes on the emitting tier.

use std::collections::{HashMap, HashSet};

use crate::admission::{Admission, CodeBudget, Declined, admit};
use crate::binding::{Dep, Stamp};
use crate::combinator::Combinator;
use crate::lifecycle::{self, AffectedFrames, Change, Decline, Entry, Live, Pending, Plan, Stale};
use crate::registry::Registry;

/// What a memoized residual is keyed by: the combinator and the stamps it was specialized under. Stamps are kept
/// sorted and unique, so key equality is set equality.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    combinator: Combinator,
    evidence: Vec<Stamp>,
}

/// Sorted and unique: the form in which two stamp sets are equal exactly when they hold the same stamps.
fn normalized(mut evidence: Vec<Stamp>) -> Vec<Stamp> {
    evidence.sort_unstable();
    evidence.dedup();
    evidence
}

impl Key {
    pub fn new(combinator: Combinator, evidence: Vec<Stamp>) -> Self {
        Self {
            combinator,
            evidence: normalized(evidence),
        }
    }
    pub fn combinator(&self) -> &Combinator {
        &self.combinator
    }
    pub fn evidence(&self) -> &[Stamp] {
        &self.evidence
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

/// The memo of residuals of type `R`: live entries by key, and the dependency index that retirement walks.
pub struct Memo<R> {
    entries: HashMap<Key, Entry<Live, R>>,
    dependents: HashMap<Dep, HashSet<Key>>,
}

impl<R> Default for Memo<R> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            dependents: HashMap::new(),
        }
    }
}

impl<R> Memo<R> {
    pub fn new() -> Self {
        Self::default()
    }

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
        if self.entries.contains_key(&key) {
            return Ok(&self.entries[&key]);
        }
        let plan = build().map_err(MemoError::Declined)?;
        if normalized(plan.stamps().to_vec()) != key.evidence {
            return Err(MemoError::EvidenceMismatch);
        }
        let admitted = admit(admission, budget).map_err(MemoError::Unadmitted)?;
        let entry = lifecycle::install(plan, admitted, registry).map_err(MemoError::Stale)?;
        Ok(self.insert(key, entry))
    }

    /// Bumps `change`'s dependency once and evicts every entry that recorded it. The other entries stay.
    pub fn retire(&mut self, registry: &mut impl Registry, change: &Change) -> AffectedFrames {
        let affected = lifecycle::invalidate(*change, registry);
        self.follow(&affected);
        affected
    }

    /// Evicts what `affected` retired, for a memo that did not perform the bump (the other memos of one registry).
    pub fn follow(&mut self, affected: &AffectedFrames) {
        for key in self
            .dependents
            .remove(&affected.dependency)
            .unwrap_or_default()
        {
            self.evict(&key);
        }
    }

    /// Only `get_or_specialize` makes an entry live here: `entry` came from `lifecycle::install`.
    fn insert(&mut self, key: Key, entry: Entry<Live, R>) -> &Entry<Live, R> {
        for stamp in entry.stamps() {
            self.dependents
                .entry(stamp.dependency)
                .or_default()
                .insert(key.clone());
        }
        self.entries.entry(key).or_insert(entry)
    }

    fn evict(&mut self, key: &Key) {
        let Some(entry) = self.entries.remove(key) else {
            return;
        };
        for stamp in entry.stamps() {
            if let Some(keys) = self.dependents.get_mut(&stamp.dependency) {
                keys.remove(key);
                if keys.is_empty() {
                    self.dependents.remove(&stamp.dependency);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abstraction::{FactSet, Proofs};
    use crate::binding::{Edge, Generation, Space};
    use crate::lifecycle::{abstraction_plan, specialize};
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
    fn a_memo_hit_returns_the_entry_without_specializing() {
        Edge::scope(|edge| {
            let (key, snapshot) = key_on(1, A, Generation::INITIAL, edge);
            let mut registry = Dependencies::new();
            let mut memo = Memo::<Program>::new();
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
            let mut memo = Memo::<Program>::new();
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
            let mut memo = Memo::<Program>::new();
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
            let mut facts = Memo::<FactSet>::new();
            let mut ir = Memo::<Program>::new();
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

            let affected = ir.retire(&mut registry, &Change { dependency: A });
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
            let mut facts = Memo::<FactSet>::new();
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
}
