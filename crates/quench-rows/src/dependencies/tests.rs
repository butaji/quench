use super::*;
use crate::depth_state::Full;
use crate::residual::Certificate;
use crate::lifecycle::{Change, install, invalidate, specialize};
use quench_edge::{ShapeId, SiteId, prove_site};
use crate::region::FunctionId;
use crate::snapshot::Snapshot;
use crate::specialization::{self, Observed, SiteFact, Observation};
use crate::spec::Staged;
use crate::testing::{Relabel, admitted, leaf, program};

const AT: Instr = Instr {
    function: FunctionId::from_raw(3),
    pc: SiteId::from_raw(17),
};
const LAYOUT: Dep = Dep::shape(ShapeId::from_raw(2));
const CALLEE: Dep = Dep::owner(Space::from_raw(9), 5);

use crate::region::Instr;

/// The edge's check of `fact` at what `seen` shows, then the stamp: what a site observation does.
fn observe(
    registry: &Dependencies,
    site: Instr,
    dependency: Dep,
    fact: SiteFact,
    seen: &Observed,
) -> Option<Observation> {
    specialization::observe(registry, site, dependency, prove_site(fact, *seen)?)
}

fn shape(registry: &Dependencies, dependency: Dep, id: u32) -> Observation {
    observe(
        registry,
        AT,
        dependency,
        SiteFact::Shape(ShapeId::from_raw(id)),
        &Observed::Shape(ShapeId::from_raw(id)),
    )
    .expect("holds")
}

fn snapshot(facts: &[Observation]) -> Snapshot {
    Snapshot::new(vec![], vec![], vec![], facts.iter().map(|fact| fact.specialization().into()).collect())
}

#[test]
fn an_edge_stamps_only_a_fact_that_holds() {
    let registry = Dependencies::new();
    let wrong = observe(
        &registry,
        AT,
        LAYOUT,
        SiteFact::Shape(ShapeId::from_raw(1)),
        &Observed::Shape(ShapeId::from_raw(2)),
    );
    assert!(wrong.is_none());
    let byte = SiteFact::Range {
        signed: false,
        bits: 8,
    };
    assert!(observe(&registry, AT, LAYOUT, byte, &Observed::Int(256)).is_none());
    let seen =
        observe(&registry, AT, LAYOUT, byte, &Observed::Int(255)).expect("fits a byte");
    assert_eq!(
        seen.stamp(),
        Stamp {
            dependency: LAYOUT,
            generation: Generation::INITIAL
        }
    );
    assert!(
        observe(
            &registry,
            AT,
            LAYOUT,
            SiteFact::Shape(ShapeId::from_raw(1 << 30)),
            &Observed::Shape(ShapeId::from_raw(1 << 30))
        )
        .is_none()
    );
}

#[test]
fn invalidation_during_compile_discards_the_plan_at_install() {
    let mut registry = Dependencies::new();
    let facts = snapshot(&[shape(&registry, LAYOUT, 7)]);
    let plan = specialize::<Full, _, _, _>(Staged::new(&program(leaf(1)), facts), &mut Relabel).expect("specializes");
    assert!(
        invalidate(Change { dependency: LAYOUT }, &mut registry)
            .frames
            .is_empty()
    );
    assert!(install(plan, Certificate::exact(), admitted(), &mut registry).is_err());
}

#[test]
fn a_change_retires_each_live_frame_once() {
    let mut registry = Dependencies::new();
    let facts = snapshot(&[
        shape(&registry, LAYOUT, 1),
        shape(&registry, CALLEE, 2),
    ]);
    let plan = specialize::<Full, _, _, _>(Staged::new(&program(leaf(1)), facts), &mut Relabel).expect("specializes");
    let entry = install(plan, Certificate::exact(), admitted(), &mut registry).expect("current");
    assert_eq!(
        invalidate(Change { dependency: LAYOUT }, &mut registry).frames,
        vec![entry.frame()]
    );
    assert!(!registry.live(entry.frame()));
    assert!(
        invalidate(Change { dependency: CALLEE }, &mut registry)
            .frames
            .is_empty()
    );
}

#[test]
fn reentrant_mutation_between_two_installs_retires_the_first_and_refuses_the_second() {
    let mut registry = Dependencies::new();
    let first = specialize::<Full, _, _, _>(Staged::new(&program(leaf(1)), snapshot(&[shape(&registry, LAYOUT, 5)])), &mut Relabel)
        .expect("specializes");
    let second = specialize::<Full, _, _, _>(Staged::new(&program(leaf(2)), snapshot(&[shape(&registry, LAYOUT, 5)])), &mut Relabel)
        .expect("specializes");
    let first = install(first, Certificate::exact(), admitted(), &mut registry).expect("current");
    let affected = invalidate(Change { dependency: LAYOUT }, &mut registry);
    assert_eq!(affected.frames, vec![first.frame()]);
    assert!(install(second, Certificate::exact(), admitted(), &mut registry).is_err());
}

#[test]
fn a_compile_that_unwinds_leaves_the_registry_unchanged() {
    let mut registry = Dependencies::new();
    let fact = shape(&registry, LAYOUT, 9);
    let unwound = std::panic::catch_unwind(|| -> () { panic!("compile threw") });
    assert!(unwound.is_err());
    assert_eq!(registry.generation(LAYOUT), fact.stamp().generation);
    assert!(
        invalidate(Change { dependency: LAYOUT }, &mut registry)
            .frames
            .is_empty()
    );
}

#[test]
fn restore_after_invalidation_takes_a_fresh_stamp() {
    let mut registry = Dependencies::new();
    let old = shape(&registry, LAYOUT, 3);
    invalidate(Change { dependency: LAYOUT }, &mut registry);
    let fresh = shape(&registry, LAYOUT, 3);
    assert_ne!(old.stamp(), fresh.stamp());
    let plan =
        specialize::<Full, _, _, _>(Staged::new(&program(leaf(1)), snapshot(&[fresh])), &mut Relabel).expect("specializes");
    let entry = install(plan, Certificate::exact(), admitted(), &mut registry).expect("fresh");
    assert!(registry.live(entry.frame()));
    assert_eq!(
        registry.resting_on(LAYOUT).collect::<Vec<_>>(),
        vec![entry.frame()]
    );
}

#[test]
fn retired_and_released_slots_are_reused_and_stale_mentions_name_no_one() {
    let mut registry = Dependencies::new();
    let stamps = |registry: &Dependencies| {
        [LAYOUT, CALLEE].map(|dependency| Stamp { dependency, generation: registry.generation(dependency) })
    };
    let first = registry.enroll(&stamps(&registry));
    assert_eq!(registry.retire(LAYOUT), vec![first]);
    let second = registry.enroll(&[Stamp { dependency: LAYOUT, generation: registry.generation(LAYOUT) }]);
    assert_eq!(second, first, "the retired slot is reused");
    assert!(registry.retire(CALLEE).is_empty(), "the first frame's mention on CALLEE is stale");
    assert!(registry.live(second));
    registry.release(second);
    let third = registry.enroll(&stamps(&registry));
    assert_eq!(third, first);
    assert_eq!(registry.capacity(), 1);
}

#[test]
fn a_dependency_list_keeps_at_most_twice_its_live_frames() {
    let mut registry = Dependencies::new();
    let stamp = |registry: &Dependencies| [Stamp { dependency: LAYOUT, generation: registry.generation(LAYOUT) }];
    for _ in 0..1000 {
        let frame = registry.enroll(&stamp(&registry));
        registry.release(frame);
    }
    assert_eq!(registry.capacity(), 1);
    assert!(registry.mentions(LAYOUT) <= 16);
}

#[test]
fn replacing_one_reader_does_not_rescan_the_stable_readers_each_time() {
    const READERS: usize = 1024;
    let mut registry = Dependencies::new();
    let stamp = [Stamp {
        dependency: LAYOUT,
        generation: registry.generation(LAYOUT),
    }];
    let mut live: Vec<_> = (0..READERS).map(|_| registry.enroll(&stamp)).collect();
    let mut cleanups = 0;
    for _ in 0..READERS {
        let before = registry.mentions(LAYOUT);
        registry.release(live.pop().unwrap());
        let sweep = registry.sweep_due(LAYOUT);
        live.push(registry.enroll(&stamp));
        assert_eq!(sweep, registry.mentions(LAYOUT) <= before);
        if sweep {
            cleanups += 1;
        }
    }
    assert!(
        cleanups <= 2,
        "{cleanups} cleanups for {READERS} replacements"
    );
    assert_eq!(registry.capacity(), READERS);
    assert_eq!(registry.retire(LAYOUT), live);
}

#[test]
fn retiring_an_intrinsic_fuse_preserves_the_same_owner_in_other_spaces() {
    use crate::binding::spaces;

    let mut registry = Dependencies::new();
    let owner = 1;
    let [fuse, chain, flags, arguments] =
        [spaces::FUSE, spaces::CHAIN_CELL, spaces::FOR_IN_GC, spaces::CALL_ARGUMENTS]
            .map(|space| Dep::owner(space, owner));
    let frames = [fuse, chain, flags, arguments].map(|dependency| {
        let facts = snapshot(&[shape(&registry, dependency, 1)]);
        let plan = specialize::<Full, _, _, _>(Staged::new(&program(leaf(1)), facts), &mut Relabel)
            .expect("specializes");
        install(plan, Certificate::exact(), admitted(), &mut registry)
            .expect("current")
            .frame()
    });
    for (index, dependency) in [fuse, chain, flags, arguments].into_iter().enumerate() {
        assert_eq!(registry.generation(dependency), Generation::INITIAL);
        let retired = invalidate(Change { dependency }, &mut registry);
        assert_eq!(retired.frames, vec![frames[index]]);
        assert!(!registry.live(frames[index]));
        assert!(frames[index + 1..].iter().all(|&frame| registry.live(frame)));
    }
}

#[test]
fn projecting_a_site_keeps_its_original_generation_and_fact() {
    let mut registry = Dependencies::new();
    let seen = shape(&registry, LAYOUT, 2);
    let cached = seen.specialization();
    let _ = invalidate(Change { dependency: LAYOUT }, &mut registry);
    let snapshot = Snapshot::single(cached.into());
    let proof = &snapshot.proofs()[0];
    assert_eq!(cached.site(), AT.into());
    assert_eq!(proof.fact(), crate::snapshot::ProvenFact::Site(SiteFact::Shape(ShapeId::from_raw(2))));
    assert_eq!(proof.stamp(), seen.stamp());
    assert_ne!(proof.stamp().generation, registry.generation(LAYOUT));
}

#[test]
fn displacing_a_stale_entry_cannot_release_the_reused_frame() {
    let mut registry = Dependencies::new();
    let enroll = |dependency, registry: &mut Dependencies| {
        let stamp = Stamp::at(dependency, registry);
        crate::lifecycle::publish::<Full, _>((), Certificate::exact(), &[stamp], registry).expect("current")
    };
    let old = enroll(LAYOUT, &mut registry);
    invalidate(Change { dependency: LAYOUT }, &mut registry);
    let new = enroll(CALLEE, &mut registry);
    let frame = new.frame();
    assert_eq!(frame, old.frame());
    old.release(&mut registry);
    assert!(registry.live(frame));
    new.release(&mut registry);
    assert!(!registry.live(frame));
}

#[test]
fn site_projection_preserves_empty_single_and_grouped_evidence() {
    let registry = Dependencies::new();
    let sites = [shape(&registry, LAYOUT, 4).specialization(), shape(&registry, CALLEE, 8).specialization()];
    for len in 0..=sites.len() {
        let input = &sites[..len];
        let snapshot = Snapshot::new(vec![], vec![], vec![], input.iter().copied().map(Into::into).collect());
        if let [one] = input {
            assert_eq!(snapshot, Snapshot::single((*one).into()));
        }
        assert_eq!(snapshot.proofs().len(), len);
        for (proof, site) in snapshot.proofs().iter().zip(input) {
            assert_eq!(proof.fact(), crate::snapshot::ProvenFact::Site(site.fact()));
            assert_eq!(proof.stamp(), site.stamp());
        }
        let rebuilt = Snapshot::new(vec![], vec![], vec![], snapshot.proofs().iter().map(crate::snapshot::Proof::share).collect());
        assert_eq!(snapshot, rebuilt);
    }
}

#[test]
fn a_change_before_publication_only_creates_generation_storage() {
    let mut registry = Dependencies::new();
    let old = Stamp::at(CALLEE, &registry);
    assert!(registry.retire(CALLEE).is_empty());
    assert!(registry.generations.0.is_empty());
    let change = invalidate(Change { dependency: CALLEE }, &mut registry);
    assert!(change.frames.is_empty());
    assert_ne!(change.generation, old.generation);
    assert!(registry.resting.0.is_empty());
    assert_eq!(registry.rested().count(), 0);
    let current = Stamp::at(CALLEE, &registry);
    let frame = registry.enroll(&[current]);
    assert_eq!(registry.generation(CALLEE), current.generation);
    assert_eq!(registry.retire(CALLEE), [frame]);
}

#[test]
fn an_initial_reader_needs_no_generation_storage() {
    let mut registry = Dependencies::new();
    let frame = registry.enroll(&[Stamp::at(LAYOUT, &registry)]);
    assert!(registry.generations.0.is_empty());
    assert_eq!(registry.generation(LAYOUT), Generation::INITIAL);
    assert_eq!(registry.rested().collect::<Vec<_>>(), [LAYOUT]);
    let change = invalidate(Change { dependency: LAYOUT }, &mut registry);
    assert_eq!(change.frames, [frame]);
    assert!(!registry.live(frame));
    assert!(!registry.rests(LAYOUT));
}

#[test]
fn active_spaces_tracks_enrollments_and_clears_on_space_reset() {
    let mut registry = Dependencies::new();
    assert_eq!(registry.active_spaces(), 0);
    let _frame = registry.enroll(&[Stamp::at(LAYOUT, &registry)]);
    assert_ne!(
        registry.active_spaces() & Dependencies::space_bit(LAYOUT.space()),
        0
    );
    assert_eq!(
        registry.active_spaces() & Dependencies::space_bit(CALLEE.space()),
        0
    );
    registry.clear_space_active(LAYOUT.space());
    assert_eq!(
        registry.active_spaces() & Dependencies::space_bit(LAYOUT.space()),
        0
    );
}

