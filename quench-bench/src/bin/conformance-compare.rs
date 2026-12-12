//! Runs a conformance suite case by case on Quench, Node and Bun in one execution mode and
//! compares each engine's processes: wall time, CPU time, peak RSS and outcome.
//!
//! ```sh
//! conformance-compare --suite test262|wasm --mode no-jit|jit --out DIR \
//!     --quench BINARY --node NODE --bun BUN [--wasm-json DIR] [--jobs N] [--timeout-ms MS] \
//!     [--every K] [--rounds R]
//! ```
//!
//! `--every K` keeps every Kth case in discovery order (a sample spread across every area).
//! `--rounds R` measures every case R times, round after round; the summary takes each
//! case's per-engine median wall time, CPU time and peak RSS across the rounds.
//!
//! Every case runs as its own process on every engine, as Quench's runners run them:
//!
//! - Test262: `run-all --case [--no-jit] PATH` against `node|bun tools/test262-engine-case.cjs`
//!   (the Node oracle's harness composition). Module cases are excluded: the JavaScript
//!   host runner cannot load them.
//! - Wasm: `run --worker FILE OUT` (`QUENCH_EXECUTION_MODE`) against
//!   `node|bun tools/wast-engine-run.cjs` on the script `wast-json` converted, so Quench's
//!   process parses `.wast` text while the others read encoded binaries.
//!
//! No-JIT is Quench's interpreter, `node --jitless` (Test262) or `node --wasm-jitless`
//! (Wasm: `--jitless` removes WebAssembly), and `BUN_JSC_useJIT=0`; JIT is Quench's
//! compiled execution and each engine's default. Bun runs without the shell's `BUN_OPTIONS`.
//!
//! Each process starts through `rss-exec` (beside this binary), whose own resident set is
//! a few MiB: Linux carries the exec'ing address space's high-water mark into the child's
//! `ru_maxrss`, so a process spawned from this driver would report at least the driver's
//! own peak. `rss-exec` reports its child's peak exactly; CPU time comes from `wait4` on
//! `rss-exec`, which includes the child it reaped.
//!
//! Workers take (case, engine) pairs in case order, so contention falls on every engine
//! alike. `DIR/samples.jsonl` holds one measured process per line; `DIR/summary.json` and
//! `DIR/summary.md` aggregate them per engine and per area (a Test262 directory two levels
//! deep, or a Wasm script) with Quench's ratios to each other engine.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const ENGINES: [&str; 3] = ["quench", "node", "bun"];
/// Quench must beat every other engine by this fraction in an area: its value at most
/// `1 - WIN_MARGIN` of the other's.
const WIN_MARGIN: f64 = 0.2;
const DEFAULT_TIMEOUT_MS: u64 = 60_000;
/// The deepest directory prefix that names an area of the Test262 tree.
const MAX_AREA_DEPTH: usize = 2;
#[path = "../process_status.rs"]
mod process_status;
use process_status::SIGNAL_STATUS_BASE;

#[path = "conformance-compare/commands.rs"]
mod commands;
use commands::*;
const TIMEOUT_STATUS: i32 = -1;
const MICROS_PER_MILLI: f64 = 1000.0;

#[path = "conformance-compare/markdown.rs"]
mod markdown;
use markdown::markdown;

#[path = "conformance-compare/process.rs"]
mod process;
use process::measure;

#[path = "conformance-compare/summary.rs"]
mod summary;
use summary::{METRICS, summarize};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Suite {
    Test262,
    Wasm,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    NoJit,
    Jit,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::NoJit => "no-jit",
            Mode::Jit => "jit",
        }
    }
}

struct Options {
    suite: Suite,
    mode: Mode,
    out: PathBuf,
    quench: PathBuf,
    node: PathBuf,
    bun: PathBuf,
    wasm_json: Option<PathBuf>,
    jobs: usize,
    timeout: Duration,
    every: usize,
    rounds: usize,
    rss_exec: PathBuf,
}

/// One case: its report path, its area, and per engine the command that runs it.
struct Case {
    id: String,
    area: String,
    commands: [Vec<String>; 3],
}

#[derive(Clone)]
struct Sample {
    round: usize,
    case: usize,
    engine: usize,
    wall_ms: f64,
    user_ms: f64,
    sys_ms: f64,
    maxrss_kib: i64,
    status: i32,
    passed: bool,
}

fn main() -> ExitCode {
    const ERROR_EXIT_CODE: u8 = 2;
    let options = match parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("conformance-compare: {error}");
            return ExitCode::from(ERROR_EXIT_CODE);
        }
    };
    match run(&options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("conformance-compare: {error}");
            ExitCode::from(1)
        }
    }
}

/// Reads the flag's value and parses it, reporting `message` when it does not parse.
fn parsed<T: std::str::FromStr>(
    value: &mut impl FnMut() -> Result<String, String>,
    message: &str,
) -> Result<T, String> {
    value()?.parse().map_err(|_| message.to_owned())
}

/// Flags as the command line gives them; `finish` applies the defaults and required flags.
struct Flags {
    suite: Option<Suite>,
    mode: Option<Mode>,
    out: Option<PathBuf>,
    quench: Option<PathBuf>,
    node: Option<PathBuf>,
    bun: Option<PathBuf>,
    wasm_json: Option<PathBuf>,
    jobs: usize,
    timeout: Duration,
    every: usize,
    rounds: usize,
}

impl Flags {
    fn new() -> Self {
        Self {
            suite: None,
            mode: None,
            out: None,
            quench: None,
            node: None,
            bun: None,
            wasm_json: None,
            jobs: thread::available_parallelism().map_or(1, |jobs| jobs.get()),
            timeout: Duration::from_millis(DEFAULT_TIMEOUT_MS),
            every: 1,
            rounds: 1,
        }
    }

    /// The field a path-valued flag sets.
    fn path_slot(&mut self, flag: &str) -> Option<&mut Option<PathBuf>> {
        match flag {
            "--out" => Some(&mut self.out),
            "--quench" => Some(&mut self.quench),
            "--node" => Some(&mut self.node),
            "--bun" => Some(&mut self.bun),
            "--wasm-json" => Some(&mut self.wasm_json),
            _ => None,
        }
    }

    fn apply(
        &mut self,
        flag: &str,
        value: &mut impl FnMut() -> Result<String, String>,
    ) -> Result<(), String> {
        if let Some(slot) = self.path_slot(flag) {
            *slot = Some(PathBuf::from(value()?));
            return Ok(());
        }
        match flag {
            "--suite" => self.suite = Some(suite_named(&value()?)?),
            "--mode" => self.mode = Some(mode_named(&value()?)?),
            "--rounds" => self.rounds = parsed(value, "--rounds needs a count")?,
            "--every" => self.every = parsed(value, "--every needs a count")?,
            "--jobs" => self.jobs = parsed(value, "--jobs needs a count")?,
            "--timeout-ms" => {
                self.timeout =
                    Duration::from_millis(parsed(value, "--timeout-ms needs milliseconds")?)
            }
            other => return Err(format!("unexpected argument {other}")),
        }
        Ok(())
    }

    fn finish(self) -> Result<Options, String> {
        let suite = self.suite.ok_or("--suite is required")?;
        if suite == Suite::Wasm && self.wasm_json.is_none() {
            return Err("--suite wasm needs --wasm-json (the wast-json output)".into());
        }
        Ok(Options {
            suite,
            mode: self.mode.ok_or("--mode is required")?,
            out: self.out.ok_or("--out is required")?,
            quench: self.quench.ok_or("--quench is required")?,
            node: self.node.ok_or("--node is required")?,
            bun: self.bun.ok_or("--bun is required")?,
            wasm_json: self.wasm_json,
            jobs: self.jobs.max(1),
            timeout: self.timeout,
            every: self.every.max(1),
            rounds: self.rounds.max(1),
            rss_exec: std::env::current_exe()
                .map_err(|error| error.to_string())?
                .with_file_name("rss-exec"),
        })
    }
}

fn parse(mut arguments: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut flags = Flags::new();
    while let Some(argument) = arguments.next() {
        let mut value = || {
            arguments
                .next()
                .ok_or_else(|| format!("{argument} needs a value"))
        };
        flags.apply(&argument, &mut value)?;
    }
    flags.finish()
}

/// The suite a `--suite` value names.
fn suite_named(name: &str) -> Result<Suite, String> {
    match name {
        "test262" => Ok(Suite::Test262),
        "wasm" => Ok(Suite::Wasm),
        other => Err(format!("unknown suite {other}")),
    }
}

/// The mode a `--mode` value names.
fn mode_named(name: &str) -> Result<Mode, String> {
    match name {
        "no-jit" => Ok(Mode::NoJit),
        "jit" => Ok(Mode::Jit),
        other => Err(format!("unknown mode {other}")),
    }
}

/// The output directory must not exist yet: a run never reuses another's results.
fn ensure_new_out(options: &Options) -> Result<(), String> {
    if options.out.exists() {
        return Err(format!(
            "{} exists; use a new output directory",
            options.out.display()
        ));
    }
    Ok(())
}

fn run(options: &Options) -> Result<(), String> {
    ensure_new_out(options)?;
    fs::create_dir_all(options.out.join("scratch")).map_err(|error| error.to_string())?;
    let (cases, excluded) = match options.suite {
        Suite::Test262 => test262_cases(options)?,
        Suite::Wasm => wasm_cases(options)?,
    };
    let cases = cases.into_iter().step_by(options.every).collect::<Vec<_>>();
    eprintln!(
        "cases={} excluded={excluded} jobs={}",
        cases.len(),
        options.jobs
    );
    let started = Instant::now();
    let samples = measure(options, &cases)?;
    let elapsed = started.elapsed();
    let mut lines =
        fs::File::create(options.out.join("samples.jsonl")).map_err(|error| error.to_string())?;
    for sample in &samples {
        let line = json!({
            "round": sample.round, "case": cases[sample.case].id, "area": cases[sample.case].area,
            "engine": ENGINES[sample.engine], "wall_ms": sample.wall_ms, "user_ms": sample.user_ms,
            "sys_ms": sample.sys_ms, "maxrss_kib": sample.maxrss_kib, "status": sample.status,
            "passed": sample.passed,
        });
        writeln!(lines, "{line}").map_err(|error| error.to_string())?;
    }
    let summary = summarize(options, &cases, &samples, excluded, elapsed);
    fs::write(
        options.out.join("summary.json"),
        serde_json::to_string_pretty(&summary).unwrap(),
    )
    .map_err(|error| error.to_string())?;
    fs::write(options.out.join("summary.md"), markdown(&summary))
        .map_err(|error| error.to_string())?;
    let _ = fs::remove_dir_all(options.out.join("scratch"));
    print!("{}", markdown(&summary));
    Ok(())
}

fn repository() -> PathBuf {
    std::env::current_dir().expect("working directory")
}

fn test262_cases(options: &Options) -> Result<(Vec<Case>, usize), String> {
    let root = repository().join("tests/test262/test"); // AUDIT(TOD-2545 #50) open work order (do it, then delete this comment; never delete it unfixed): delete this discovery and call the quench-test262 discovery API instead of reimplementing it.
    let mut files = Vec::new();
    collect(&root, "js", &mut files)?;
    files.retain(|path| !path.to_string_lossy().ends_with("_FIXTURE.js"));
    files.sort();
    let jit = options.mode == Mode::Jit;
    let runner = repository().join("tools/test262-engine-case.cjs");
    let mut cases = Vec::new();
    let mut excluded = 0;
    for file in files {
        let source =
            fs::read_to_string(&file).map_err(|error| format!("{}: {error}", file.display()))?;
        if is_module_case(&source) {
            excluded += 1;
            continue;
        }
        let relative = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let commands = test262_commands(options, &runner, &file, &relative, jit);
        cases.push(Case {
            area: area_of(&relative),
            id: relative,
            commands,
        });
    }
    Ok((cases, excluded))
}

/// Whether the case's frontmatter flags it as a module.
fn is_module_case(source: &str) -> bool {
    let Some(start) = source.find("/*---") else {
        return false;
    };
    let Some(end) = source[start..].find("---*/") else {
        return false;
    };
    source[start..start + end]
        .lines()
        .any(|line| line.trim_start().starts_with("flags:") && line.contains("module"))
}

/// A Test262 path's first two directories (`built-ins/Array`), or its one directory for a
/// file directly inside one (`harness`).
fn area_of(relative: &str) -> String {
    let directories = relative.split('/').collect::<Vec<_>>();
    let depth = (directories.len() - 1).min(MAX_AREA_DEPTH);
    directories[..depth.max(1)].join("/")
}

fn wasm_cases(options: &Options) -> Result<(Vec<Case>, usize), String> {
    let testsuite = repository().join("crates/quench-wasm-test/testsuite");
    let json_root = options.wasm_json.as_ref().unwrap();
    let mut files = Vec::new();
    collect(&testsuite, "wast", &mut files)?;
    files.sort();
    let runner = repository().join("tools/wast-engine-run.cjs");
    let jit = options.mode == Mode::Jit;
    let mut cases = Vec::new();
    let mut excluded = 0;
    for (index, file) in files.into_iter().enumerate() {
        let relative = file
            .strip_prefix(&testsuite)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let script = json_root.join(Path::new(&relative).with_extension("json"));
        if !script.exists() {
            excluded += 1;
            continue;
        }
        let report = options.out.join("scratch").join(format!("{index}.json"));
        let commands = wasm_commands(options, &runner, &file, &script, &report, jit);
        cases.push(Case {
            area: relative.clone(),
            id: relative,
            commands,
        });
    }
    Ok((cases, excluded))
}

fn collect(directory: &Path, extension: &str, files: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in
        fs::read_dir(directory).map_err(|error| format!("{}: {error}", directory.display()))?
    {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.is_dir() {
            collect(&path, extension, files)?;
        } else if path.extension().is_some_and(|found| found == extension) {
            files.push(path);
        }
    }
    Ok(())
}

/// Per-engine environment: the mode's switch for engines that take it from the
/// environment, and Bun without the shell's `BUN_OPTIONS`.
fn environment(engine: usize, options: &Options) -> Vec<CString> {
    let mut variables = std::env::vars().collect::<BTreeMap<_, _>>();
    match ENGINES[engine] {
        "quench" => {
            variables.insert(
                "TEST262_DIR".into(),
                repository().join("tests/test262").display().to_string(),
            );
            variables.insert(
                "TEST262_TEST_TIMEOUT_MS".into(),
                options.timeout.as_millis().to_string(),
            );
            variables.insert("QUENCH_EXECUTION_MODE".into(), options.mode.name().into());
        }
        "bun" => {
            variables.remove("BUN_OPTIONS");
            let jit = if options.mode == Mode::Jit { "1" } else { "0" };
            variables.insert("BUN_JSC_useJIT".into(), jit.into());
        }
        _ => {}
    }
    variables
        .into_iter()
        .filter_map(|(key, value)| CString::new(format!("{key}={value}")).ok())
        .collect()
}
