//! Suite budget gate tests: debt lists.

use super::*;

#[test]
fn an_unlisted_score_miss_fails_and_is_recorded() {
    let (scores, comparators) = one_bench(
        run_of(Some(12.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let judged = judge(
        &JS3,
        &scores,
        &comparators,
        &debt(&[]),
    );
    assert_eq!(judged.failures.len(), 1, "{:?}", judged.failures);
    assert!(judged.failures[0].contains("not listed"));
    assert_eq!(
        judged
            .misses
            .get(&("b".to_owned(), "no-jit".to_owned(), Metric::Score)),
        Some(&12.0)
    );
}

#[test]
fn a_header_only_debt_list_allows_no_miss() {
    let (scores, comparators) = one_bench(
        run_of(Some(12.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let header_only = parse_debt(&JS3, &JS3.default_header()).unwrap();
    assert_eq!(header_only, Debt::default());
    let judged = judge(&JS3, &scores, &comparators, &header_only);
    assert!(
        judged
            .failures
            .iter()
            .any(|failure| failure.contains("b no-jit score") && failure.contains("not listed")),
        "{:?}",
        judged.failures
    );
}

#[test]
fn a_new_miss_is_not_added_to_a_non_empty_list() {
    let (scores, comparators) = one_bench(
        run_of(Some(12.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let recorded = debt(&[("c", "no-jit", Metric::Score, 3.0)]);
    let judged = judge(&JS3, &scores, &comparators, &recorded);
    let next = shrink(&recorded, &judged);
    assert!(
        !next
            .misses
            .contains_key(&("b".to_owned(), "no-jit".to_owned(), Metric::Score))
    );
    assert_eq!(
        next.misses
            .get(&("c".to_owned(), "no-jit".to_owned(), Metric::Score)),
        Some(&3.0),
        "unmeasured entries are kept"
    );
    assert!(
        judge(&JS3, &scores, &comparators, &next)
            .failures
            .iter()
            .any(|failure| failure.contains("not listed"))
    );
}

#[test]
fn a_header_only_list_is_seeded_with_its_misses() {
    let (scores, comparators) = one_bench(
        run_of(Some(12.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let judged = judge(&JS3, &scores, &comparators, &Debt::default());
    let seeded = shrink(&Debt::default(), &judged);
    assert_eq!(
        seeded,
        debt(&[("b", "no-jit", Metric::Score, 12.0)])
    );
    assert!(
        judge(&JS3, &scores, &comparators, &seeded)
            .failures
            .is_empty()
    );
}

#[test]
fn an_improved_listed_miss_is_tightened() {
    // Score 13 against a recorded 12: still a miss (1.3x), but closer to the target.
    let (scores, comparators) = one_bench(
        run_of(Some(13.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let recorded = debt(&[("b", "no-jit", Metric::Score, 12.0)]);
    let next = shrink(
        &recorded,
        &judge(&JS3, &scores, &comparators, &recorded),
    );
    assert_eq!(
        next.misses
            .get(&("b".to_owned(), "no-jit".to_owned(), Metric::Score)),
        Some(&13.0)
    );
    // RSS 28 against a recorded 30 (lowest peer 50, so 0.56x): tightened down to 28.
    let (scores, comparators) = one_bench(
        run_of(Some(20.0), Some(28.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(70.0)),
    );
    let recorded = debt(&[("b", "no-jit", Metric::Rss, 30.0)]);
    let next = shrink(
        &recorded,
        &judge(&JS3, &scores, &comparators, &recorded),
    );
    assert_eq!(
        next.misses
            .get(&("b".to_owned(), "no-jit".to_owned(), Metric::Rss)),
        Some(&28.0)
    );
}

#[test]
fn a_worse_listed_miss_keeps_its_recorded_value() {
    let (scores, comparators) = one_bench(
        run_of(Some(11.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let recorded = debt(&[("b", "no-jit", Metric::Score, 12.0)]);
    let judged = judge(&JS3, &scores, &comparators, &recorded);
    let next = shrink(&recorded, &judged);
    assert_eq!(
        next.misses
            .get(&("b".to_owned(), "no-jit".to_owned(), Metric::Score)),
        Some(&12.0)
    );
    assert!(
        judge(&JS3, &scores, &comparators, &next)
            .failures
            .iter()
            .any(|failure| failure.contains("worse than the recorded"))
    );
}

#[test]
fn a_listed_entry_that_meets_its_target_is_removed() {
    let (scores, comparators) = passing();
    let recorded = debt(&[("b", "no-jit", Metric::Score, 12.0)]);
    let next = shrink(
        &recorded,
        &judge(&JS3, &scores, &comparators, &recorded),
    );
    assert!(next.misses.is_empty(), "{:?}", next.misses);
}

#[test]
fn a_listed_miss_with_no_peer_is_kept() {
    let (scores, comparators) = one_bench(
        run_of(Some(1.0), Some(10.0)),
        run_of(None, None),
        run_of(None, None),
    );
    let recorded = debt(&[("b", "no-jit", Metric::Score, 12.0)]);
    let next = shrink(
        &recorded,
        &judge(&JS3, &scores, &comparators, &recorded),
    );
    assert_eq!(next.misses, recorded.misses);
}

#[test]
fn a_listed_miss_within_tolerance_is_debt() {
    let (scores, comparators) = one_bench(
        run_of(Some(11.7), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let judged = judge(
        &JS3,
        &scores,
        &comparators,
        &debt(&[("b", "no-jit", Metric::Score, 12.0)]),
    );
    assert!(judged.failures.is_empty(), "{:?}", judged.failures);
    assert_eq!(judged.rows[0].verdict, "score debt, rss ok");
}

#[test]
fn a_listed_score_miss_past_tolerance_is_a_regression() {
    let (scores, comparators) = one_bench(
        run_of(Some(11.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let judged = judge(
        &JS3,
        &scores,
        &comparators,
        &debt(&[("b", "no-jit", Metric::Score, 12.0)]),
    );
    assert_eq!(judged.failures.len(), 1, "{:?}", judged.failures);
    assert!(judged.failures[0].contains("worse than the recorded 12"));
}

#[test]
fn a_listed_entry_that_meets_its_target_says_remove_it() {
    let (scores, comparators) = passing();
    let judged = judge(
        &JS3,
        &scores,
        &comparators,
        &debt(&[("b", "no-jit", Metric::Score, 12.0)]),
    );
    assert_eq!(judged.failures.len(), 1, "{:?}", judged.failures);
    assert!(judged.failures[0].contains("remove it"));
}

#[test]
fn a_quench_fail_is_a_failure_and_never_debt() {
    let (scores, comparators) = one_bench(
        run_of(None, Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let judged = judge(
        &JS3,
        &scores,
        &comparators,
        &debt(&[("b", "no-jit", Metric::Score, 1.0)]),
    );
    assert!(
        judged
            .failures
            .iter()
            .any(|failure| failure.contains("FAILed")),
        "{:?}",
        judged.failures
    );
    assert!(judged.misses.is_empty());
}

#[test]
fn stale_entries_for_unmeasured_benches_fail() {
    let (scores, comparators) = passing();
    let judged = judge(
        &JS3,
        &scores,
        &comparators,
        &debt(&[("gone", "no-jit", Metric::Score, 3.0)]),
    );
    assert_eq!(judged.failures.len(), 1, "{:?}", judged.failures);
}

#[test]
fn the_debt_list_round_trips_and_rejects_duplicates() {
    let text = "# header\nb no-jit score 12.5\nc default rss 300\n";
    let parsed = parse_debt(&JS3, text).unwrap();
    assert_eq!(
        parsed,
        debt(&[
            ("b", "no-jit", Metric::Score, 12.5),
            ("c", "default", Metric::Rss, 300.0),
        ])
    );
    assert_eq!(render_debt("# header\n", &parsed), text);
    assert!(parse_debt(&JS3, "b no-jit score 1\nb no-jit score 2\n").is_err());
    assert!(parse_debt(&JS3, "b xx score 1\n").is_err());
}
