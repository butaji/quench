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
use tier_faults::tiers;

mod callgrind;
mod debt;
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

/// Instructions per iteration of each op, in `ops` order (every op of ops.js when empty). Each op
/// runs in its own callgrind process, `config.jobs` at a time: in one shared process a JIT op's
/// count depended on the ops before it (TOD-2178 at 1f3cf0c878: b-jit alone vs shared geomean
/// 1.075, 71 of 311 rows off by more than 5%; default v_nullish 20 alone, 466 shared), so the
/// tier-order verdicts and the measured tier costs followed run order, not the op.
fn measure(config: &Config, mode: &str, ops: &[String]) -> Result<Vec<Measured>, String> {
    let names = if ops.is_empty() {
        listed(config)?
    } else {
        ops.to_vec()
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<Option<Result<Measured, String>>>> =
        std::sync::Mutex::new((0..names.len()).map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..config.jobs.max(1) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(name) = names.get(index) else { break };
                    let one = measure_named(config, mode, name);
                    results.lock().unwrap()[index] = Some(one);
                }
            });
        }
    });
    results
        .into_inner()
        .unwrap()
        .into_iter()
        .map(|one| one.unwrap_or_else(|| Err("op not run".to_owned())))
        .collect()
}

/// Measures one op in its own scratch directory under the target dir.
fn measure_named(config: &Config, mode: &str, name: &String) -> Result<Measured, String> {
    let scratch = config
        .target
        .join("ir-budget")
        .join(format!("{}-{name}", mode.trim_start_matches('-')));
    measure_in(config, mode, std::slice::from_ref(name), &scratch).and_then(|mut measured| {
        measured
            .pop()
            .ok_or_else(|| format!("{name}: not measured"))
    })
}

/// Every op of ops.js, in its order (the runner's `--list`).
fn listed(config: &Config) -> Result<Vec<String>, String> {
    let run = process::run(
        config
            .command(config.binary(NODE)?)
            .arg("--no-jit")
            .arg(RUNNER)
            .arg("--list")
            .env("QUENCH_DEV", "ir-mark"),
    )?;
    let names: Vec<String> = run
        .stdout
        .lines()
        .filter_map(|line| line.strip_prefix(LINE_PREFIX))
        .map(str::to_owned)
        .collect();
    if run.success && !names.is_empty() {
        Ok(names)
    } else {
        Err(format!("{RUNNER} --list failed\n{}", run.excerpt()))
    }
}

/// Instructions per iteration of each op one runner process measured, in run order.
fn measure_in(
    config: &Config,
    mode: &str,
    ops: &[String],
    scratch: &Path,
) -> Result<Vec<Measured>, String> {
    let host = config.binary(NODE)?;
    let scratch = scratch.to_path_buf();
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&scratch).map_err(|error| format!("{}: {error}", scratch.display()))?;
    let mut command = config.command("valgrind");
    command
        .arg("--tool=callgrind")
        .arg(format!("--dump-before={MARK}"))
        .arg("--dump-instr=no")
        .arg(format!(
            "--callgrind-out-file={}",
            scratch.join("cg.out").display()
        ))
        // JIT tiers patch the code they emitted (call links, stubs): valgrind must see each write.
        .args((mode != INTERPRETER).then_some("--smc-check=all"))
        .arg(host)
        .args((mode != DEFAULT).then_some(mode))
        .args(COLLECT.then_some("--expose-gc"))
        .arg(RUNNER)
        .arg(ITERATIONS.to_string())
        .args(ops)
        .env(
            "QUENCH_DEV",
            if mode == INTERPRETER {
                "ir-mark"
            } else {
                "ir-mark,sync-compile"
            },
        )
        .env(
            "IRBUDGET_WARMUP",
            if mode == INTERPRETER { "3" } else { "12" },
        )
        .env("IRBUDGET_PAIRS", pairs(mode).to_string())
        .env("QUENCH_COMPILE_CACHE", "")
        .env("QUENCH_STARTUP_SNAPSHOT", "off")
        .env("XDG_CACHE_HOME", &scratch);
    let run = process::run(&mut command)?;
    let names: Vec<String> = run
        .stdout
        .lines()
        .filter_map(|line| line.strip_prefix(LINE_PREFIX))
        .map(str::to_owned)
        .collect();
    if !run.success || names.is_empty() {
        return Err(format!(
            "{RUNNER} failed under callgrind\n{}",
            run.excerpt()
        ));
    }
    let totals = dumps(&scratch)?;
    let _ = fs::remove_dir_all(&scratch);
    let marks = MARKS_PER_PAIR * pairs(mode);
    if totals.len() < names.len() * marks {
        return Err(format!(
            "{} callgrind dumps for {} ops; expected {} marks each",
            totals.len(),
            names.len(),
            marks
        ));
    }
    let measured = |index: usize| {
        // Dump k holds the counts from mark k-1 to mark k: per pair, op(n) then op(2n).
        let window = |offset: usize| {
            (0..pairs(mode))
                .map(|pair| &totals[index * marks + pair * MARKS_PER_PAIR + offset])
                .min_by_key(|dump| dump.total)
                .unwrap()
        };
        let (shorter, longer) = (window(SHORT_WINDOW), window(LONG_WINDOW));
        let records = (longer.entries as f64 - shorter.entries as f64) / ITERATIONS as f64;
        (
            (longer.total as f64 - shorter.total as f64) / ITERATIONS as f64,
            split(shorter, longer),
            records,
        )
    };
    Ok(names
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let (count, split, records) = measured(index);
            (name, count, split, records)
        })
        .collect())
}

/// One op as measured: its count per iteration, that count split by function, and the records
/// the interpreter dispatched per iteration.
type Measured = (String, f64, Split, f64);

/// The report: every measured op, worst budget ratio first, with its three largest handlers.
fn table(measured: &[Measured], rows: &BTreeMap<String, Row>) -> String {
    let mut lines: Vec<(f64, String)> = measured
        .iter()
        .filter_map(|(name, count, split, _)| {
            let row = rows.get(name)?;
            Some(table_line(name, *count, split, row))
        })
        .collect();
    lines.sort_by(|a, b| b.0.total_cmp(&a.0));
    let head = format!(
        "{:<16}{:>10}{:>8}{:>9}{:>7}{:>8}        {}",
        "op", "Ir/iter", "budget", "ceiling", "C", "vs C", "largest handlers"
    );
    std::iter::once(head)
        .chain(lines.into_iter().map(|(_, line)| line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// One op's row of the report, with its ratio to its budget (the sort key) and its top handlers.
fn table_line(name: &str, count: f64, split: &[(String, f64)], row: &Row) -> (f64, String) {
    let ceiling = row
        .ceiling
        .map_or_else(|| "-".to_owned(), |ceiling| format!("{ceiling:.1}"));
    let state = if count <= row.budget + SAME_COUNT {
        "ok  "
    } else {
        "over"
    };
    let top: Vec<String> = split
        .iter()
        .take(TOP_HANDLERS)
        .map(|(handler, share)| format!("{share:.0} {handler}"))
        .collect();
    (
        count / row.budget,
        format!(
            "{name:<16}{count:>10.1}{:>8.1}{ceiling:>9}{:>7.1}{:>7.1}x  {state}  {}",
            row.budget,
            row.c,
            count / row.c.max(1.0),
            top.join(", ")
        ),
    )
}

/// The handlers ranked by their instructions per iteration summed over every measured op: what
/// one cut in one handler buys across the primitives.
fn ranking(measured: &[Measured]) -> String {
    let mut totals: BTreeMap<&str, (f64, usize)> = BTreeMap::new();
    for (_, _, split, _) in measured {
        for (handler, share) in split {
            let entry = totals.entry(handler).or_default();
            entry.0 += share;
            entry.1 += 1;
        }
    }
    let mut ranked: Vec<_> = totals.into_iter().collect();
    ranked.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
    let lines = ranked
        .iter()
        .take(RANKED)
        .map(|(handler, (sum, ops))| format!("{sum:>8.1}{ops:>5}  {handler}"));
    std::iter::once(format!(
        "{:>8}{:>5}  handler (Ir/iter summed over ops, ops it runs in)",
        "Ir", "ops"
    ))
    .chain(lines)
    .collect::<Vec<_>>()
    .join("\n")
}

/// Name parts of the lane handlers that run only where a fast form missed: in steady state each
/// is waste (a site that never settles, a cache that never fills), whose budget is zero.
const SLOW_PATHS: [&str; 6] = ["_miss", "_refresh", "_slow", "deopt", "bail", "_general"];

/// The slow-path handlers (`SLOW_PATHS`) each op runs in steady state, largest first.
fn waste(measured: &[Measured]) -> String {
    let mut rows: Vec<(f64, String)> = measured
        .iter()
        .flat_map(|(op, _, split, _)| {
            split
                .iter()
                .filter(|(handler, share)| {
                    *share >= 1.0
                        && handler.starts_with("lane_")
                        && SLOW_PATHS.iter().any(|part| handler.contains(part))
                })
                .map(move |(handler, share)| (*share, format!("{share:>8.1}  {op:<16}{handler}")))
        })
        .collect();
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    let head = format!(
        "{:>8}  {:<16}{}",
        "Ir", "op", "slow path run in steady state (zero budget)"
    );
    std::iter::once(head)
        .chain(rows.into_iter().map(|(_, row)| row))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The recorded split: op, handler, share, one per line.
fn parse_splits(text: &str) -> BTreeMap<String, BTreeMap<String, f64>> {
    let mut splits: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.splitn(SPLIT_FIELDS, ' ');
        let (Some(op), Some(share), Some(handler)) = (
            fields.next(),
            fields.next().and_then(|share| share.parse().ok()),
            fields.next(),
        ) else {
            continue;
        };
        splits
            .entry(op.to_owned())
            .or_default()
            .insert(handler.to_owned(), share);
    }
    splits
}

fn render_splits(splits: &BTreeMap<String, BTreeMap<String, f64>>) -> String {
    let mut text = String::from(
        "# Each op's Ir/iter split by handler (callgrind self cost), recorded by a passing `quench-gate --only ir-budget`.\n# op share handler; the gate names the handlers that grew against these. Not edited by hand.\n",
    );
    for (op, split) in splits {
        let mut shares: Vec<_> = split.iter().collect();
        shares.sort_by(|a, b| b.1.total_cmp(a.1).then_with(|| a.0.cmp(b.0)));
        for (handler, share) in shares {
            text.push_str(&format!("{op} {share:.1} {handler}\n"));
        }
    }
    text
}

/// The handlers of `split` that grew against `recorded`, as `handler +delta`.
fn grown_handlers(split: &Split, recorded: Option<&BTreeMap<String, f64>>) -> String {
    let Some(recorded) = recorded else {
        return "no recorded split".to_owned();
    };
    let mut deltas: Vec<(String, f64)> = split
        .iter()
        .map(|(handler, share)| {
            (
                handler.clone(),
                share - recorded.get(handler).copied().unwrap_or(0.0),
            )
        })
        .collect();
    deltas.extend(
        recorded
            .iter()
            .filter(|(handler, _)| !split.iter().any(|(name, _)| name == *handler))
            .map(|(handler, share)| (handler.clone(), -share)),
    );
    deltas.retain(|(_, delta)| delta.abs() >= SHARE_FLOOR);
    deltas.sort_by(|a, b| b.1.total_cmp(&a.1));
    if deltas.is_empty() {
        return "no handler moved by a whole instruction".to_owned();
    }
    deltas
        .iter()
        .map(|(handler, delta)| format!("{delta:+.1} {handler}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The handler of `split` that grew most against `recorded`, else its largest.
fn most_grown(split: &Split, recorded: Option<&BTreeMap<String, f64>>) -> String {
    let grown = split.iter().map(|(handler, share)| {
        (
            handler,
            share
                - recorded
                    .and_then(|recorded| recorded.get(handler))
                    .copied()
                    .unwrap_or(0.0),
        )
    });
    grown
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or_else(String::new, |(handler, _)| handler.clone())
}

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

/// The report of a run: every measured op's budget row, the handler ranking, the slow paths.
fn measured_report(measured: &[Measured], rows: &BTreeMap<String, Row>) -> String {
    format!(
        "{}\n\n{}\n\n{}",
        table(measured, rows),
        ranking(measured),
        waste(measured)
    )
}

/// The per-op budgets (`op_budget`) over the tiers measured (`[no-jit, b-jit, default]`, a tier not
/// run is empty): each tier's overruns held by its debt list, and the report.
fn op_budgets(
    config: &Config,
    ops: &[String],
    runs: [&[Measured]; 3],
) -> Result<(Vec<String>, String), String> {
    let path = config.root.join(op_budget::BUDGETS);
    let text = fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let budgets = op_budget::parse(&text)?;
    let tier_runs = tiered_runs(runs);
    let tiers: Vec<(&str, &[op_budget::Run])> = tier_runs
        .iter()
        .map(|(tier, runs)| (*tier, runs.as_slice()))
        .collect();
    let (verdicts, report) = op_budget::judge(&tiers, &budgets);
    let mut failures = Vec::new();
    for (tier, list) in op_budget::OVER {
        let Some(verdict) = verdicts.get(tier) else {
            continue;
        };
        failures.extend(hold_debt(
            config,
            list,
            &verdict.over,
            &verdict.judged,
            debt_write(ops),
        )?);
    }
    Ok((failures, report))
}

/// The tiers that ran, each with its measured ops as the budget judge's runs.
fn tiered_runs<'a>(runs: [&'a [Measured]; 3]) -> Vec<(&'static str, Vec<op_budget::Run<'a>>)> {
    op_budget::OVER
        .iter()
        .zip(runs)
        .filter(|(_, run)| !run.is_empty())
        .map(|((tier, _), run)| {
            (
                *tier,
                run.iter()
                    .map(|(op, count, split, _)| op_budget::Run {
                        op,
                        count: *count,
                        split,
                    })
                    .collect(),
            )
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
    let measured = measure(config, INTERPRETER, ops)?;
    let (baseline, optimized) = if tiered {
        (
            measure(config, "--b-jit", ops)?,
            measure(config, DEFAULT, ops)?,
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let (tier_failures, tier_report) = if tiered {
        tiers(
            config,
            ops,
            rows,
            [
                measured.as_slice(),
                baseline.as_slice(),
                optimized.as_slice(),
            ],
        )?
    } else {
        (Vec::new(), String::new())
    };
    let over_budget: BTreeSet<String> = measured
        .iter()
        .filter(|(name, count, _, _)| {
            rows.get(name)
                .is_some_and(|row| *count > row.budget + SAME_COUNT)
        })
        .map(|(name, ..)| name.clone())
        .collect();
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
    let measured_names: BTreeSet<String> = measured.iter().map(|(name, ..)| name.clone()).collect();
    grown.extend(hold_debt(
        config,
        INTERPRETER_OVER,
        &over_budget,
        &measured_names,
        debt_write(ops),
    )?);
    let (op_failures, op_report) = op_budgets(
        config,
        ops,
        [
            measured.as_slice(),
            baseline.as_slice(),
            optimized.as_slice(),
        ],
    )?;
    grown.extend(op_failures);
    let mut report = format!("{}\n\n{floor_report}", measured_report(&measured, rows));
    if tiered {
        report = format!("{report}\n\n{tier_report}");
    }
    report = format!("{report}\n\n{op_report}");
    Ok(Judged {
        over: over_budget.len(),
        measured,
        grown,
        report,
        floors_before,
        floors,
    })
}

/// A diagnostic run of one mode (`b-jit`, `u-jit` or `default`): its ops over budget, measured
/// against the budgets without touching the ceilings.
fn single_mode(
    config: &Config,
    mode: &str,
    ops: &[String],
    rows: &BTreeMap<String, Row>,
) -> Verdict {
    let flag = if mode == DEFAULT {
        DEFAULT.to_owned()
    } else {
        format!("--{mode}")
    };
    let measured = measure(config, &flag, ops)?;
    let over = measured
        .iter()
        .filter(|(name, count, _, _)| {
            rows.get(name)
                .is_some_and(|row| *count > row.budget + SAME_COUNT)
        })
        .count();
    Ok(format!(
        "{mode}: {over} of {} ops over budget (ceilings hold for --no-jit only)\n{}",
        measured.len(),
        measured_report(&measured, rows)
    ))
}

/// The ops `QUENCH_IR_BUDGET_OPS` names, comma-separated (empty ones skipped).
fn ops_from_env() -> Vec<String> {
    env::var(OPS_VARIABLE)
        .unwrap_or_default()
        .split(',')
        .filter(|op| !op.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The verdict of a mode other than the tiered run (`no-jit` and `tiers` return `None`), or
/// the error for a mode the step does not know.
fn other_mode(
    config: &Config,
    mode: &str,
    ops: &[String],
    rows: &BTreeMap<String, Row>,
) -> Option<Verdict> {
    match mode {
        TIERS | "no-jit" => None,
        "b-jit" | "u-jit" | DEFAULT => Some(single_mode(config, mode, ops, rows)),
        other => Some(Err(format!(
            "{MODE_VARIABLE}={other}: expected tiers (the default), no-jit, b-jit, default or u-jit"
        ))),
    }
}

/// Rewrites the budget file with `rows` when they differ from its text `before`.
fn write_budget_file(
    path: &std::path::Path,
    before: &str,
    rows: &BTreeMap<String, Row>,
) -> Result<(), String> {
    let after = render(&header(before), rows);
    if after != before {
        fs::write(path, &after).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

/// The report of a run over a subset of ops (their ceilings and split are not recorded).
fn subset_summary(count: usize, over: usize, report: &str) -> String {
    format!(
        "{} ops within their Ir ceilings; {over} over budget (a subset: ceilings and the split are recorded by a run of every op)\n{report}",
        count
    )
}

/// Records each measured op's handler split and rewrites the handlers file when it changed.
fn record_handlers(
    path: &std::path::Path,
    before: &str,
    recorded: &mut BTreeMap<String, BTreeMap<String, f64>>,
    measured: &[Measured],
) -> Result<(), String> {
    for (name, _, split, _) in measured {
        recorded.insert(name.clone(), split.iter().cloned().collect());
    }
    let after = render_splits(recorded);
    if after != before {
        fs::write(path, &after).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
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
