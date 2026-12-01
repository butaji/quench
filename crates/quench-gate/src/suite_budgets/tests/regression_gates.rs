//! Suite budget gate tests: regression gates.

use super::*;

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
