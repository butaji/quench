//! One bench of a suite, judged against its peers in each mode.
use super::*;

/// One bench in one mode: its row against its peers (the best score, the lowest RSS), and the
/// reading of each judged metric (score, RSS, and the Ir count in no-jit).
pub(super) fn judge_bench(
    suite: &Suite,
    debt: &Debt,
    ir: &IrCounts,
    comparators: &Comparators,
    mode: &str,
    bench: &str,
    quench: &Run,
) -> (Row, Vec<(&'static str, Reading)>) {
    let (best, best_rss) = peer_bests(suite, comparators, mode, bench);
    let score_ratio = quench
        .score
        .zip(best)
        .map(|(score, (_, peer))| score / peer);
    let rss_ratio = quench.rss.zip(best_rss).map(|(rss, peer)| rss / peer);
    let ir_count = ir_count_of(ir, bench, mode);
    let readings = readings_of(
        suite,
        debt,
        mode,
        bench,
        quench,
        (score_ratio, rss_ratio),
        ir_count,
    );
    let row = Row {
        bench: bench.to_owned(),
        mode: mode.to_owned(),
        score: quench.score,
        best_peer: best,
        score_ratio,
        rss_ratio,
        ir: ir_count,
        verdict: verdict_of(&readings),
        rank: rank_of(&readings),
    };
    (row, readings)
}

/// One bench's readings in one mode: score and RSS, and the Ir count in no-jit.
fn readings_of(
    suite: &Suite,
    debt: &Debt,
    mode: &str,
    bench: &str,
    quench: &Run,
    (score_ratio, rss_ratio): (Option<f64>, Option<f64>),
    ir_count: Option<f64>,
) -> Vec<(&'static str, Reading)> {
    let score = score_reading(suite, debt, mode, bench, quench.score, score_ratio);
    let rss = rss_reading(suite, debt, mode, bench, quench.rss, rss_ratio);
    let mut readings = vec![("score", score), ("rss", rss)];
    if mode == "no-jit" {
        readings.push((
            "ir",
            judge_ir(
                suite.debt,
                bench,
                ir_count,
                debt.ceilings.get(bench).copied(),
            ),
        ));
    }
    readings
}

/// The Ir count of one bench, read only in no-jit.
fn ir_count_of(ir: &IrCounts, bench: &str, mode: &str) -> Option<f64> {
    if mode == "no-jit" {
        ir.get(bench).copied().flatten()
    } else {
        None
    }
}

/// The verdict words of the readings, comma-separated, as the row shows them.
fn verdict_of(readings: &[(&'static str, Reading)]) -> String {
    readings
        .iter()
        .map(|(label, reading)| format!("{label} {}", reading.word))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The worst rank among the readings.
fn rank_of(readings: &[(&'static str, Reading)]) -> u8 {
    readings
        .iter()
        .map(|(_, reading)| reading.rank)
        .min()
        .unwrap_or(RANK_OK)
}

/// The best peer score of `bench` in `mode` (the engine and its score), and the lowest peer RSS.
/// A comparator that FAILed is skipped, for both its score and its RSS.
fn peer_bests(
    suite: &Suite,
    comparators: &Comparators,
    mode: &str,
    bench: &str,
) -> (Option<(&'static str, f64)>, Option<f64>) {
    let runs: Vec<(&'static str, Run)> = peers(suite, mode)
        .into_iter()
        .filter_map(|engine| {
            comparators
                .get(&(engine.to_owned(), bench.to_owned()))
                .map(|run| (engine, *run))
        })
        .filter(|(_, run)| run.score.is_some())
        .collect();
    let best = runs
        .iter()
        .filter_map(|(engine, run)| run.score.map(|score| (*engine, score)))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let best_rss = runs
        .iter()
        .filter_map(|(_, run)| run.rss)
        .min_by(f64::total_cmp);
    (best, best_rss)
}

/// The reading of Quench's score in `mode`, against its peers' ratio.
fn score_reading(
    suite: &Suite,
    debt: &Debt,
    mode: &str,
    bench: &str,
    score: Option<f64>,
    ratio: Option<f64>,
) -> Reading {
    match score {
        None => Reading::hard(format!("{bench} {mode}: Quench FAILed"), "FAIL"),
        Some(value) => judge_metric(
            suite.debt,
            bench,
            mode,
            Metric::Score,
            value,
            ratio.map(|ratio| missed(Metric::Score, ratio)),
            listed(debt, bench, mode, Metric::Score),
        ),
    }
}

/// The reading of Quench's peak RSS in `mode`, against its peers' ratio.
fn rss_reading(
    suite: &Suite,
    debt: &Debt,
    mode: &str,
    bench: &str,
    rss: Option<f64>,
    ratio: Option<f64>,
) -> Reading {
    match rss {
        None => Reading::hard(format!("{bench} {mode}: no peak RSS printed"), "no RSS"),
        Some(value) => judge_metric(
            suite.debt,
            bench,
            mode,
            Metric::Rss,
            value,
            ratio.map(|ratio| missed(Metric::Rss, ratio)),
            listed(debt, bench, mode, Metric::Rss),
        ),
    }
}
