use super::shrink::shrink;
use super::*;
mod ceilings;
mod debt_lists;
mod regression_gates;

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
