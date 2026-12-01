//! Inductive and overflow facts tests: overflow proofs.

use super::*;

#[test]
fn a_counted_loops_induction_variable_and_sum_are_overflow_free() {
    let (free, steps) =
        overflow_proofs("function run(){let s=0;for(let i=0;i<100;i++){s=i+1;}return s;}");
    assert!(steps.len() >= 2, "the step and the sum");
    assert!(
        steps.iter().all(|pc| free.contains(pc)),
        "{free:?} of {steps:?}"
    );
}

#[test]
fn an_unbounded_counter_widens_to_a_fixpoint_and_keeps_its_overflow_exit() {
    let (free, steps) = overflow_proofs("function run(n){let i=0;while(n){i=i+1;}return i;}");
    assert!(!steps.is_empty());
    assert!(
        steps.iter().all(|pc| !free.contains(pc)),
        "{free:?} of {steps:?}"
    );
}

#[test]
fn a_counter_below_a_proved_int32_bound_never_overflows_and_one_below_a_number_may() {
    let (free, steps) =
        overflow_proofs("function run(n){n=n|0;let s=0;for(let i=0;i<n;i++){s=i;}return s;}");
    assert!(
        !steps.is_empty() && steps.iter().all(|pc| free.contains(pc)),
        "{free:?} of {steps:?}"
    );
    let (free, steps) =
        overflow_proofs("function run(n){let s=0;for(let i=0;i<n;i++){s=i;}return s;}");
    assert!(
        !steps.is_empty() && steps.iter().all(|pc| !free.contains(pc)),
        "{free:?} of {steps:?}"
    );
}

#[test]
fn an_entry_guarded_range_seeds_its_input_and_an_unguarded_int32_proves_nothing() {
    let source = "function run(k){const r=k-1;return r;}";
    let (free, steps) = overflow_proofs_entered(source, Type::INT32, &[(0, IntRange::entering(0))]);
    assert!(
        !steps.is_empty() && steps.iter().all(|pc| free.contains(pc)),
        "{free:?} of {steps:?}"
    );
    let (free, _) = overflow_proofs_entered(source, Type::INT32, &[]);
    assert!(free.is_empty(), "{free:?}");
}

#[test]
fn a_midpoint_of_a_bounded_sum_is_below_the_bound_and_at_most_the_length_the_bound_is() {
    use super::lengths::Relations;
    let (_, hi, _, _, array) = (0, 1 as Register, 2, 3, 4);
    let mut at_length = vec![None; 5];
    at_length[usize::from(hi)] = Some(array);
    let fresh = || {
        Relations::of_rows(
            at_length.clone(),
            vec![None; 5],
            vec![None; 5],
            at_length.clone(),
            vec![None; 5],
        )
    };
    midpoint_chain(&fresh);
    signed_sum_is_no_half_bound(&fresh);
}

/// The chain of a bounded sum's midpoint: below the bound and at most the bound's length.
fn midpoint_chain(fresh: &dyn Fn() -> super::lengths::Relations) {
    use quench_runtime::vm::operations::NumberRelation;
    let (lo, hi, sum, mid, array) = (0, 1, 2, 3, 4);
    let mut relations = fresh();
    relations.bound(
        NumberRelation::LessThan,
        [Operand::register(lo), Operand::register(hi)],
    );
    assert_eq!(relations.atmost[usize::from(hi)], Some(array));
    let non_negative = |_: Operand| Some(quench_runtime::typed_ir::IntRange::entering(0));
    relations.relate_sum_of(sum, lo, hi, &non_negative);
    assert_eq!(
        relations.twice[usize::from(sum)],
        Some(hi),
        "lo + hi is below twice hi"
    );
    relations.relate_shift_of(mid, sum);
    assert_eq!(
        relations.under[usize::from(mid)],
        Some(hi),
        "half of a sum below twice hi is below hi"
    );
    assert_eq!(
        relations.atmost[usize::from(mid)],
        Some(array),
        "and at most the length hi is at most"
    );
    relations.kill(hi);
    assert_eq!(
        relations.twice[usize::from(sum)],
        None,
        "a write of the bound retires the sum"
    );
}

/// A sum of a negative operand is no half of a bound, so it relates to no twice-bound.
fn signed_sum_is_no_half_bound(fresh: &dyn Fn() -> super::lengths::Relations) {
    use quench_runtime::vm::operations::NumberRelation;
    let (lo, hi, sum) = (0, 1, 2);
    let mut signed = fresh();
    signed.bound(
        NumberRelation::LessThan,
        [Operand::register(lo), Operand::register(hi)],
    );
    signed.relate_sum_of(sum, lo, hi, &|_| {
        Some(quench_runtime::typed_ir::IntRange::FULL)
    });
    assert_eq!(
        signed.twice[usize::from(sum)],
        None,
        "a sum of a negative operand is no half of a bound"
    );
}
