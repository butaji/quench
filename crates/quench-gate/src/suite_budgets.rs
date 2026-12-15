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

use crate::{
    config::Config,
    ledger::{LedgerMode, header},
    step::Verdict,
    suite_order,
};

use bench::judge_bench;
use judge::*;
use parse::{finished, parse_comparators, parse_debt, parse_ir, parse_sweep_scores, render_debt};
pub use report::run_js3;
use report::*;

mod bench;
mod judge;
mod parse;
mod report;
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

use crate::ratchet::DEBT_WRITE;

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

/// What this run may write to the debt lists: `QUENCH_DEBT_WRITE=1` shrinks them.
pub(crate) fn debt_mode() -> LedgerMode {
    if env::var(DEBT_WRITE).as_deref() == Ok("1") {
        LedgerMode::Record
    } else {
        LedgerMode::Hold
    }
}

/// The debt list at `path` and whether this run rewrites it (`QUENCH_DEBT_WRITE=1`): a missing
/// list is empty where the run writes it, and an input error otherwise.
fn recorded_debt(path: &Path) -> Result<(String, LedgerMode), String> {
    let mode = debt_mode();
    match read(path) {
        Ok(text) => Ok((text, mode)),
        Err(_) if mode != LedgerMode::Hold => Ok((String::new(), mode)),
        Err(error) => Err(format!(
            "{error}; seed it with {DEBT_WRITE}=1 on a finished sweep"
        )),
    }
}

/// The tier order of the suite's sweep against its debt list (`suite_order`), shrink-only under
/// `QUENCH_DEBT_WRITE=1` like the score list. The outer error is an input error.
fn order(config: &Config, step: &str, file: &str, sweep: &Path) -> Result<Verdict, String> {
    let cells =
        suite_order::parse_cells(&finished(&read(&sweep.join("order.txt"))?, "order.txt")?)?;
    let path = config.root.join(file);
    let (before, mode) = recorded_debt(&path)?;
    let recorded = suite_order::parse_debt(file, &before)?;
    let mut judged = suite_order::judge(file, &cells, &recorded);
    if mode != LedgerMode::Hold {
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
    let (before, mode) = recorded_debt(&debt_path)?;
    let recorded = parse_debt(suite, &before)?;
    let judgement = judge(suite, &scores, &ir, &comparators, &recorded);
    if mode == LedgerMode::Hold {
        return verdict_of(suite, &judgement, &table(&judgement.rows), suite.title);
    }

    let next = shrink::shrink(&recorded, &judgement, &ir);
    write_debt_file(&debt_path, &before, suite, &next)?;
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
