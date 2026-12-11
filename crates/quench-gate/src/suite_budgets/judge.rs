use super::*;

/// The peers a mode is held against: the interpreter modes against the jitless engines, the JIT
/// modes against the engines with their JIT.
pub(super) fn peers(suite: &Suite, mode: &str) -> [&'static str; 2] {
    match mode {
        "no-jit" if suite.jitless_peers => ["node-jitless", "bun-nojit"],
        _ => ["node", "bun"],
    }
}

/// Whether a value misses its target: a score below 1.5 x its peer, an RSS above 0.5 x its peer.
pub(super) fn missed(metric: Metric, ratio: f64) -> bool {
    match metric {
        Metric::Score => ratio < SCORE_TARGET,
        Metric::Rss => ratio > RSS_TARGET,
    }
}

/// Whether a listed miss got worse than its recorded value, past the tolerance.
pub(super) fn worse(metric: Metric, current: f64, recorded: f64) -> bool {
    match metric {
        Metric::Score => current < recorded * (1.0 - SCORE_TOLERANCE),
        Metric::Rss => current > recorded * (1.0 + RSS_TOLERANCE),
    }
}

pub(super) fn listed(debt: &Debt, bench: &str, mode: &str, metric: Metric) -> Option<f64> {
    debt.misses
        .get(&(bench.to_owned(), mode.to_owned(), metric))
        .copied()
}

/// One metric against its peers. `missed` is `None` when there is no peer to judge it against.
pub(super) fn judge_metric(
    debt_file: &str,
    bench: &str,
    mode: &str,
    metric: Metric,
    current: f64,
    missed: Option<bool>,
    listed: Option<f64>,
) -> Reading {
    let name = format!("{bench} {mode} {}", metric.name());
    match (missed, listed) {
        (None, _) => reading(None, "no peer", RANK_NO_PEER, None, false),
        (Some(false), None) => reading(None, "ok", RANK_OK, None, false),
        (Some(false), Some(_)) => reading(
            Some(format!(
                "{name}: {current} meets its target; remove it from {debt_file}"
            )),
            "remove it",
            RANK_FAILURE,
            None,
            true,
        ),
        (Some(true), listed) => judge_miss(&name, debt_file, metric, current, listed),
    }
}

/// A missed target: a new miss, a regression of a listed one, or the listed debt itself.
pub(super) fn judge_miss(
    name: &str,
    debt_file: &str,
    metric: Metric,
    current: f64,
    listed: Option<f64>,
) -> Reading {
    match listed {
        None => reading(
            Some(format!(
                "{name}: {current} misses its target and is not listed in {debt_file}"
            )),
            "NEW MISS",
            RANK_FAILURE,
            Some(current),
            false,
        ),
        Some(recorded) if worse(metric, current, recorded) => reading(
            Some(format!(
                "{name}: {current} is worse than the recorded {recorded}"
            )),
            "REGRESSED",
            RANK_FAILURE,
            Some(current),
            false,
        ),
        Some(_) => reading(None, "debt", RANK_DEBT, Some(current), false),
    }
}

/// A metric's reading with its failure (if any), report word, row rank, missed value and whether
/// it meets its target.
pub(super) fn reading(
    failure: Option<String>,
    word: &'static str,
    rank: u8,
    miss: Option<f64>,
    met: bool,
) -> Reading {
    Reading {
        failure,
        word,
        rank,
        miss,
        met,
    }
}

/// The Ir count of a bench against its ceiling.
pub(super) fn judge_ir(
    debt_file: &str,
    bench: &str,
    measured: Option<f64>,
    ceiling: Option<f64>,
) -> Reading {
    let name = format!("{bench} ir");
    match (measured, ceiling) {
        (None, _) => Reading::hard(
            format!("{name}: no instruction count in the sweep"),
            "no Ir",
        ),
        (Some(_), None) => Reading::hard(
            format!("{name}: no ceiling recorded; seed {debt_file} with {DEBT_WRITE}=1"),
            "unrecorded",
        ),
        (Some(ir), Some(ceiling)) if ir > ceiling * (1.0 + IR_TOLERANCE) => Reading {
            failure: Some(format!("{name}: {ir} is past its ceiling {ceiling}")),
            word: "REGRESSED",
            rank: RANK_FAILURE,
            miss: None,
            met: false,
        },
        (Some(_), Some(_)) => Reading {
            failure: None,
            word: "ok",
            rank: RANK_OK,
            miss: None,
            met: false,
        },
    }
}

/// Judges every bench of Quench's sweep against its peers and the debt list's entries against the
/// sweep: the rows, the failures, and the misses and met entries a shrink needs.
pub(super) fn judge(
    suite: &Suite,
    scores: &Scores,
    ir: &IrCounts,
    comparators: &Comparators,
    debt: &Debt,
) -> Judgement {
    let mut rows = Vec::new();
    let mut failures = Vec::new();
    let mut misses = BTreeMap::new();
    let mut met = BTreeSet::new();
    for ((mode, bench), quench) in scores {
        let (row, readings) = judge_bench(suite, debt, ir, comparators, mode, bench, quench);
        for (metric, (_, reading)) in [Metric::Score, Metric::Rss].into_iter().zip(&readings) {
            let key = (bench.clone(), mode.clone(), metric);
            if let Some(value) = reading.miss {
                misses.insert(key.clone(), value);
            }
            if reading.met {
                met.insert(key);
            }
        }
        failures.extend(
            readings
                .iter()
                .filter_map(|(_, reading)| reading.failure.clone()),
        );
        rows.push(row);
    }
    failures.extend(stale(debt, scores, ir, suite.debt));
    sort_worst_first(&mut rows);
    Judgement {
        rows,
        failures,
        misses,
        met,
    }
}
