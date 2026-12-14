use super::*;
use crate::Cost;
use crate::admission::{Admission, CodeBudget, admit};
use crate::binding::Edge;
use crate::region::FunctionId;
use crate::specialization::{Observed, SiteFact, Specialization};

const AT: Instr = Instr {
    function: FunctionId(3),
    pc: 17,
};

fn admitted() -> Admitted {
    let plan = Admission {
        remaining: 1_000,
        saving: Cost::ir(100),
        compile: Cost::ir(1_000),
        publish: Cost::ir(100),
        entry: Cost::ir(1),
        exit: Cost::ir(1),
        invalidation: Cost::ir(100),
        code: 64,
    };
    admit(&plan, &mut CodeBudget(1 << 16)).expect("profitable")
}

fn shape(registry: &Registry, subject: Subject, id: u32) -> Specialization {
    Edge::scope(|edge| {
        registry
            .observe(edge, AT, subject, SiteFact::Shape(id), &Observed::Shape(id))
            .expect("holds")
    })
}

#[test]
fn an_edge_issues_evidence_only_for_a_fact_that_holds() {
    let mut registry = Registry::new();
    let subject = registry.subject();
    let refused = Edge::scope(|edge| {
        registry.observe(edge, AT, subject, SiteFact::Shape(1), &Observed::Shape(2))
    });
    assert!(refused.is_none());
    let range = SiteFact::Range { low: 0, high: 9 };
    let seen = Edge::scope(|edge| registry.observe(edge, AT, subject, range, &Observed::Int(4)));
    assert_eq!(seen.map(|s| s.fact()), Some(range));
}

#[test]
fn invalidation_during_compile_discards_the_plan_at_install() {
    let mut registry = Registry::new();
    let subject = registry.subject();
    let fact = shape(&registry, subject, 7);
    let plan = Plan::new("residual", vec![fact.evidence()], AT);
    assert!(registry.invalidate(subject).is_empty());
    assert_eq!(
        registry.install(plan, admitted()).err(),
        Some(Stale(fact.evidence()))
    );
}

#[test]
fn invalidation_moves_each_live_entry_to_its_resume_point_once() {
    let mut registry = Registry::new();
    let (layout, target) = (registry.subject(), registry.subject());
    let a = shape(&registry, layout, 1).evidence();
    let b = shape(&registry, target, 2).evidence();
    let entry = registry
        .install(Plan::new((), vec![a, b], AT), admitted())
        .expect("current")
        .id;
    assert_eq!(
        registry.invalidate(layout),
        vec![Affected { entry, resume: AT }]
    );
    assert!(!registry.live(entry));
    assert!(registry.invalidate(target).is_empty());
}

#[test]
fn reentrant_mutation_between_two_installs_retires_the_first_and_refuses_the_second() {
    let mut registry = Registry::new();
    let subject = registry.subject();
    let fact = shape(&registry, subject, 5).evidence();
    let first = registry
        .install(Plan::new(1, vec![fact], AT), admitted())
        .expect("current")
        .id;
    let second = Plan::new(2, vec![fact], AT);
    let affected = registry.invalidate(subject);
    assert_eq!(affected.len(), 1);
    assert_eq!(affected[0].entry, first);
    assert!(registry.install(second, admitted()).is_err());
}

#[test]
fn a_compile_that_unwinds_leaves_the_registry_unchanged() {
    let mut registry = Registry::new();
    let subject = registry.subject();
    let fact = shape(&registry, subject, 9).evidence();
    let unwound = std::panic::catch_unwind(|| -> Plan<()> { panic!("compile threw") });
    assert!(unwound.is_err());
    assert!(registry.current(fact));
    assert!(registry.invalidate(subject).is_empty());
}

#[test]
fn restore_after_invalidation_takes_fresh_evidence() {
    let mut registry = Registry::new();
    let subject = registry.subject();
    let old = shape(&registry, subject, 3).evidence();
    registry.invalidate(subject);
    let fresh = shape(&registry, subject, 3).evidence();
    assert_ne!(old, fresh);
    assert!(!registry.current(old));
    let entry = registry
        .install(Plan::new((), vec![fresh], AT), admitted())
        .expect("fresh")
        .id;
    assert!(registry.live(entry));
    assert_eq!(registry.evidence_of(entry), &[fresh]);
}
