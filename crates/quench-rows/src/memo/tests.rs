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
    let mut registry = Dependencies::new();
    let mut memo = Memo::<Key, Full, Program>::new();
    let build = || specialize(Staged::new(&program(leaf(1)), snapshot), &mut Relabel);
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
    let mut registry = Dependencies::new();
    lifecycle::invalidate(Change { dependency: A }, &mut registry);
    let mut memo = Memo::<Key, Full, Program>::new();
    let build = || specialize(Staged::new(&program(leaf(1)), snapshot), &mut Relabel);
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
    let build = || specialize(Staged::new(&program(leaf(1)), snapshot), &mut Relabel);
    let refused = memo.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), wrong, Certificate::exact(), build);
    assert_eq!(refused.err(), Some(MemoError::EvidenceMismatch));
}

fn seed_chain(
    registry: &mut Dependencies,
    facts: &mut Memo<Key, Full, FactSet>,
    ir: &mut Memo<Key, Full, Program>,
    key: &Key,
    snapshot: Snapshot,
) {
    let admission = profitable();
    let mut budget = CodeBudget(1 << 16);
    let abstract_facts = || Ok::<_, Decline<()>>(abstraction_plan(&Proofs, &snapshot));
    facts.get_or_specialize(registry, &admission, &mut budget, key.clone(), Certificate::exact(), abstract_facts).expect("facts");
    let project = || specialize(Staged::new(&program(key.combinator().clone()), snapshot), &mut Relabel);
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
    let a = key_on(1, A, Generation::INITIAL);
    let b = key_on(2, B, Generation::INITIAL);
    for (key, snapshot) in [(&a.0, a.1), (&b.0, b.1)] {
        seed_chain(&mut registry, &mut facts, &mut ir, key, snapshot);
    }
    let (affected, _) = ir.retire(&mut registry, &Change { dependency: A });
    assert_eq!(affected.frames.len(), 2, "both A frames");
    facts.follow(&affected);
    assert_eq!(registry.generation(A), Generation(2), "one change bumps once");
    assert_hit(&mut facts, &mut registry, b.0.clone());
    assert_hit(&mut ir, &mut registry, b.0);
    let rebuild = || specialize(Staged::new(&program(leaf(1)), observed(A, Generation::INITIAL)), &mut Relabel);
    let stale = ir.get_or_specialize(&mut registry, &profitable(), &mut CodeBudget(1 << 16), a.0, Certificate::exact(), rebuild);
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
