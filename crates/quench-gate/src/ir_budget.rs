//! Step: every language primitive has an instruction budget. Each op of
//! `quench-bench/primitives/ops.js` runs under the interpreter in one callgrind process, between
//! profiling marks (`process.__irMark`, `QUENCH_DEV=ir-mark`, `--dump-before=quench_ir_mark`), so
//! its instructions per loop iteration are exact: (Ir(2n) - Ir(n)) / n, with start-up, warm-up and
//! per-call costs cancelled. `crates/quench-tier-corpus/ir_budget.txt` holds, per op, the C
//! twin's count (`ops.c`), the budget (C parity: max(C + 1, 1.25x C)) and the ceiling: the
//! measured count that may not grow. A drop lowers the ceiling; a count at or under its budget
//! makes the budget the ceiling. Ops over budget are the debt the report ranks.
//!
//! Each op's count is also split by function (callgrind's self cost per symbol, differenced the
//! same way), so a count names the handlers it is made of. A passing interpreter run records the
//! split in `ir_budget_handlers.txt`; an op that grows is reported with the handlers that grew
//! against that record, and the report ranks handlers by their instructions summed over all ops.
//!
//! The default run (`QUENCH_IR_BUDGET_MODE=tiers`) measures every op in the three modes Quench
//! ships (user, 2026-11-22): `--no-jit` (interpreter only), `--b-jit` (b-jit only) and the default
//! (no flag: interpreter, b-jit and u-jit as tiers), and fails the step on either fault:
//! - mode order: no-jit >= b-jit >= default, beyond the same-count tolerance. A mode that costs
//!   more than the one below it is an inversion.
//! - the design target: the default mode within its budget, C parity: max(C + 1, 1.25x C), and
//!   no costlier than Node JIT, on every op. The default mode is the headline: a forced `--u-jit`
//!   run is not what users run, so it never decides the gate (TOD-2068 flaw 9).
//! The interpreter's budget is checked too. Each b-jit inversion is held by `tier_inversions.txt`,
//! each default inversion by `tier_inversions_default.txt`, each default count past its budget by
//! `default_over_budget.txt`, past Node JIT by `default_over_node_jit.txt`, and each interpreter
//! count past its budget by `interpreter_over_budget.txt`. These are shrink-only debt lists: an unlisted fault
//! fails the step, and a listed entry that no longer faults fails it too ("remove it").
//! `QUENCH_DEBT_WRITE=1` on a full run only shrinks a list: entries that no longer fault are
//! removed, and an empty (header-only) list is seeded with the faults measured now. A new fault
//! still fails; nothing is added to a list that has entries.
//!
//! The C floor (`ir_floor`, `crates/quench-tier-corpus/ir_floor.txt`): C-shaped code runs as C.
//! The interpreter may add to the C twin only a dispatch and decode allowance per record it
//! dispatches, and the records per op only shrink; a full run also ratchets the b-jit and default
//! ceilings toward their budgets, C parity: max(C + 1, 1.25x C) (`QUENCH_IR_BUDGET_TIERS=off` skips the ceilings).
//! Every row above its floor names the thread that owns its largest handler.
//!
//! The tiers run also holds every staged row to its C twin (`c_bound`, S1.17): default <= 3C + 6,
//! held by the shrink-only `c_bound_allowance.txt`.
//!
//! Alone: `quench-gate --only ir-budget`. `QUENCH_IR_BUDGET_OPS=a,b` measures only those ops.
//! `QUENCH_IR_BUDGET_MODE=no-jit` runs the interpreter alone (its ceilings, floor and debt, with
//! no tier verdict); `b-jit`, `default` or `u-jit` (a diagnostic only) measures one mode against the
//! same budgets without touching the ceilings, which hold for the interpreter.

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::Path,
};

use crate::{
    build::NODE, c_bound, config::Config, ir_floor, op_budget, process, step::Verdict,
    tiers::INTERPRETER,
};

use callgrind::{Split, dumps, split};
use debt::{debt_write, hold_debt};
use measure::*;
use modes::*;
use report::*;
use tier_faults::tiers;

mod callgrind;
mod debt;
mod measure;
mod modes;
mod report;
#[cfg(test)]
mod tests;
mod tier_faults;

const BUDGETS: &str = "crates/quench-tier-corpus/ir_budget.txt";
const HANDLERS: &str = "crates/quench-tier-corpus/ir_budget_handlers.txt";
/// The shrink-only debt lists: each op whose b-jit count is past no-jit's (`op b-jit`), each op
/// whose default count is past b-jit's (`op default`), each default count past its budget, each
/// interpreter count past its budget.
const TIER_INVERSIONS: &str = "crates/quench-tier-corpus/tier_inversions.txt";
const DEFAULT_INVERSIONS: &str = "crates/quench-tier-corpus/tier_inversions_default.txt";
const DEFAULT_OVER: &str = "crates/quench-tier-corpus/default_over_budget.txt";
const INTERPRETER_OVER: &str = "crates/quench-tier-corpus/interpreter_over_budget.txt";
/// Node's optimizing JIT (TurboFan, node 22, after warm-up) per op, in the same Ir per iteration:
/// the default mode must cost no more (user goal 2026-11-21: beat Node and Bun JIT, as a projection of
/// the interpreter). `op count` per line.
const NODE_JIT: &str = "crates/quench-tier-corpus/node_jit.txt";
/// The shrink-only debt list of ops whose default-mode count is past Node JIT's.
const DEFAULT_OVER_NODE: &str = "crates/quench-tier-corpus/default_over_node_jit.txt";
/// The shipped mode: no tier flag, every tier on.
const DEFAULT: &str = "default";
/// `1` rewrites the debt lists from the measured values instead of failing on them (a full run).
const DEBT_WRITE: &str = "QUENCH_DEBT_WRITE";
/// A handler share under this many instructions per iteration is left out of the split.
const SHARE_FLOOR: f64 = 0.5;
/// Handlers the report's ranking lists.
const RANKED: usize = 30;
const RUNNER: &str = "quench-bench/primitives/ir_budget.cjs";
/// Iterations of the shorter measured run; the longer runs twice as many.
const ITERATIONS: u64 = 20_000;
const MARK: &str = "quench_ir_mark";
/// Marks per measured pair: around op(n), then around op(2n), each run after a collection (`gc()`).
const MARKS_PER_PAIR: usize = 4;
/// Pairs per op. The JIT tiers measure two: a compile can land inside one window (a promotion at
/// a doubling of completions, a retire and recompile), and a window holding a compile inflates
/// that window alone. Each length takes its smaller window, so op(n) holding a compile no longer
/// gives a negative count (k03_call_add b-jit -1608, v_throw_catch b-jit -2846 at 240164ca2f).
fn pairs(mode: &str) -> usize {
    if mode == INTERPRETER { 1 } else { JIT_PAIRS }
}
/// Whether each measured run starts from a collected heap (`--expose-gc`, the runner's
/// `collect`), so an op's window never pays for a sweep of garbage an earlier op left
/// (k_str_build gained a string sweep when alloc_* ops were added before it). The GC
/// lane-cache fix (18bf724a3b) made `gc()` safe here.
const COLLECT: bool = true;
const OPS_VARIABLE: &str = "QUENCH_IR_BUDGET_OPS";
const MODE_VARIABLE: &str = "QUENCH_IR_BUDGET_MODE";
/// The default mode: a full run measures every op under all three tiers.
const TIERS: &str = "tiers";
/// JIT tiers measure this many pairs per op (see `pairs`).
const JIT_PAIRS: usize = 2;
/// Each pair's windows (`MARKS_PER_PAIR` marks, so dump k holds the counts from mark k-1 to mark
/// k): op(n) is the window after the first mark, op(2n) the window after the third.
const SHORT_WINDOW: usize = 1;
const LONG_WINDOW: usize = 3;
/// Columns of a budget row after the op's name: the C twin's count, the budget, the ceiling.
const C_COLUMN: usize = 1;
const BUDGET_COLUMN: usize = 2;
const CEILING_COLUMN: usize = 3;
/// Fields of a recorded split line: op, share, handler.
const SPLIT_FIELDS: usize = 3;
/// The scale a ratcheted ceiling rounds up to: one decimal place.
const CEILING_SCALE: f64 = 10.0;
/// Bytes in the `::` that separates a callgrind symbol's path segments.
const PATH_SEPARATOR_LEN: usize = 2;
/// Handlers each op's row of the report names.
const TOP_HANDLERS: usize = 3;
/// The tiers an op is measured under: no-jit, b-jit, default.
const TIER_COUNT: usize = 3;
const LINE_PREFIX: &str = "IRBUDGET ";
/// A count within this many instructions per iteration of its ceiling is the same count...
pub(crate) const SAME_COUNT: f64 = 0.5;
/// ...or within this fraction of it: ops that run library code (`parseInt`, string builders)
/// drift by an instruction or so with code layout, which is not a regression.
const SAME_FRACTION: f64 = 0.001;

/// The count difference that still counts as the same at `ceiling`.
pub(crate) fn tolerance(ceiling: f64) -> f64 {
    SAME_COUNT.max(ceiling * SAME_FRACTION)
}

/// One op's row in the budget file.
#[derive(Clone, Copy)]
struct Row {
    c: f64,
    budget: f64,
    ceiling: Option<f64>,
}

fn parse(text: &str) -> BTreeMap<String, Row> {
    let rows = text
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split_whitespace().collect::<Vec<_>>());
    rows.filter_map(|fields| {
        let number = |index: usize| {
            fields
                .get(index)
                .and_then(|field| field.parse::<f64>().ok())
        };
        Some((
            (*fields.first()?).to_owned(),
            Row {
                c: number(C_COLUMN)?,
                budget: number(BUDGET_COLUMN)?,
                ceiling: number(CEILING_COLUMN),
            },
        ))
    })
    .collect()
}

fn header(text: &str) -> String {
    text.lines()
        .take_while(|line| line.starts_with('#'))
        .map(|line| format!("{line}\n"))
        .collect()
}

fn render(header: &str, rows: &BTreeMap<String, Row>) -> String {
    let body: String = rows
        .iter()
        .map(|(name, row)| match row.ceiling {
            Some(ceiling) => format!("{name} {} {} {}\n", row.c, row.budget, ceiling),
            None => format!("{name} {} {}\n", row.c, row.budget),
        })
        .collect();
    format!("{header}{body}")
}

/// One op as measured: its count per iteration, that count split by function, and the records
/// the interpreter dispatched per iteration.
type Measured = (String, f64, Split, f64);

/// Ratchets the ceilings to `measured`; returns the ops that grew past theirs.
fn ratchet(
    config: &Config,
    measured: &[Measured],
    rows: &mut BTreeMap<String, Row>,
    recorded: &BTreeMap<String, BTreeMap<String, f64>>,
    every_op: bool,
) -> Vec<String> {
    let mut grown = Vec::new();
    for (name, count, split, _) in measured {
        let Some(row) = rows.get_mut(name) else {
            grown.push(format!("{name}: no budget row in {BUDGETS}"));
            continue;
        };
        let floor = (count * CEILING_SCALE).ceil() / CEILING_SCALE;
        match row.ceiling {
            Some(ceiling) if *count > ceiling + tolerance(ceiling) => grown.push(format!(
                "{name}: {count:.1} Ir/iter, ceiling {ceiling}; {} -> {}",
                grown_handlers(split, recorded.get(name)),
                ir_floor::owner(&most_grown(split, recorded.get(name)))
            )),
            // Only a run of every op lowers a ceiling: an op measured alone can run other handler
            // forms (a call site's binding is resolved differently) and count fewer.
            Some(ceiling) if *count + SAME_COUNT < ceiling && every_op => {
                row.ceiling = Some(floor.max(row.budget.min(ceiling)))
            }
            Some(_) => {}
            None if config.record => row.ceiling = Some(floor.max(row.budget)),
            None => grown.push(format!(
                "{name}: {count:.1} Ir/iter, no ceiling recorded (--record)"
            )),
        }
    }
    grown
}

/// Each op's C twin count (`ir_budget.txt`, column C).
fn c_counts(rows: &BTreeMap<String, Row>) -> BTreeMap<String, f64> {
    rows.iter()
        .map(|(name, row)| (name.clone(), row.c))
        .collect()
}

/// Each op's C twin count as the checked-in budget file holds it (the ir-predict step's join).
pub fn checked_in_c_counts(config: &Config) -> Result<BTreeMap<String, f64>, String> {
    let text = fs::read_to_string(config.root.join(BUDGETS))
        .map_err(|error| format!("{BUDGETS}: {error}"))?;
    Ok(c_counts(&parse(&text)))
}

/// Whether a run of every op ratchets the JIT ceilings too (on unless `QUENCH_IR_BUDGET_TIERS=off`).
const TIERS_VARIABLE: &str = "QUENCH_IR_BUDGET_TIERS";

/// The C floor (`ir_floor`): the interpreter's waste above C + dispatch and its records ratchet.
/// With the JIT runs (`jit`: b-jit, default) on a run of every op, their ceilings ratchet too.
/// Returns the report, the rows that grew, and the floor file's text before and its rows after,
/// which the caller writes only on a passing run.
fn c_floor(
    config: &Config,
    ops: &[String],
    measured: &[Measured],
    jit: Option<[&[Measured]; 2]>,
    rows: &BTreeMap<String, Row>,
) -> (
    String,
    Vec<String>,
    String,
    BTreeMap<String, ir_floor::Floor>,
) {
    let (before, mut floors) = ir_floor::read(config);
    let c = c_counts(rows);
    let budgets = budgets_of(rows);
    let interpreted = interpreted_ops(measured);
    let (mut report, mut grown) =
        ir_floor::interpreter(&interpreted, &c, &mut floors, ops.is_empty());
    if let Some(jit) =
        jit.filter(|_| ops.is_empty() && env::var(TIERS_VARIABLE).as_deref() != Ok("off"))
    {
        for (index, (mode, tier)) in ["--b-jit", DEFAULT].into_iter().zip(jit).enumerate() {
            let shares: Vec<(String, f64, &[(String, f64)])> = tier
                .iter()
                .map(|(name, count, split, _)| (name.clone(), *count, split.as_slice()))
                .collect();
            let (table, tier_grown) =
                ir_floor::jit(index, mode, &shares, &c, &budgets, &mut floors, true);
            report = format!("{report}\n\n{table}");
            grown.extend(tier_grown);
        }
    }
    (report, grown, before, floors)
}

/// Each row's budget by its name.
fn budgets_of(rows: &BTreeMap<String, Row>) -> BTreeMap<String, f64> {
    rows.iter()
        .map(|(name, row)| (name.clone(), row.budget))
        .collect()
}

/// The measured ops as the floor's interpreter rows, borrowing them.
fn interpreted_ops(measured: &[Measured]) -> Vec<ir_floor::Op<'_>> {
    measured
        .iter()
        .map(|(name, count, split, records)| ir_floor::Op {
            name,
            count: *count,
            split,
            records: *records,
        })
        .collect()
}

/// The verdict of a full run (`tiered`: all three tiers, else the interpreter alone), with nothing
/// written yet: the ratchet, floors, debt lists and budgets all judged.
struct Judged {
    measured: Vec<Measured>,
    /// The failures; a run with any records nothing.
    grown: Vec<String>,
    report: String,
    /// Ops over their budget under the interpreter.
    over: usize,
    floors_before: String,
    floors: BTreeMap<String, ir_floor::Floor>,
}

fn judge_full(
    config: &Config,
    ops: &[String],
    tiered: bool,
    rows: &mut BTreeMap<String, Row>,
    recorded: &BTreeMap<String, BTreeMap<String, f64>>,
) -> Result<Judged, String> {
    let (measured, baseline, optimized) = measure_modes(config, ops, tiered)?;
    let (tier_failures, tier_report) = tier_verdicts(
        config,
        ops,
        tiered,
        rows,
        [
            measured.as_slice(),
            baseline.as_slice(),
            optimized.as_slice(),
        ],
    )?;
    let over_budget = over_budget_ops(&measured, rows);
    let mut grown = ratchet(config, &measured, rows, recorded, ops.is_empty());
    let (floor_report, floor_grown, floors_before, floors) = c_floor(
        config,
        ops,
        &measured,
        tiered.then_some([baseline.as_slice(), optimized.as_slice()]),
        rows,
    );
    grown.extend(tier_failures);
    grown.extend(floor_grown);
    let (budget_failures, op_report) = budget_verdicts(
        config,
        ops,
        [&measured, &baseline, &optimized],
        &over_budget,
    )?;
    grown.extend(budget_failures);
    let report = judge_report(
        &measured,
        rows,
        &floor_report,
        tiered.then_some(tier_report.as_str()),
        &op_report,
    );
    Ok(Judged {
        over: over_budget.len(),
        measured,
        grown,
        report,
        floors_before,
        floors,
    })
}

/// The interpreter over-budget debt and the per-op budget failures, with the op budget report.
fn budget_verdicts(
    config: &Config,
    ops: &[String],
    runs: [&Vec<Measured>; 3],
    over_budget: &BTreeSet<String>,
) -> Result<(Vec<String>, String), String> {
    let measured_names: BTreeSet<String> = runs[0].iter().map(|(name, ..)| name.clone()).collect();
    let mut failures = hold_debt(
        config,
        INTERPRETER_OVER,
        over_budget,
        &measured_names,
        debt_write(ops),
    )?;
    let (op_failures, op_report) = op_budgets(
        config,
        ops,
        [runs[0].as_slice(), runs[1].as_slice(), runs[2].as_slice()],
    )?;
    failures.extend(op_failures);
    Ok((failures, op_report))
}

/// The interpreter counts of `ops`, and their tier counts too when `tiered`.
fn measure_modes(
    config: &Config,
    ops: &[String],
    tiered: bool,
) -> Result<(Vec<Measured>, Vec<Measured>, Vec<Measured>), String> {
    let measured = measure(config, INTERPRETER, ops)?;
    let (baseline, optimized) = if tiered {
        (
            measure(config, "--b-jit", ops)?,
            measure(config, DEFAULT, ops)?,
        )
    } else {
        (Vec::new(), Vec::new())
    };
    Ok((measured, baseline, optimized))
}

/// The tier failures and report, when the ops are measured under the tiers.
fn tier_verdicts(
    config: &Config,
    ops: &[String],
    tiered: bool,
    rows: &BTreeMap<String, Row>,
    runs: [&[Measured]; 3],
) -> Result<(Vec<String>, String), String> {
    if !tiered {
        return Ok((Vec::new(), String::new()));
    }
    tiers(config, ops, rows, runs)
}

/// The ops over their interpreter budget.
fn over_budget_ops(measured: &[Measured], rows: &BTreeMap<String, Row>) -> BTreeSet<String> {
    measured
        .iter()
        .filter(|(name, count, _, _)| {
            rows.get(name)
                .is_some_and(|row| *count > row.budget + SAME_COUNT)
        })
        .map(|(name, ..)| name.clone())
        .collect()
}

/// The judged report: the measured table and floors, the tier report when tiered, then the op budgets.
fn judge_report(
    measured: &[Measured],
    rows: &BTreeMap<String, Row>,
    floor_report: &str,
    tier_report: Option<&str>,
    op_report: &str,
) -> String {
    let mut report = format!("{}\n\n{floor_report}", measured_report(measured, rows));
    if let Some(tier_report) = tier_report {
        report = format!("{report}\n\n{tier_report}");
    }
    format!("{report}\n\n{op_report}")
}

/// The step. The default (`tiers`) measures every op under all three tiers and fails on a tier
/// inversion or a default-mode count past its budget or Node JIT that its debt list does not hold, as well as on the
/// interpreter's ceilings, floor and budget debt. `no-jit` runs the interpreter alone; `b-jit`, `default`
/// and `u-jit` (diagnostic) report one mode against the budgets.
pub fn run(config: &Config) -> Verdict {
    let path = config.root.join(BUDGETS);
    let before =
        fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut rows = parse(&before);
    let handlers_path = config.root.join(HANDLERS);
    let handlers_before = fs::read_to_string(&handlers_path).unwrap_or_default();
    let mut recorded = parse_splits(&handlers_before);
    let ops = ops_from_env();
    let mode = env::var(MODE_VARIABLE).unwrap_or_else(|_| TIERS.to_owned());
    if let Some(verdict) = other_mode(config, &mode, &ops, &rows) {
        return verdict;
    }
    let Judged {
        measured,
        grown,
        report,
        over,
        floors_before,
        floors,
    } = judge_full(config, &ops, mode == TIERS, &mut rows, &recorded)?;
    // A failing run records nothing: a ceiling it lowered would hide the trade it made.
    if !grown.is_empty() {
        return Err(format!("{}\n\n{report}", grown.join("\n")));
    }
    ir_floor::write(config, &floors_before, &floors)?;
    write_budget_file(&path, &before, &rows)?;
    if !ops.is_empty() {
        return Ok(subset_summary(measured.len(), over, &report));
    }
    record_handlers(&handlers_path, &handlers_before, &mut recorded, &measured)?;
    Ok(format!(
        "{} ops within their Ir ceilings; {over} over budget\n{report}",
        measured.len()
    ))
}
