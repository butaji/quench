use super::shrink::shrink;
use super::*;

fn run_of(score: Option<f64>, rss: Option<f64>) -> Run {
    Run { score, rss }
}

fn pair(mode: &str, bench: &str) -> (String, String) {
    (mode.to_owned(), bench.to_owned())
}

/// One bench `b` in no-jit against node-jitless and bun-nojit; Ir 100 and its ceiling 100.
fn one_bench(quench: Run, jitless: Run, bun: Run) -> (Scores, IrCounts, Comparators) {
    let scores = BTreeMap::from([(pair("no-jit", "b"), quench)]);
    let ir = BTreeMap::from([("b".to_owned(), Some(100.0))]);
    let comparators = BTreeMap::from([
        (pair("node-jitless", "b"), jitless),
        (pair("bun-nojit", "b"), bun),
    ]);
    (scores, ir, comparators)
}

fn debt(misses: &[(&str, &str, Metric, f64)], ceilings: &[(&str, f64)]) -> Debt {
    Debt {
        misses: misses
            .iter()
            .map(|(bench, mode, metric, value)| {
                ((bench.to_string(), mode.to_string(), *metric), *value)
            })
            .collect(),
        ceilings: ceilings
            .iter()
            .map(|(bench, value)| (bench.to_string(), *value))
            .collect(),
    }
}

/// Quench at 20 with 10 RSS against peers at 10 score and 50 RSS: every target met.
fn passing() -> (Scores, IrCounts, Comparators) {
    one_bench(
        run_of(Some(20.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    )
}

#[test]
fn the_data_structure_suite_holds_no_jit_against_the_jit_peers() {
    // No-jit Quench at 20 against node 30 and node-jitless 10: DS judges it against node (a miss),
    // JetStream against node-jitless (met).
    let scores = BTreeMap::from([(pair("no-jit", "b"), run_of(Some(20.0), Some(10.0)))]);
    let ir = BTreeMap::from([("b".to_owned(), Some(100.0))]);
    let comparators = BTreeMap::from([
        (pair("node", "b"), run_of(Some(30.0), Some(50.0))),
        (pair("node-jitless", "b"), run_of(Some(10.0), Some(50.0))),
    ]);
    let ceilings = debt(&[], &[("b", 100.0)]);
    assert!(
        judge(&DS, &scores, &ir, &comparators, &ceilings)
            .failures
            .iter()
            .any(|failure| failure
                .contains("not listed in crates/quench-tier-corpus/ds_budgets.txt"))
    );
    assert!(
        judge(&JS3, &scores, &ir, &comparators, &ceilings)
            .failures
            .is_empty()
    );
}

#[test]
fn meeting_every_target_passes() {
    let (scores, ir, comparators) = passing();
    let judged = judge(
        &JS3,
        &scores,
        &ir,
        &comparators,
        &debt(&[], &[("b", 100.0)]),
    );
    assert!(judged.failures.is_empty(), "{:?}", judged.failures);
    assert!(judged.misses.is_empty());
    assert_eq!(judged.rows[0].verdict, "score ok, rss ok, ir ok");
}

#[test]
fn a_failed_peer_is_skipped() {
    // bun-nojit FAILed with a lower RSS (10); it must not set the RSS target, so 20 against 50 is 0.4x.
    let (scores, ir, comparators) = one_bench(
        run_of(Some(20.0), Some(20.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(None, Some(10.0)),
    );
    let judged = judge(
        &JS3,
        &scores,
        &ir,
        &comparators,
        &debt(&[], &[("b", 100.0)]),
    );
    assert!(judged.failures.is_empty(), "{:?}", judged.failures);
    assert_eq!(judged.rows[0].rss_ratio, Some(0.4));
}

#[test]
fn an_unlisted_score_miss_fails_and_is_recorded() {
    let (scores, ir, comparators) = one_bench(
        run_of(Some(12.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let judged = judge(
        &JS3,
        &scores,
        &ir,
        &comparators,
        &debt(&[], &[("b", 100.0)]),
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
fn unset_inputs_fail_instead_of_skipping() {
    let error = inputs(&JS3, None, None).unwrap_err();
    assert!(
        error.starts_with(
            "js3-budgets needs a finished sweep: set QUENCH_JS3_SWEEP and QUENCH_JS3_COMPARATORS"
        ),
        "{error}"
    );
    assert!(inputs(&JS3, Some("sweep".into()), None).is_err());
    assert!(inputs(&JS3, None, Some("comparators".into())).is_err());
    assert!(inputs(&JS3, Some("sweep".into()), Some("comparators".into())).is_ok());
}

#[test]
fn a_header_only_debt_list_allows_no_miss() {
    let (scores, ir, comparators) = one_bench(
        run_of(Some(12.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let header_only = parse_debt(&JS3, &JS3.default_header()).unwrap();
    assert_eq!(header_only, Debt::default());
    let judged = judge(&JS3, &scores, &ir, &comparators, &header_only);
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
    let (scores, ir, comparators) = one_bench(
        run_of(Some(12.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let recorded = debt(&[("c", "no-jit", Metric::Score, 3.0)], &[("b", 100.0)]);
    let judged = judge(&JS3, &scores, &ir, &comparators, &recorded);
    let next = shrink(&recorded, &judged, &ir);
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
    assert_eq!(next.ceilings, recorded.ceilings);
    assert!(
        judge(&JS3, &scores, &ir, &comparators, &next)
            .failures
            .iter()
            .any(|failure| failure.contains("not listed"))
    );
}

#[test]
fn a_header_only_list_is_seeded_with_its_misses() {
    let (scores, ir, comparators) = one_bench(
        run_of(Some(12.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let judged = judge(&JS3, &scores, &ir, &comparators, &Debt::default());
    let seeded = shrink(&Debt::default(), &judged, &ir);
    assert_eq!(
        seeded,
        debt(&[("b", "no-jit", Metric::Score, 12.0)], &[("b", 100.0)])
    );
    assert!(
        judge(&JS3, &scores, &ir, &comparators, &seeded)
            .failures
            .is_empty()
    );
}

#[test]
fn an_improved_listed_miss_is_tightened() {
    // Score 13 against a recorded 12: still a miss (1.3x), but closer to the target.
    let (scores, ir, comparators) = one_bench(
        run_of(Some(13.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let recorded = debt(&[("b", "no-jit", Metric::Score, 12.0)], &[("b", 100.0)]);
    let next = shrink(
        &recorded,
        &judge(&JS3, &scores, &ir, &comparators, &recorded),
        &ir,
    );
    assert_eq!(
        next.misses
            .get(&("b".to_owned(), "no-jit".to_owned(), Metric::Score)),
        Some(&13.0)
    );
    // RSS 28 against a recorded 30 (lowest peer 50, so 0.56x): tightened down to 28.
    let (scores, ir, comparators) = one_bench(
        run_of(Some(20.0), Some(28.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(70.0)),
    );
    let recorded = debt(&[("b", "no-jit", Metric::Rss, 30.0)], &[("b", 100.0)]);
    let next = shrink(
        &recorded,
        &judge(&JS3, &scores, &ir, &comparators, &recorded),
        &ir,
    );
    assert_eq!(
        next.misses
            .get(&("b".to_owned(), "no-jit".to_owned(), Metric::Rss)),
        Some(&28.0)
    );
}

#[test]
fn a_worse_listed_miss_keeps_its_recorded_value() {
    let (scores, ir, comparators) = one_bench(
        run_of(Some(11.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let recorded = debt(&[("b", "no-jit", Metric::Score, 12.0)], &[("b", 100.0)]);
    let judged = judge(&JS3, &scores, &ir, &comparators, &recorded);
    let next = shrink(&recorded, &judged, &ir);
    assert_eq!(
        next.misses
            .get(&("b".to_owned(), "no-jit".to_owned(), Metric::Score)),
        Some(&12.0)
    );
    assert!(
        judge(&JS3, &scores, &ir, &comparators, &next)
            .failures
            .iter()
            .any(|failure| failure.contains("worse than the recorded"))
    );
}

#[test]
fn a_listed_entry_that_meets_its_target_is_removed() {
    let (scores, ir, comparators) = passing();
    let recorded = debt(&[("b", "no-jit", Metric::Score, 12.0)], &[("b", 100.0)]);
    let next = shrink(
        &recorded,
        &judge(&JS3, &scores, &ir, &comparators, &recorded),
        &ir,
    );
    assert!(next.misses.is_empty(), "{:?}", next.misses);
    assert_eq!(next.ceilings, recorded.ceilings);
}

#[test]
fn a_listed_miss_with_no_peer_is_kept() {
    let (scores, ir, comparators) = one_bench(
        run_of(Some(1.0), Some(10.0)),
        run_of(None, None),
        run_of(None, None),
    );
    let recorded = debt(&[("b", "no-jit", Metric::Score, 12.0)], &[("b", 100.0)]);
    let next = shrink(
        &recorded,
        &judge(&JS3, &scores, &ir, &comparators, &recorded),
        &ir,
    );
    assert_eq!(next.misses, recorded.misses);
}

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
fn a_listed_miss_within_tolerance_is_debt() {
    let (scores, ir, comparators) = one_bench(
        run_of(Some(11.7), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let judged = judge(
        &JS3,
        &scores,
        &ir,
        &comparators,
        &debt(&[("b", "no-jit", Metric::Score, 12.0)], &[("b", 100.0)]),
    );
    assert!(judged.failures.is_empty(), "{:?}", judged.failures);
    assert_eq!(judged.rows[0].verdict, "score debt, rss ok, ir ok");
}

#[test]
fn a_listed_score_miss_past_tolerance_is_a_regression() {
    let (scores, ir, comparators) = one_bench(
        run_of(Some(11.0), Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let judged = judge(
        &JS3,
        &scores,
        &ir,
        &comparators,
        &debt(&[("b", "no-jit", Metric::Score, 12.0)], &[("b", 100.0)]),
    );
    assert_eq!(judged.failures.len(), 1, "{:?}", judged.failures);
    assert!(judged.failures[0].contains("worse than the recorded 12"));
}

#[test]
fn a_listed_entry_that_meets_its_target_says_remove_it() {
    let (scores, ir, comparators) = passing();
    let judged = judge(
        &JS3,
        &scores,
        &ir,
        &comparators,
        &debt(&[("b", "no-jit", Metric::Score, 12.0)], &[("b", 100.0)]),
    );
    assert_eq!(judged.failures.len(), 1, "{:?}", judged.failures);
    assert!(judged.failures[0].contains("remove it"));
}

#[test]
fn an_rss_miss_is_judged_against_the_lowest_peer() {
    // 30 KB against a lowest peer of 50 KB is 0.6x: a miss. Recorded 30, 30.5 is within 3%.
    let (scores, ir, comparators) = one_bench(
        run_of(Some(20.0), Some(30.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(70.0)),
    );
    let unlisted = judge(
        &JS3,
        &scores,
        &ir,
        &comparators,
        &debt(&[], &[("b", 100.0)]),
    );
    assert!(
        unlisted.failures[0].contains("rss"),
        "{:?}",
        unlisted.failures
    );
    let (scores, ir, comparators) = one_bench(
        run_of(Some(20.0), Some(30.5)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(70.0)),
    );
    let listed = judge(
        &JS3,
        &scores,
        &ir,
        &comparators,
        &debt(&[("b", "no-jit", Metric::Rss, 30.0)], &[("b", 100.0)]),
    );
    assert!(listed.failures.is_empty(), "{:?}", listed.failures);
    assert_eq!(listed.rows[0].verdict, "score ok, rss debt, ir ok");
}

#[test]
fn a_quench_fail_is_a_failure_and_never_debt() {
    let (scores, ir, comparators) = one_bench(
        run_of(None, Some(10.0)),
        run_of(Some(10.0), Some(50.0)),
        run_of(Some(5.0), Some(40.0)),
    );
    let judged = judge(
        &JS3,
        &scores,
        &ir,
        &comparators,
        &debt(&[("b", "no-jit", Metric::Score, 1.0)], &[("b", 100.0)]),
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
fn no_peer_is_not_judged() {
    let (scores, ir, comparators) = one_bench(
        run_of(Some(1.0), Some(10.0)),
        run_of(None, None),
        run_of(None, None),
    );
    let judged = judge(
        &JS3,
        &scores,
        &ir,
        &comparators,
        &debt(&[], &[("b", 100.0)]),
    );
    assert!(judged.failures.is_empty(), "{:?}", judged.failures);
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

#[test]
fn stale_entries_for_unmeasured_benches_fail() {
    let (scores, ir, comparators) = passing();
    let judged = judge(
        &JS3,
        &scores,
        &ir,
        &comparators,
        &debt(
            &[("gone", "no-jit", Metric::Score, 3.0)],
            &[("b", 100.0), ("gone", 5.0)],
        ),
    );
    assert_eq!(judged.failures.len(), 2, "{:?}", judged.failures);
}

#[test]
fn the_sweep_must_be_finished_and_well_formed() {
    assert!(parse_sweep_scores("no-jit b 10.5 1000\n").is_err());
    let scores = parse_sweep_scores("no-jit b 10.5 1000\nno-jit c FAIL ?\nDONE\n").unwrap();
    assert_eq!(
        scores[&pair("no-jit", "b")],
        run_of(Some(10.5), Some(1000.0))
    );
    assert_eq!(scores[&pair("no-jit", "c")], run_of(None, None));
    assert!(parse_sweep_scores("zz b 1 2\nDONE\n").is_err());
    assert!(parse_sweep_scores("no-jit b 1\nDONE\n").is_err());
}

#[test]
fn ir_counts_may_be_empty() {
    let ir = parse_ir("b 1234\nc \nDONE\n").unwrap();
    assert_eq!(ir[&"b".to_owned()], Some(1234.0));
    assert_eq!(ir[&"c".to_owned()], None);
    assert!(parse_ir("b 1234\n").is_err());
}

#[test]
fn comparators_name_known_engines() {
    let runs = parse_comparators("node b 10 50\nbun-nojit b FAIL ?\n").unwrap();
    assert_eq!(runs[&pair("bun-nojit", "b")], run_of(None, None));
    assert!(parse_comparators("deno b 10 50\n").is_err());
}

#[test]
fn the_debt_list_round_trips_and_rejects_duplicates() {
    let text = "# header\nb no-jit score 12.5\nc default rss 300\nir b 100\n";
    let parsed = parse_debt(&JS3, text).unwrap();
    assert_eq!(
        parsed,
        debt(
            &[
                ("b", "no-jit", Metric::Score, 12.5),
                ("c", "default", Metric::Rss, 300.0)
            ],
            &[("b", 100.0)]
        )
    );
    assert_eq!(render_debt("# header\n", &parsed), text);
    assert!(parse_debt(&JS3, "b no-jit score 1\nb no-jit score 2\n").is_err());
    assert!(parse_debt(&JS3, "b xx score 1\n").is_err());
}

#[test]
fn the_report_lists_worst_first() {
    let scores = BTreeMap::from([
        (pair("no-jit", "good"), run_of(Some(30.0), Some(10.0))),
        (pair("no-jit", "bad"), run_of(Some(11.0), Some(10.0))),
    ]);
    let ir = BTreeMap::from([
        ("good".to_owned(), Some(1.0)),
        ("bad".to_owned(), Some(1.0)),
    ]);
    let comparators = BTreeMap::from([
        (pair("node-jitless", "good"), run_of(Some(10.0), Some(50.0))),
        (pair("node-jitless", "bad"), run_of(Some(10.0), Some(50.0))),
    ]);
    let judged = judge(
        &JS3,
        &scores,
        &ir,
        &comparators,
        &debt(&[], &[("good", 1.0), ("bad", 1.0)]),
    );
    assert_eq!(judged.rows[0].bench, "bad");
    assert!(
        table(&judged.rows)
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("bad")
    );
}
