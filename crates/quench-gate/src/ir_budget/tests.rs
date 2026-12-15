use super::debt::{Debt, judge_debt};
use super::tier_faults::{Fault, TierFault, tier_counts, tier_fault, tier_fault_against};
use super::*;

fn set(entries: &[&str]) -> BTreeSet<String> {
    entries.iter().map(|entry| (*entry).to_owned()).collect()
}

fn run_of(counts: &[(&str, f64)]) -> Vec<Measured> {
    counts
        .iter()
        .map(|(name, count)| ((*name).to_owned(), *count, Vec::new(), 0.0))
        .collect()
}

#[test]
fn tiers_in_order_pass() {
    assert_eq!(
        tier_fault([10.0, 8.0, 5.0], Some(30.0)),
        TierFault::default()
    );
    // Equal counts are the same count, not an inversion.
    assert_eq!(
        tier_fault([10.0, 10.0, 10.0], Some(30.0)),
        TierFault::default()
    );
}

#[test]
fn a_higher_tier_costing_more_is_an_inversion() {
    let fault = tier_fault([10.0, 12.0, 5.0], None);
    assert!(fault.has(Fault::BJitOverNoJit) && !fault.has(Fault::DefaultOverBJit));
    assert_eq!(fault.labels(), vec!["b-jit>no-jit"]);
    let fault = tier_fault([10.0, 8.0, 9.0], None);
    assert!(fault.has(Fault::DefaultOverBJit) && !fault.has(Fault::BJitOverNoJit));
    assert_eq!(fault.labels(), vec!["default>b-jit"]);
}

#[test]
fn a_difference_within_tolerance_is_not_an_inversion() {
    // The tolerance at 10 Ir/iter is 0.5.
    assert_eq!(tier_fault([10.0, 10.4, 5.0], None), TierFault::default());
}

#[test]
fn default_past_its_budget_is_over_budget() {
    // The budget is the row's (here 21).
    assert!(tier_fault([30.0, 20.0, 22.0], Some(21.0)).has(Fault::DefaultOverBudget));
    assert!(!tier_fault([30.0, 20.0, 21.4], Some(21.0)).has(Fault::DefaultOverBudget));
    // An op with no budget row has nothing to be over.
    assert!(!tier_fault([30.0, 20.0, 99.0], None).has(Fault::DefaultOverBudget));
    assert!(
        tier_fault_against([30.0, 20.0, 12.0], None, Some(11.0)).has(Fault::DefaultOverNodeJit)
    );
    assert!(
        !tier_fault_against([30.0, 20.0, 11.0], None, Some(11.0)).has(Fault::DefaultOverNodeJit)
    );
}

#[test]
fn counts_join_the_three_runs_per_op() {
    let (none, b, u) = (
        run_of(&[("a", 10.0), ("b", 4.0)]),
        run_of(&[("a", 8.0)]),
        run_of(&[("a", 5.0), ("b", 3.0)]),
    );
    let counts = tier_counts([none.as_slice(), b.as_slice(), u.as_slice()]);
    assert_eq!(counts["a"], [10.0, 8.0, 5.0]);
    assert_eq!(counts["b"][0], 4.0);
    assert!(counts["b"][1].is_nan());
    assert_eq!(counts["b"][2], 3.0);
}

#[test]
fn an_empty_list_is_seeded_on_a_write_run_only() {
    let faults = set(&["a b-jit"]);
    let seeded = judge_debt(
        &BTreeSet::new(),
        &faults,
        &set(&["a"]),
        "list",
        LedgerMode::Record,
    );
    assert_eq!(
        seeded,
        Debt {
            failures: Vec::new(),
            kept: faults.clone()
        }
    );
    let plain = judge_debt(
        &BTreeSet::new(),
        &faults,
        &set(&["a"]),
        "list",
        LedgerMode::Hold,
    );
    assert_eq!(plain.failures, vec!["a b-jit: not listed in list"]);
    assert!(plain.kept.is_empty());
}

#[test]
fn a_write_run_never_adds_to_a_list_with_entries() {
    let listed = set(&["a b-jit"]);
    let debt = judge_debt(
        &listed,
        &set(&["a b-jit", "b u-jit"]),
        &set(&["a", "b"]),
        "list",
        LedgerMode::Record,
    );
    assert_eq!(debt.failures, vec!["b u-jit: not listed in list"]);
    assert_eq!(debt.kept, listed);
}

#[test]
fn a_write_run_removes_an_entry_that_no_longer_faults() {
    let debt = judge_debt(
        &set(&["a b-jit", "c u-jit"]),
        &set(&["c u-jit"]),
        &set(&["a", "c"]),
        "list",
        LedgerMode::Record,
    );
    assert!(debt.failures.is_empty());
    assert_eq!(debt.kept, set(&["c u-jit"]));
}

#[test]
fn a_plain_run_fails_on_a_stale_entry_and_keeps_it() {
    let listed = set(&["a b-jit"]);
    let debt = judge_debt(
        &listed,
        &BTreeSet::new(),
        &set(&["a"]),
        "list",
        LedgerMode::Hold,
    );
    assert_eq!(
        debt.failures,
        vec!["a b-jit: no longer faults; remove it from list"]
    );
    assert_eq!(debt.kept, listed);
}

#[test]
fn an_entry_for_an_unmeasured_op_is_not_judged() {
    let listed = set(&["z u-jit"]);
    let plain = judge_debt(
        &listed,
        &BTreeSet::new(),
        &set(&["a"]),
        "list",
        LedgerMode::Hold,
    );
    assert!(plain.failures.is_empty());
    let write = judge_debt(
        &listed,
        &BTreeSet::new(),
        &set(&["a"]),
        "list",
        LedgerMode::Record,
    );
    assert_eq!(write.kept, listed);
}
