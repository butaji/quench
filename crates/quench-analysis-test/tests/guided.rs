//! The product of the concrete stage and the abstract stage (`Guided`): a condition the abstract
//! half decides takes its own path on the inner stage, and the inner stage's arms run only where
//! the abstract half leaves them undecided.

use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::abstract_word::AbstractCond;
use quench_runtime::staged::guided::Guided;
use quench_runtime::staged::{Concrete, Stage};
use std::cell::{Cell, RefCell};

fn concrete() -> Concrete {
    Concrete::new(core::ptr::null())
}

#[test]
fn guard_the_abstract_half_proves_holds_never_calls_the_inner_guard() {
    let mut inner = concrete();
    let facts = RefCell::new(Abstract::default());
    // The inner condition is false, so the inner guard would refuse: the abstract half's proof
    // that it holds means the inner guard is never asked.
    let holds = Guided::run(&mut inner, &facts, |guided| {
        guided.guard((false, AbstractCond::True), ())
    });
    assert_eq!(holds, Some(()));
    let refused = Guided::run(&mut inner, &facts, |guided| {
        guided.guard((false, AbstractCond::Unknown), ())
    });
    assert_eq!(refused, None);
}

#[test]
fn choose_the_abstract_half_decides_runs_one_arm_only() {
    let mut inner = concrete();
    let facts = RefCell::new(Abstract::default());
    let then_runs = Cell::new(0_u32);
    let otherwise_runs = Cell::new(0_u32);
    let word = Guided::run(&mut inner, &facts, |guided| {
        guided.choose(
            (true, AbstractCond::False),
            |guided| {
                then_runs.set(then_runs.get() + 1);
                guided.constant(1)
            },
            |guided| {
                otherwise_runs.set(otherwise_runs.get() + 1);
                guided.constant(2)
            },
        )
    });
    assert_eq!(then_runs.get(), 0);
    assert_eq!(otherwise_runs.get(), 1);
    assert_eq!(word.0, 2);
}
