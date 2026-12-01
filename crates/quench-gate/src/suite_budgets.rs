//! Steps: the suite budgets, one judge for every benchmark suite held to the user's target
//! (`Suite`): JetStream 3 (`js3-budgets`) and the data-structure suite (`ds-budgets`, TOD-2275,
//! quench-bench/data-structures). Each reads the outputs of a finished sweep and of the comparator
//! runs (one `<engine> <test> <score|FAIL> <peak_rss_kb>` line each) and judges every bench in every
//! mode against its peers. The step never runs a benchmark.
//!
//! Targets, one rule for every bench:
//! - score: Quench >= 1.5 x the best peer (JetStream no-jit: node-jitless and bun-nojit; every
//!   other suite and mode: node and bun). A peer that FAILed is skipped.
//! - RSS: Quench <= 0.5 x the lowest peer RSS, the same peers.
//! - any Quench FAIL, or a Quench run with no RSS, is a failure and is never listed.
//! - Ir (no-jit callgrind): no growth past the recorded ceiling.
//!
//! The suite's debt file (`crates/quench-tier-corpus/js3_budgets.txt`, `ds_budgets.txt`) is the
//! shrink-only debt list: one line per
//! `<bench> <mode> <score|rss> <value>` that misses its target, with the value recorded when it
//! missed, and one `ir <bench> <ceiling>` line per bench. A miss the list does not hold fails the
//! step, including every miss while the list is header-only (an empty list allows nothing); a
//! listed entry that now meets its target fails it too ("remove it"); a listed value that got
//! worse than recorded fails as a regression (3% tolerance for score and RSS, 1% for Ir).
//!
//! `QUENCH_DEBT_WRITE=1` is shrink-only too. It removes a listed entry that now meets its target,
//! moves a recorded miss to the current value only when that is closer to the target (a score
//! that rose, an RSS that fell), and lowers a recorded ir ceiling to a lower measured count. It
//! keeps every other line as it is, and never raises or loosens a value. It adds only two things:
//! a bench with a measured count and no ceiling gets one, and a header-only (or missing) list is
//! seeded from the inputs. A new miss is never added to a non-empty list. The rewritten list is
//! then judged, so the write exits nonzero if it still fails.
//!
//! Inputs: the suite's sweep variable (`QUENCH_JS3_SWEEP`, `QUENCH_DS_SWEEP`: a sweep directory
//! holding `score.txt` and `ir.txt`, each ending in `DONE`) and its comparators variable
//! (`QUENCH_JS3_COMPARATORS`, `QUENCH_DS_COMPARATORS`). quench-bench/data-structures/run.py and
//! ir.py write the data-structure suite's files with `--gate DIR`. Unset, the step fails: a full run
//! must judge a finished sweep. To leave it out, run with `--quick` or `--only <other step>`.

use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use crate::{config::Config, step::Verdict, suite_order};

use parse::{
    finished, header, parse_comparators, parse_debt, parse_ir, parse_sweep_scores, render_debt,
};

mod parse;
mod shrink;
#[cfg(test)]
mod tests;

/// One suite the step judges: where its debt list lives, the variables naming its inputs, and
/// whether its no-jit rows are held against the peers' jitless runs.
pub struct Suite {
    step: &'static str,
    debt: &'static str,
    sweep_variable: &'static str,
    comparators_variable: &'static str,
    title: &'static str,
    /// JetStream holds no-jit against node-jitless and bun-nojit; the data-structure suite holds
    /// every mode against node and bun (user, 2026-11-25: "C/Node/Bun you target for").
    jitless_peers: bool,
    /// The tier-order debt list, where the suite's sweep writes `order.txt` (`suite_order`).
    order: Option<&'static str>,
}

pub const JS3: Suite = Suite {
    step: "js3-budgets",
    debt: "crates/quench-tier-corpus/js3_budgets.txt",
    sweep_variable: "QUENCH_JS3_SWEEP",
    comparators_variable: "QUENCH_JS3_COMPARATORS",
    title: "JetStream 3 budgets",
    jitless_peers: true,
    order: None,
};

pub const DS: Suite = Suite {
    step: "ds-budgets",
    debt: "crates/quench-tier-corpus/ds_budgets.txt",
    sweep_variable: "QUENCH_DS_SWEEP",
    comparators_variable: "QUENCH_DS_COMPARATORS",
    title: "Data-structure suite budgets (TOD-2275)",
    jitless_peers: false,
    order: Some("crates/quench-tier-corpus/ds_tier_order.txt"),
};

/// `1` rewrites the debt list shrink-only (seeds it when it is header-only) instead of judging.
const DEBT_WRITE: &str = "QUENCH_DEBT_WRITE";

impl Suite {
    /// The header a seeded debt list starts with.
    fn default_header(&self) -> String {
        format!(
            "# {} (quench-gate step `{}`; reads {} and {}).\n\
# `<bench> <mode> <score|rss> <value>`: a bench and mode that misses its target, with the value recorded when it missed.\n\
# `ir <bench> <ceiling>`: the no-jit instruction ceiling of a bench.\n\
# Shrink-only: an unlisted miss fails the step, a listed entry that meets its target fails it too (\"remove it\"),\n\
# and a listed value that got worse fails as a regression (3% for score and RSS, 1% for Ir).\n\
# Seeded by `QUENCH_DEBT_WRITE=1 quench-gate --only {}` on a finished sweep. Never add a line by hand.\n",
            self.title, self.step, self.sweep_variable, self.comparators_variable, self.step
        )
    }
}
const DONE: &str = "DONE";
const FAIL: &str = "FAIL";
/// The RSS a run prints when it printed none.
const UNMEASURED: &str = "?";
/// The three shipped modes (user, 2026-11-22): interpreter only, b-jit only, and the default (every
/// tier on), as `sweep3.sh` names them.
const MODES: [&str; 3] = ["no-jit", "b-jit", "default"];
const ENGINES: [&str; 4] = ["node", "bun", "node-jitless", "bun-nojit"];
const SCORE_TARGET: f64 = 1.5;
const RSS_TARGET: f64 = 0.5;
const SCORE_TOLERANCE: f64 = 0.03;
const RSS_TOLERANCE: f64 = 0.03;
const IR_TOLERANCE: f64 = 0.01;
/// The sort ranks of a reading and of a row (`Reading::rank`): a failure, a listed miss, a miss
/// with no peer, and ok.
const RANK_FAILURE: u8 = 0;
const RANK_DEBT: u8 = 1;
const RANK_NO_PEER: u8 = 2;
const RANK_OK: u8 = 3;

/// `(mode, bench)` -> Quench's run.
type Scores = BTreeMap<(String, String), Run>;
/// `(engine, bench)` -> the comparator's run.
type Comparators = BTreeMap<(String, String), Run>;
/// bench -> its no-jit instruction count (`None` when callgrind printed none).
type IrCounts = BTreeMap<String, Option<f64>>;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    /// `None` when the run FAILed.
    score: Option<f64>,
    /// Peak RSS in KB; `None` when none was printed.
    rss: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Metric {
    Score,
    Rss,
}

impl Metric {
    fn name(self) -> &'static str {
        match self {
            Self::Score => "score",
            Self::Rss => "rss",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "score" => Some(Self::Score),
            "rss" => Some(Self::Rss),
            _ => None,
        }
    }
}

/// The debt list: what misses, and the ceilings.
#[derive(Debug, Default, PartialEq)]
struct Debt {
    /// `(bench, mode, metric)` -> the value recorded when it missed.
    misses: BTreeMap<(String, String, Metric), f64>,
    /// bench -> the Ir ceiling.
    ceilings: BTreeMap<String, f64>,
}

/// How one metric (or the Ir count) of a row reads.
struct Reading {
    /// The failure it adds, if any.
    failure: Option<String>,
    /// Its word in the report.
    word: &'static str,
    /// Sort key of the row: 0 for a failure, 1 for a listed miss, 2 without a peer, 3 for ok.
    rank: u8,
    /// The current value when it misses, which a debt line records.
    miss: Option<f64>,
    /// Whether it meets its target while the list still holds it (the "remove it" case).
    met: bool,
}

impl Reading {
    fn hard(failure: String, word: &'static str) -> Self {
        Self {
            failure: Some(failure),
            word,
            rank: RANK_FAILURE,
            miss: None,
            met: false,
        }
    }
}

/// One (bench, mode) row of the report.
struct Row {
    bench: String,
    mode: String,
    score: Option<f64>,
    best_peer: Option<(&'static str, f64)>,
    score_ratio: Option<f64>,
    rss_ratio: Option<f64>,
    ir: Option<f64>,
    verdict: String,
    rank: u8,
}

struct Judgement {
    rows: Vec<Row>,
    failures: Vec<String>,
    /// The misses as they stand now, for `QUENCH_DEBT_WRITE`.
    misses: BTreeMap<(String, String, Metric), f64>,
    /// The listed entries that meet their target now, for `QUENCH_DEBT_WRITE`.
    met: BTreeSet<(String, String, Metric)>,
}

/// The peers a mode is held against: the interpreter modes against the jitless engines, the JIT
/// modes against the engines with their JIT.
fn peers(suite: &Suite, mode: &str) -> [&'static str; 2] {
    match mode {
        "no-jit" if suite.jitless_peers => ["node-jitless", "bun-nojit"],
        _ => ["node", "bun"],
    }
}

/// Whether a value misses its target: a score below 1.5 x its peer, an RSS above 0.5 x its peer.
fn missed(metric: Metric, ratio: f64) -> bool {
    match metric {
        Metric::Score => ratio < SCORE_TARGET,
        Metric::Rss => ratio > RSS_TARGET,
    }
}

/// Whether a listed miss got worse than its recorded value, past the tolerance.
fn worse(metric: Metric, current: f64, recorded: f64) -> bool {
    match metric {
        Metric::Score => current < recorded * (1.0 - SCORE_TOLERANCE),
        Metric::Rss => current > recorded * (1.0 + RSS_TOLERANCE),
    }
}

fn listed(debt: &Debt, bench: &str, mode: &str, metric: Metric) -> Option<f64> {
    debt.misses
        .get(&(bench.to_owned(), mode.to_owned(), metric))
        .copied()
}

/// One metric against its peers. `missed` is `None` when there is no peer to judge it against.
fn judge_metric(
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
        (None, _) => Reading {
            failure: None,
            word: "no peer",
            rank: RANK_NO_PEER,
            miss: None,
            met: false,
        },
        (Some(false), None) => Reading {
            failure: None,
            word: "ok",
            rank: RANK_OK,
            miss: None,
            met: false,
        },
        (Some(false), Some(_)) => Reading {
            failure: Some(format!(
                "{name}: {current} meets its target; remove it from {debt_file}"
            )),
            word: "remove it",
            rank: RANK_FAILURE,
            miss: None,
            met: true,
        },
        (Some(true), None) => Reading {
            failure: Some(format!(
                "{name}: {current} misses its target and is not listed in {debt_file}"
            )),
            word: "NEW MISS",
            rank: RANK_FAILURE,
            miss: Some(current),
            met: false,
        },
        (Some(true), Some(recorded)) if worse(metric, current, recorded) => Reading {
            failure: Some(format!(
                "{name}: {current} is worse than the recorded {recorded}"
            )),
            word: "REGRESSED",
            rank: RANK_FAILURE,
            miss: Some(current),
            met: false,
        },
        (Some(true), Some(_)) => Reading {
            failure: None,
            word: "debt",
            rank: RANK_DEBT,
            miss: Some(current),
            met: false,
        },
    }
}

/// The Ir count of a bench against its ceiling.
fn judge_ir(debt_file: &str, bench: &str, measured: Option<f64>, ceiling: Option<f64>) -> Reading {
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
fn judge(
    suite: &Suite,
    scores: &Scores,
    ir: &IrCounts,
    comparators: &Comparators,
    debt: &Debt,
) -> Judgement {
    let debt_file = suite.debt;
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
    failures.extend(stale(debt, scores, ir, debt_file));
    // Worst first: failures, then listed misses, then rows without a peer, then ok; within a rank,
    // the lowest score ratio first.
    let worst = |row: &Row| row.score_ratio.unwrap_or(f64::NEG_INFINITY);
    rows.sort_by(|a, b| {
        a.rank
            .cmp(&b.rank)
            .then_with(|| worst(a).total_cmp(&worst(b)))
    });
    Judgement {
        rows,
        failures,
        misses,
        met,
    }
}

/// The entries of the debt list this sweep did not measure: they are stale, and the list must drop them.
fn stale(debt: &Debt, scores: &Scores, ir: &IrCounts, debt_file: &str) -> Vec<String> {
    let mut failures = Vec::new();
    for (bench, mode, metric) in debt.misses.keys() {
        if !scores.contains_key(&(mode.clone(), bench.clone())) {
            failures.push(format!(
                "{bench} {mode} {}: not measured in this sweep; remove it from {debt_file}",
                metric.name()
            ));
        }
    }
    for bench in debt.ceilings.keys() {
        if !ir.contains_key(bench) {
            failures.push(format!(
                "ir {bench}: not measured in this sweep; remove it from {debt_file}"
            ));
        }
    }
    failures
}

/// One bench in one mode: its row against its peers (the best score, the lowest RSS), and the
/// reading of each judged metric (score, RSS, and the Ir count in no-jit).
fn judge_bench(
    suite: &Suite,
    debt: &Debt,
    ir: &IrCounts,
    comparators: &Comparators,
    mode: &str,
    bench: &str,
    quench: &Run,
) -> (Row, Vec<(&'static str, Reading)>) {
    // A comparator that FAILed is skipped, for both its score and its RSS.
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
    let score_ratio = quench
        .score
        .zip(best)
        .map(|(score, (_, peer))| score / peer);
    let rss_ratio = quench.rss.zip(best_rss).map(|(rss, peer)| rss / peer);

    let score = match quench.score {
        None => Reading::hard(format!("{bench} {mode}: Quench FAILed"), "FAIL"),
        Some(value) => judge_metric(
            suite.debt,
            bench,
            mode,
            Metric::Score,
            value,
            score_ratio.map(|ratio| missed(Metric::Score, ratio)),
            listed(debt, bench, mode, Metric::Score),
        ),
    };
    let rss = match quench.rss {
        None => Reading::hard(format!("{bench} {mode}: no peak RSS printed"), "no RSS"),
        Some(value) => judge_metric(
            suite.debt,
            bench,
            mode,
            Metric::Rss,
            value,
            rss_ratio.map(|ratio| missed(Metric::Rss, ratio)),
            listed(debt, bench, mode, Metric::Rss),
        ),
    };
    let mut readings = vec![("score", score), ("rss", rss)];
    let ir_count = if mode == "no-jit" {
        ir.get(bench).copied().flatten()
    } else {
        None
    };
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
    let row = Row {
        bench: bench.to_owned(),
        mode: mode.to_owned(),
        score: quench.score,
        best_peer: best,
        score_ratio,
        rss_ratio,
        ir: ir_count,
        verdict: readings
            .iter()
            .map(|(label, reading)| format!("{label} {}", reading.word))
            .collect::<Vec<_>>()
            .join(", "),
        rank: readings
            .iter()
            .map(|(_, reading)| reading.rank)
            .min()
            .unwrap_or(RANK_OK),
    };
    (row, readings)
}

fn ratio(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_owned(), |ratio| format!("{ratio:.2}x"))
}

fn table(rows: &[Row]) -> String {
    let head = format!(
        "{:<18}{:<11}{:>9}  {:<18}{:>9}{:>9}{:>13}  {}",
        "bench", "mode", "quench", "best peer", "score x", "rss x", "ir", "verdict"
    );
    let lines = rows.iter().map(|row| {
        let score = row
            .score
            .map_or_else(|| FAIL.to_owned(), |score| score.to_string());
        let peer = row.best_peer.map_or_else(
            || "-".to_owned(),
            |(engine, score)| format!("{engine} {score}"),
        );
        let ir = row
            .ir
            .map_or_else(|| "-".to_owned(), |ir| format!("{ir:.0}"));
        format!(
            "{:<18}{:<11}{:>9}  {:<18}{:>9}{:>9}{:>13}  {}",
            row.bench,
            row.mode,
            score,
            peer,
            ratio(row.score_ratio),
            ratio(row.rss_ratio),
            ir,
            row.verdict
        )
    });
    std::iter::once(head)
        .chain(lines)
        .collect::<Vec<_>>()
        .join("\n")
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

/// The sweep and comparator paths from their variables; both must be set.
fn inputs(
    suite: &Suite,
    sweep: Option<OsString>,
    comparators: Option<OsString>,
) -> Result<(PathBuf, PathBuf), String> {
    match (sweep, comparators) {
        (Some(sweep), Some(comparators)) => Ok((PathBuf::from(sweep), PathBuf::from(comparators))),
        _ => Err(format!(
            "{} needs a finished sweep: set {} and {}\nto leave the step out, run with --quick or --only <other step>",
            suite.step, suite.sweep_variable, suite.comparators_variable
        )),
    }
}

/// The verdict of a judgement: its failures first, then the summary and the table.
fn verdict_of(suite: &Suite, judgement: &Judgement, table: &str, note: &str) -> Verdict {
    let summary = format!(
        "{note}: {} rows, {} failures (debt list {})",
        judgement.rows.len(),
        judgement.failures.len(),
        suite.debt
    );
    if judgement.failures.is_empty() {
        return Ok(format!("{summary}\n{table}"));
    }
    Err(format!(
        "{}\n\n{summary}\n{table}",
        judgement.failures.join("\n")
    ))
}

/// The `js3-budgets` step.
pub fn run_js3(config: &Config) -> Verdict {
    run(config, &JS3)
}

/// The `ds-budgets` step.
pub fn run_ds(config: &Config) -> Verdict {
    run(config, &DS)
}

fn run(config: &Config, suite: &Suite) -> Verdict {
    let order = match suite.order {
        Some(file) => Some(order(
            config,
            suite.step,
            file,
            &env::var_os(suite.sweep_variable)
                .map(PathBuf::from)
                .unwrap_or_default(),
        )?),
        None => None,
    };
    let scores = budgets(config, suite);
    match (scores, order) {
        (Ok(scores), None) => Ok(scores),
        (Ok(scores), Some(Ok(order))) => Ok(format!("{scores}\n{order}")),
        (Err(scores), Some(Ok(order) | Err(order))) => Err(format!("{scores}\n{order}")),
        (Ok(scores), Some(Err(order))) => Err(format!("{order}\n\n{scores}")),
        (Err(scores), None) => Err(scores),
    }
}

/// The tier order of the suite's sweep against its debt list (`suite_order`), shrink-only under
/// `QUENCH_DEBT_WRITE=1` like the score list. The outer error is an input error.
fn order(config: &Config, step: &str, file: &str, sweep: &Path) -> Result<Verdict, String> {
    let cells =
        suite_order::parse_cells(&finished(&read(&sweep.join("order.txt"))?, "order.txt")?)?;
    let path = config.root.join(file);
    let write = env::var(DEBT_WRITE).as_deref() == Ok("1");
    let before = match read(&path) {
        Ok(text) => text,
        Err(_) if write => String::new(),
        Err(error) => {
            return Err(format!(
                "{error}; seed it with {DEBT_WRITE}=1 on a finished sweep"
            ));
        }
    };
    let recorded = suite_order::parse_debt(file, &before)?;
    let mut judged = suite_order::judge(file, &cells, &recorded);
    if write {
        let next = suite_order::shrink(&recorded, &judged);
        let head = if before.is_empty() {
            suite_order::default_header(step)
        } else {
            header(&before)
        };
        let text = suite_order::render_debt(&head, &next);
        if text != before {
            fs::write(&path, &text).map_err(|error| format!("{}: {error}", path.display()))?;
        }
        judged = suite_order::judge(file, &cells, &next);
    }
    Ok(if judged.failures.is_empty() {
        Ok(judged.report)
    } else {
        Err(format!("{}\n{}", judged.failures.join("\n"), judged.report))
    })
}

fn budgets(config: &Config, suite: &Suite) -> Verdict {
    let (sweep, comparators) = inputs(
        suite,
        env::var_os(suite.sweep_variable),
        env::var_os(suite.comparators_variable),
    )?;
    let scores = parse_sweep_scores(&read(&sweep.join("score.txt"))?)?;
    let ir = parse_ir(&read(&sweep.join("ir.txt"))?)?;
    let comparators = parse_comparators(&read(&comparators)?)?;

    let debt_path = config.root.join(suite.debt);
    let write = env::var(DEBT_WRITE).as_deref() == Ok("1");
    let before = match read(&debt_path) {
        Ok(text) => text,
        Err(_) if write => String::new(),
        Err(error) => {
            return Err(format!(
                "{error}; seed it with {DEBT_WRITE}=1 on a finished sweep"
            ));
        }
    };
    let recorded = parse_debt(suite, &before)?;
    let judgement = judge(suite, &scores, &ir, &comparators, &recorded);
    if !write {
        return verdict_of(suite, &judgement, &table(&judgement.rows), suite.title);
    }

    let next = shrink::shrink(&recorded, &judgement, &ir);
    let head = if before.is_empty() {
        suite.default_header()
    } else {
        header(&before)
    };
    let text = render_debt(&head, &next);
    if text != before {
        fs::write(&debt_path, &text)
            .map_err(|error| format!("{}: {error}", debt_path.display()))?;
    }
    // The written list is judged too: a miss it still does not hold fails the write.
    let rewritten = judge(suite, &scores, &ir, &comparators, &next);
    let note = format!(
        "wrote {} (shrink-only): {} misses, {} ceilings",
        suite.debt,
        next.misses.len(),
        next.ceilings.len()
    );
    verdict_of(suite, &rewritten, &table(&rewritten.rows), &note)
}
