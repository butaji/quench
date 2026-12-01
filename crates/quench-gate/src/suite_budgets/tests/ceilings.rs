//! Suite budget gate tests: ceilings.

use super::*;

#[test]
fn a_recorded_ceiling_drops_to_a_lower_measurement() {
    let (scores, _, comparators) = passing();
    let lower = BTreeMap::from([("b".to_owned(), Some(90.0))]);
    let recorded = debt(&[], &[("b", 100.0)]);
    let next = shrink(
        &recorded,
        &judge(&JS3, &scores, &lower, &comparators, &recorded),
        &lower,
    );
    assert_eq!(next.ceilings.get("b"), Some(&90.0));
}

#[test]
fn a_recorded_ceiling_is_never_raised() {
    let (scores, _, comparators) = passing();
    let higher = BTreeMap::from([("b".to_owned(), Some(105.0))]);
    let recorded = debt(&[], &[("b", 100.0)]);
    let next = shrink(
        &recorded,
        &judge(&JS3, &scores, &higher, &comparators, &recorded),
        &higher,
    );
    assert_eq!(next.ceilings.get("b"), Some(&100.0));
    let missing = BTreeMap::from([("b".to_owned(), None)]);
    let next = shrink(
        &recorded,
        &judge(&JS3, &scores, &missing, &comparators, &recorded),
        &missing,
    );
    assert_eq!(next.ceilings.get("b"), Some(&100.0));
}

#[test]
fn a_bench_without_a_ceiling_gets_one_on_write() {
    let (scores, ir, comparators) = passing();
    // A non-empty list (an unmeasured entry for `c`) with no ceiling for `b`.
    let recorded = debt(&[("c", "no-jit", Metric::Score, 3.0)], &[]);
    let judged = judge(&JS3, &scores, &ir, &comparators, &recorded);
    assert!(
        judged
            .failures
            .iter()
            .any(|failure| failure.contains("b ir")),
        "{:?}",
        judged.failures
    );
    let next = shrink(&recorded, &judged, &ir);
    assert_eq!(next.ceilings.get("b"), Some(&100.0));
    assert!(
        !judge(&JS3, &scores, &ir, &comparators, &next)
            .failures
            .iter()
            .any(|failure| failure.contains("b ir"))
    );
}

#[test]
fn a_no_peer_bench_still_passes_with_a_new_ceiling() {
    let (scores, ir, comparators) = one_bench(
        run_of(Some(1.0), Some(10.0)),
        run_of(None, None),
        run_of(None, None),
    );
    let recorded = debt(&[("c", "no-jit", Metric::Score, 3.0)], &[]);
    let next = shrink(
        &recorded,
        &judge(&JS3, &scores, &ir, &comparators, &recorded),
        &ir,
    );
    assert_eq!(next.ceilings.get("b"), Some(&100.0));
    assert!(
        !next
            .misses
            .contains_key(&("b".to_owned(), "no-jit".to_owned(), Metric::Score))
    );
    let judged = judge(&JS3, &scores, &ir, &comparators, &next);
    assert!(
        !judged
            .failures
            .iter()
            .any(|failure| failure.contains("b no-jit") || failure.contains("b ir")),
        "{:?}",
        judged.failures
    );
    assert_eq!(judged.rows[0].verdict, "score no peer, rss no peer, ir ok");
}

#[test]
fn ir_growth_past_the_ceiling_fails() {
    let (scores, _, comparators) = passing();
    let grown = BTreeMap::from([("b".to_owned(), Some(102.0))]);
    assert_eq!(
        judge(
            &JS3,
            &scores,
            &grown,
            &comparators,
            &debt(&[], &[("b", 100.0)])
        )
        .failures
        .len(),
        1
    );
    let within = BTreeMap::from([("b".to_owned(), Some(100.9))]);
    assert!(
        judge(
            &JS3,
            &scores,
            &within,
            &comparators,
            &debt(&[], &[("b", 100.0)])
        )
        .failures
        .is_empty()
    );
}

#[test]
fn ir_without_a_ceiling_or_a_count_fails() {
    let (scores, ir, comparators) = passing();
    assert_eq!(
        judge(&JS3, &scores, &ir, &comparators, &debt(&[], &[]))
            .failures
            .len(),
        1
    );
    let missing = BTreeMap::from([("b".to_owned(), None)]);
    assert_eq!(
        judge(
            &JS3,
            &scores,
            &missing,
            &comparators,
            &debt(&[], &[("b", 100.0)])
        )
        .failures
        .len(),
        1
    );
}
