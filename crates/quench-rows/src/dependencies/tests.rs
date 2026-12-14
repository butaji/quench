use super::*;
use crate::binding::Edge;
use crate::lifecycle::{Change, install, invalidate, specialize};
use crate::region::FunctionId;
use crate::snapshot::Snapshot;
use crate::specialization::{Observed, SiteFact, Specialization, observe};
use crate::testing::{Relabel, admitted, leaf, program};

const AT: Instr = Instr {
    function: FunctionId(3),
    pc: 17,
};
const LAYOUT: Dep = Dep::new(2);
const CALLEE: Dep = Dep::new(5);

use crate::region::Instr;

fn shape(edge: &Edge<'_>, registry: &Dependencies, dependency: Dep, id: u32) -> Specialization {
    observe(
        edge,
        registry,
        AT,
        dependency,
        SiteFact::Shape(id),
        &Observed::Shape(id),
    )
    .expect("holds")
}

fn snapshot(facts: &[Specialization]) -> Snapshot {
    Snapshot::new(
        Vec::new(),
        Vec::new(),
        Vec::new(),
        facts.iter().map(Specialization::proof).collect(),
    )
}

#[test]
fn an_edge_stamps_only_a_fact_that_holds() {
    let registry = Dependencies::new();
    Edge::scope(|edge| {
        let wrong = observe(
            edge,
            &registry,
            AT,
            LAYOUT,
            SiteFact::Shape(1),
            &Observed::Shape(2),
        );
        assert!(wrong.is_none());
        let byte = SiteFact::Range {
            signed: false,
            bits: 8,
        };
        assert!(observe(edge, &registry, AT, LAYOUT, byte, &Observed::Int(256)).is_none());
        let seen =
            observe(edge, &registry, AT, LAYOUT, byte, &Observed::Int(255)).expect("fits a byte");
        assert_eq!(
            seen.stamp(),
            Stamp {
                dependency: LAYOUT,
                generation: Generation::INITIAL
            }
        );
        assert!(
            observe(
                edge,
                &registry,
                AT,
                LAYOUT,
                SiteFact::Shape(1 << 30),
                &Observed::Shape(1 << 30)
            )
            .is_none()
        );
    });
}

#[test]
fn invalidation_during_compile_discards_the_plan_at_install() {
    let mut registry = Dependencies::new();
    Edge::scope(|edge| {
        let facts = snapshot(&[shape(edge, &registry, LAYOUT, 7)]);
        let plan = specialize(&program(leaf(1)), &facts, &mut Relabel).expect("specializes");
        assert!(
            invalidate(Change { dependency: LAYOUT }, &mut registry)
                .frames
                .is_empty()
        );
        assert!(install(plan, admitted(), &mut registry).is_err());
    });
}

#[test]
fn a_change_retires_each_live_frame_once() {
    let mut registry = Dependencies::new();
    Edge::scope(|edge| {
        let facts = snapshot(&[
            shape(edge, &registry, LAYOUT, 1),
            shape(edge, &registry, CALLEE, 2),
        ]);
        let plan = specialize(&program(leaf(1)), &facts, &mut Relabel).expect("specializes");
        let entry = install(plan, admitted(), &mut registry).expect("current");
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
    });
}

#[test]
fn reentrant_mutation_between_two_installs_retires_the_first_and_refuses_the_second() {
    let mut registry = Dependencies::new();
    Edge::scope(|edge| {
        let facts = snapshot(&[shape(edge, &registry, LAYOUT, 5)]);
        let first = specialize(&program(leaf(1)), &facts, &mut Relabel).expect("specializes");
        let second = specialize(&program(leaf(2)), &facts, &mut Relabel).expect("specializes");
        let first = install(first, admitted(), &mut registry).expect("current");
        let affected = invalidate(Change { dependency: LAYOUT }, &mut registry);
        assert_eq!(affected.frames, vec![first.frame()]);
        assert!(install(second, admitted(), &mut registry).is_err());
    });
}

#[test]
fn a_compile_that_unwinds_leaves_the_registry_unchanged() {
    let mut registry = Dependencies::new();
    Edge::scope(|edge| {
        let fact = shape(edge, &registry, LAYOUT, 9);
        let unwound = std::panic::catch_unwind(|| -> () { panic!("compile threw") });
        assert!(unwound.is_err());
        assert_eq!(registry.generation(LAYOUT), fact.stamp().generation);
        assert!(
            invalidate(Change { dependency: LAYOUT }, &mut registry)
                .frames
                .is_empty()
        );
    });
}

#[test]
fn restore_after_invalidation_takes_a_fresh_stamp() {
    let mut registry = Dependencies::new();
    Edge::scope(|edge| {
        let old = shape(edge, &registry, LAYOUT, 3);
        invalidate(Change { dependency: LAYOUT }, &mut registry);
        let fresh = shape(edge, &registry, LAYOUT, 3);
        assert_ne!(old.stamp(), fresh.stamp());
        let plan =
            specialize(&program(leaf(1)), &snapshot(&[fresh]), &mut Relabel).expect("specializes");
        let entry = install(plan, admitted(), &mut registry).expect("fresh");
        assert!(registry.live(entry.frame()));
        assert_eq!(
            registry.resting_on(LAYOUT).collect::<Vec<_>>(),
            vec![entry.frame()]
        );
    });
}
