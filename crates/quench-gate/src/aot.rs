//! Step: AOT. Each C analogue in `quench-bench/c-analogues` names its JetStream row (`analogue`).
//! The row's files run as one program (`program`), which the AOT-enabled `quench-node` compiles
//! ahead of time; the AOT binary must print what the interpreter prints and exit as it does, and
//! both are timed against the C reference (`row`). The ratios are held to `aot-ratios.txt`
//! (`ratios`). The generic-row budget (`exact`) must be zero under `--strict`, and `--suites`
//! adds test262 and the Wasm spec suite in AOT mode (`suites`).

mod analogue;
mod driver;
mod exact;
mod functions;
mod program;
mod ratios;
mod row;
mod suites;

use std::{env, fs, io, path::Path};

use crate::{build::NODE, config::Config, step::Verdict};
use ratios::{PRECISION, Settled, Table};

const RATIOS: &str = "crates/quench-tier-corpus/aot-ratios.txt";
/// Set to `1` to add each row's per-function instruction table (`functions`) to the report.
const FUNCTIONS_VARIABLE: &str = "QUENCH_AOT_FUNCTIONS";
/// A row whose AOT binary takes more than this many times C's wall-clock time is over target.
const TARGET: f64 = 5.0;

/// Empties `path` and creates it, so a run's outputs are its own.
fn fresh(path: &Path) -> Result<(), String> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(format!("{}: {error}", path.display()));
        }
        _ => {}
    }
    fs::create_dir_all(path).map_err(|error| format!("{}: {error}", path.display()))
}

/// What the rows settled to: the failures, the report lines and the counts of ceilings moved.
#[derive(Default)]
struct Report {
    failures: Vec<String>,
    lines: Vec<String>,
    over: Vec<String>,
    lowered: usize,
    recorded: usize,
    unrecorded: usize,
    functions: bool,
}

impl Report {
    /// Settles one row's ratio against its ceiling and notes whether it is over target.
    fn settle(&mut self, table: &mut Table, row: &str, ratio: f64, record: bool) {
        self.lines.push(format!("{row} {ratio:.PRECISION$}x"));
        if ratio > TARGET {
            self.over.push(row.to_owned());
        }
        match table.settle(row, ratio, record) {
            Settled::Held => {}
            Settled::Grew { limit } => self.failures.push(format!(
                "{row}: ratio {ratio:.PRECISION$} exceeds its ceiling {limit:.PRECISION$}"
            )),
            Settled::Lowered => self.lowered += 1,
            Settled::Recorded => self.recorded += 1,
            Settled::Unrecorded => self.unrecorded += 1,
        }
    }

    /// Adds a row's function table under its ratio line; a table that cannot be read is noted, not
    /// failed.
    fn function_table(&mut self, row: &str, table: Result<Vec<String>, String>) {
        match table {
            Ok(lines) => self.lines.extend(lines),
            Err(error) => self.lines.push(format!("{row} functions: {error}")),
        }
    }

    /// The step's verdict: failures, then over-target rows under `--strict`.
    fn verdict(mut self, strict: bool, rows: usize) -> Verdict {
        if strict && !self.over.is_empty() {
            self.failures
                .push(format!("over target {TARGET:.1}: {}", self.over.join(", ")));
        }
        if !self.failures.is_empty() {
            return Err(self.failures.join("\n"));
        }
        let summary = format!(
            "{rows} rows: {} ceilings lowered, {} recorded, {} not recorded yet (--record); {} over target {TARGET:.1}",
            self.lowered,
            self.recorded,
            self.unrecorded,
            self.over.len()
        );
        Ok(std::iter::once(summary)
            .chain(self.lines)
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

/// The generic-row budget's report line, or its failure under `--strict`.
fn budget(config: &Config, report: &mut Report) {
    match exact::check(config) {
        Ok(line) => report.lines.push(line),
        Err(error) => report.failures.push(error),
    }
}

pub fn run(config: &Config) -> Verdict {
    let analogues = analogue::discover(&config.root.join(analogue::DIRECTORY))?;
    if analogues.is_empty() {
        return Err(format!("no C analogues in {}", analogue::DIRECTORY));
    }
    let host = config.binary(NODE)?;
    let compiler = config.aot_binary(NODE)?;
    let path = config.root.join(RATIOS);
    let before =
        fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut table = Table::parse(&before)?;
    let mut report = Report {
        functions: env::var_os(FUNCTIONS_VARIABLE).is_some_and(|value| value == "1"),
        ..Report::default()
    };
    for analogue in &analogues {
        match row::measure(config, analogue, &host, &compiler) {
            Ok(measured) => {
                report.settle(&mut table, &analogue.row, measured.ratio, config.record);
                if report.functions {
                    let lines = functions::table(config, &measured);
                    report.function_table(&analogue.row, lines);
                }
            }
            Err(error) => report.failures.push(format!("{}: {error}", analogue.row)),
        }
    }
    let after = table.render();
    if after != before {
        fs::write(&path, after).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    budget(config, &mut report);
    if config.suites {
        match suites::run(config) {
            Ok(text) => report.lines.push(text),
            Err(error) => report.failures.push(error),
        }
    }
    report.verdict(config.strict, analogues.len())
}
