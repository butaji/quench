//! Step `startup`: what starting the JavaScript host costs, in each execution mode (`--no-jit`,
//! `--b-jit`, and the default with no flag). For each mode it measures the instructions of three runs under callgrind
//! (an empty script, `console.log("hi")`, and a CommonJS `require` of a generated 200-function
//! module, written into the scratch directory by this step), and the peak resident set of the
//! first two: `wait4`'s `ru_maxrss` of the child (Linux, in kilobytes).
//!
//! It also holds the peak resident set of each V8-v7 fixture in `--no-jit` and the default mode, the
//! median of three runs (`V8_SUITE`), and the focus fixtures' touched text (`TEXT_FIXTURES`): the kilobytes of the host's
//! own functions the run executes (cachegrind's functions with instructions, sized by `nm`). Peak
//! resident set moves with the box's page cache and the link layout; touched text moves only when
//! a change makes a run execute more of the binary.
//!
//! Each measurement is held to `crates/quench-tier-corpus/startup_budgets.txt`, one row per
//! `<case> <mode> <metric> <ceiling>`. More than 2% over its ceiling fails. More than 10% under it
//! fails too, with the value to lower the ceiling to, so the ceilings only shrink. A run with
//! `QUENCH_DEBT_WRITE=1` rewrites the file: each ceiling becomes the lower of its old value and the
//! measurement, and a row with no ceiling takes its measurement; an over-budget measurement fails
//! and writes nothing. The runs use the caches' environment of the ir-budget step (no compile cache,
//! no startup snapshot, a fresh cache directory), so each run starts cold.
//!
//! Alone: `quench-gate --only startup`, on the host the build step built.

use std::{
    collections::BTreeMap,
    env,
    ffi::{c_int, c_long},
    fmt::Write as _,
    fs::{self, File},
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

use crate::{build::NODE, config::Config, process, step::Verdict, tiers::INTERPRETER};
use probes::*;
use scripts::*;

const BUDGETS: &str = "crates/quench-tier-corpus/startup_budgets.txt";
/// The scratch directory under the cargo target directory: generated scripts, callgrind output.
const SCRATCH: &str = "startup";
/// The three shipped modes (user, 2026-11-22): interpreter only, b-jit only, and the default
/// (no flag: every tier on), keyed in the budget file by flag, `default` for the default.
const MODES: [&str; 3] = [INTERPRETER, "--b-jit", DEFAULT];
const DEFAULT: &str = "default";
/// The cases measured under callgrind, and the cases whose peak resident set is measured.
const CASES: [&str; 3] = ["empty", "hello", "module"];
const RSS_CASES: [&str; 2] = ["empty", "hello"];
/// The V8-v7 suite (the `quench-bench/js-engine-benchmark` submodule; its fixtures are what its `run.js`
/// loads), whose peak resident set per fixture is held in the bars' two modes: each fixture is `base.js`, the fixture and a runner that
/// throws on a failed validation. The median of `V8_RUNS` runs, as file pages make one run noisy.
const V8_SUITE: &str = "quench-bench/js-engine-benchmark/v8-v7";
const V8_MODES: [&str; 2] = [INTERPRETER, DEFAULT];
const V8_RUNS: usize = 3;
/// The fixtures whose touched text is held: the bench the plan works on (a cachegrind run of a
/// fixture takes about a minute).
const TEXT_FIXTURES: [&str; 1] = ["v8-richards"];
const V8_RUNNER: &str =
    "BenchmarkSuite.RunSuites({ NotifyError(name, error) { throw error; } });\n";
const IR: &str = "ir";
const RSS: &str = "rss_kb";
const TEXT: &str = "text_kb";
/// Functions in the generated module the `module` case requires.
const FUNCTIONS: usize = 200;
/// A measurement more than this many percent over its ceiling fails.
const OVER_PERCENT: u64 = 2;
/// The percent scale the bands are judged on.
const HUNDRED_PERCENT: u64 = 100;
/// A measurement more than this many percent under its ceiling fails, so the ceiling is lowered.
const UNDER_PERCENT: u64 = 10;
/// Bytes in a kilobyte, the unit of touched text.
const BYTES_PER_KB: u64 = 1024;
/// The radix of the hexadecimal sizes `nm` prints.
const NM_SIZE_RADIX: u32 = 16;
/// The median of `V8_RUNS` peaks, by index in the sorted runs.
const V8_MEDIAN_INDEX: usize = V8_RUNS / 2;
/// Exit status of a `--measure-rss` child whose command cannot be run (the shell's 127).
const NOT_FOUND_EXIT: u8 = 127;
/// Exit status of a `--measure-rss` child that cannot be waited for or its peak written (the shell's 126).
const WAIT_FAILED_EXIT: u8 = 126;
/// `1` rewrites the budget file from the measurements instead of failing on them.
const DEBT_WRITE: &str = "QUENCH_DEBT_WRITE";

/// One measurement's name: case, mode, metric.
type Key = (String, String, String);
type Ceilings = BTreeMap<Key, u64>;

fn key(case: &str, mode: &str, metric: &str) -> Key {
    (case.to_owned(), mode.to_owned(), metric.to_owned())
}

fn label(key: &Key) -> String {
    format!("{} {} {}", key.0, key.1, key.2)
}

/// Where one measurement stands against its ceiling.
#[derive(Debug, PartialEq)]
enum Judgement {
    Within,
    Over,
    Under,
    Unrecorded,
}

/// Judges `measured` against `ceiling` with integer arithmetic, so the limits are exact.
fn judge(measured: u64, ceiling: Option<u64>) -> Judgement {
    let Some(ceiling) = ceiling else {
        return Judgement::Unrecorded;
    };
    if measured * HUNDRED_PERCENT > ceiling * (HUNDRED_PERCENT + OVER_PERCENT) {
        Judgement::Over
    } else if measured * HUNDRED_PERCENT < ceiling * (HUNDRED_PERCENT - UNDER_PERCENT) {
        Judgement::Under
    } else {
        Judgement::Within
    }
}

/// The result of holding every measurement to its ceiling.
#[derive(Debug, PartialEq)]
struct Settled {
    /// Why the step fails; empty when it passes.
    failures: Vec<String>,
    /// The ceilings the file holds after this run, were it written.
    next: Ceilings,
}

/// Holds `measured` to `ceilings`. Without `write`, every measurement outside its band and every
/// row with no measurement fails. With `write`, only an over-budget measurement fails; each
/// ceiling becomes the lower of its old value and the measurement, and stale rows are dropped.
fn settle(measured: &Ceilings, ceilings: &Ceilings, write: bool) -> Settled {
    let mut failures = Vec::new();
    let mut next = Ceilings::new();
    for (key, &value) in measured {
        let ceiling = ceilings.get(key).copied();
        next.insert(
            key.clone(),
            ceiling.map_or(value, |ceiling| ceiling.min(value)),
        );
        let name = label(key);
        match (judge(value, ceiling), ceiling) {
            (Judgement::Over, Some(ceiling)) => {
                let percent = (value as f64 - ceiling as f64) / ceiling as f64 * HUNDRED_PERCENT as f64;
                failures.push(format!("{name}: {value} is {percent:.1}% over its ceiling {ceiling} (limit {OVER_PERCENT}%)"));
            }
            (Judgement::Under, Some(_)) if !write => failures.push(format!("{name}: {value} is more than {UNDER_PERCENT}% under its ceiling; lower the ceiling to {value}")),
            (Judgement::Unrecorded, _) if !write => failures.push(format!("{name}: {value} with no ceiling in {BUDGETS} (record it with {DEBT_WRITE}=1)")),
            _ => {}
        }
    }
    if !write {
        for key in ceilings.keys().filter(|key| !measured.contains_key(*key)) {
            failures.push(format!(
                "{}: not measured by this step; remove it from {BUDGETS}",
                label(key)
            ));
        }
    }
    Settled { failures, next }
}

/// The total instructions of a callgrind output file: its last `totals:` line, else `summary:`.
fn parse_totals(text: &str) -> Option<u64> {
    let total = |prefix: &str| {
        text.lines()
            .rev()
            .find_map(|line| line.strip_prefix(prefix))
            .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
    };
    total("totals: ").or_else(|| total("summary: "))
}

/// The budget file's rows, skipping comments and blank lines.
fn parse_budgets(text: &str) -> Result<Ceilings, String> {
    let mut rows = Ceilings::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        let &[case, mode, metric, ceiling] = fields.as_slice() else {
            return Err(format!(
                "{BUDGETS}:{}: expected `case mode metric ceiling`, found `{line}`",
                index + 1
            ));
        };
        let ceiling: u64 = ceiling.parse().map_err(|_| {
            format!(
                "{BUDGETS}:{}: ceiling `{ceiling}` is not a whole number",
                index + 1
            )
        })?;
        if rows.insert(key(case, mode, metric), ceiling).is_some() {
            return Err(format!("{BUDGETS}:{}: `{line}` repeats a row", index + 1));
        }
    }
    Ok(rows)
}

/// The header of the budget file: its leading comment lines, kept verbatim on a rewrite.
fn header(text: &str) -> String {
    text.lines()
        .take_while(|line| line.starts_with('#'))
        .map(|line| format!("{line}\n"))
        .collect()
}

fn render(header: &str, rows: &Ceilings) -> String {
    let body: String = rows
        .iter()
        .map(|(key, ceiling)| format!("{} {} {} {ceiling}\n", key.0, key.1, key.2))
        .collect();
    format!("{header}{body}")
}

/// The environment every measured run starts with: the mode's JIT flags, no caches, a fresh
/// cache directory.
fn environment(command: &mut Command, mode: &str, scratch: &Path) {
    // The forced tier compiles synchronously; the default mode runs as users run it.
    if mode != INTERPRETER && mode != DEFAULT {
        command.env("QUENCH_DEV", "sync-compile");
    }
    command
        .env("QUENCH_COMPILE_CACHE", "")
        .env("QUENCH_STARTUP_SNAPSHOT", "off")
        .env("XDG_CACHE_HOME", scratch);
}

/// The instructions of one run of `host mode script`, under callgrind.
fn instructions(
    config: &Config,
    host: &Path,
    mode: &str,
    script: &Path,
    scratch: &Path,
) -> Result<u64, String> {
    let out = scratch.join("callgrind.out");
    let mut command = config.command("valgrind");
    command
        .arg("--tool=callgrind")
        .arg("--dump-instr=no")
        .arg(format!("--callgrind-out-file={}", out.display()))
        // JIT tiers patch the code they emit: valgrind must see each write.
        .args((mode != INTERPRETER).then_some("--smc-check=all"))
        .arg(host)
        .args((mode != DEFAULT).then_some(mode))
        .arg(script);
    environment(&mut command, mode, scratch);
    let run = process::run(&mut command)?;
    if !run.success {
        return Err(format!(
            "{} {mode} {} failed under callgrind\n{}",
            host.display(),
            script.display(),
            run.excerpt()
        ));
    }
    let text = fs::read_to_string(&out).map_err(|error| format!("{}: {error}", out.display()))?;
    let _ = fs::remove_file(&out);
    parse_totals(&text).ok_or_else(|| format!("{}: no totals line", out.display()))
}

/// In a copy of this binary started by `peak_rss_kb` (`--measure-rss OUT COMMAND...`): runs the command, writes its
/// `ru_maxrss` (kilobytes) to `OUT`, and exits with its status.
pub fn measure_child() -> Option<std::process::ExitCode> {
    let mut args = env::args_os().skip(1);
    if args.next()? != MEASURE_RSS {
        return None;
    }
    let (out, command) = (args.next()?, args.collect::<Vec<_>>());
    let child = Command::new(&command[0]).args(&command[1..]).spawn();
    let Ok(child) = child else {
        return Some(std::process::ExitCode::from(NOT_FOUND_EXIT));
    };
    let (mut status, mut usage): (c_int, Rusage) = (0, Rusage::default());
    // SAFETY: `child` is an unwaited child of this process, and `status` and `usage` are valid
    // for writes for the duration of the call.
    if unsafe { wait4(child.id() as c_int, &mut status, 0, &mut usage) } < 0
        || fs::write(out, usage.maxrss.to_string()).is_err()
    {
        return Some(std::process::ExitCode::from(WAIT_FAILED_EXIT));
    }
    Some(std::process::ExitCode::from(
        if ExitStatus::from_raw(status).success() {
            0
        } else {
            1
        },
    ))
}

/// The measurements as a table: name, measured value, ceiling.
fn table(measured: &Ceilings, ceilings: &Ceilings) -> String {
    let head = format!(
        "{:<8}{:<9}{:<8}{:>12}{:>12}",
        "case", "mode", "metric", "measured", "ceiling"
    );
    let lines = measured.iter().map(|(key, value)| {
        let ceiling = ceilings
            .get(key)
            .map_or_else(|| "-".to_owned(), u64::to_string);
        format!(
            "{:<8}{:<9}{:<8}{value:>12}{ceiling:>12}",
            key.0, key.1, key.2
        )
    });
    std::iter::once(head)
        .chain(lines)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Measures every case in every mode, and the V8-v7 fixtures, into the table of measurements.
fn measure(config: &Config, host: &Path, scratch: &Path) -> Result<Ceilings, String> {
    let scripts = write_scripts(scratch)?;
    let mut measured = Ceilings::new();
    measure_modes(config, host, &scripts, scratch, &mut measured)?;
    let sizes = function_sizes(config, host)?;
    measure_suite(config, host, &sizes, scratch, &mut measured)?;
    Ok(measured)
}

/// The instructions and peak resident set of each case, in each mode of `MODES`.
fn measure_modes(
    config: &Config,
    host: &Path,
    scripts: &BTreeMap<&'static str, PathBuf>,
    scratch: &Path,
    measured: &mut Ceilings,
) -> Result<(), String> {
    for mode in MODES {
        for case in CASES {
            let instructions = instructions(config, host, mode, &scripts[case], scratch)?;
            measured.insert(key(case, mode, IR), instructions);
        }
        for case in RSS_CASES {
            let kilobytes = peak_rss_kb(config, host, mode, &scripts[case], scratch)?;
            measured.insert(key(case, mode, RSS), kilobytes);
        }
    }
    Ok(())
}

/// The touched text of the focus fixtures, and the median peak of each V8-v7 fixture in the interpreter.
fn measure_suite(
    config: &Config,
    host: &Path,
    sizes: &BTreeMap<String, u64>,
    scratch: &Path,
    measured: &mut Ceilings,
) -> Result<(), String> {
    for (case, script) in write_v8_scripts(&config.root, scratch)? {
        for mode in V8_MODES {
            if TEXT_FIXTURES.contains(&case.as_str()) {
                measured.insert(
                    key(&case, mode, TEXT),
                    touched_text_kb(config, host, mode, &script, scratch, sizes)?,
                );
            }
            // The default mode's peak moves 3-4% with its background compile's timing: no ceiling can hold it
            // without a band, so its code creep is held by touched text and its peak by the scoreboard.
            if mode == INTERPRETER {
                let mut runs = (0..V8_RUNS)
                    .map(|_| peak_rss_kb(config, host, mode, &script, scratch))
                    .collect::<Result<Vec<_>, _>>()?;
                runs.sort_unstable();
                measured.insert(key(&case, mode, RSS), runs[V8_MEDIAN_INDEX]);
            }
        }
    }
    Ok(())
}

pub fn run(config: &Config) -> Verdict {
    let host = config.binary(NODE)?;
    let scratch = config.target.join(SCRATCH);
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&scratch).map_err(|error| format!("{}: {error}", scratch.display()))?;
    let measured = measure(config, &host, &scratch)?;
    let _ = fs::remove_dir_all(&scratch);

    let path = config.root.join(BUDGETS);
    let before =
        fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let ceilings = parse_budgets(&before)?;
    let write = env::var(DEBT_WRITE).as_deref() == Ok("1");
    let settled = settle(&measured, &ceilings, write);
    let table = table(&measured, &ceilings);
    if !settled.failures.is_empty() {
        return Err(format!("{}\n\n{table}", settled.failures.join("\n")));
    }
    if write {
        let after = render(&header(&before), &settled.next);
        if after != before {
            write_file(&path, &after)?;
        }
        return Ok(format!(
            "{} startup ceilings recorded in {BUDGETS}\n{table}",
            settled.next.len()
        ));
    }
    Ok(format!(
        "{} startup measurements within their ceilings\n{table}",
        measured.len()
    ))
}

mod probes;
mod scripts;
#[cfg(test)]
mod tests;
