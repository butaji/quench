//! The cross-tier differential: seeded random programs (`quench-tier-corpus`) run under every
//! execution mode of one Quench binary, and every mode must exit alike and print the same digest.
//!
//! `--tier-differential --seed S --count N --quench BIN [--timeout-ms T] [--iterations I]
//! [--out-dir DIR] [--stress-bin PATH [--force-guards N]] [--fixtures DIR]`. A mismatching program
//! is saved to the output directory with a report of each mode's outcome. Modes: `--no-jit` (the
//! reference),
//! `--b-jit`, `--u-jit`, the default, and an AOT executable when `BIN compile` works. Every
//! process runs with `QUENCH_TRACE=js-jit`, whose `QUENCH_TIER_EVENTS` line says whether the JIT
//! engaged: a checked leg that never engaged is idle, one without the line is unreported. A refused
//! AOT compile is counted. `--stress-bin PATH` (built with `tier-stress`, compiling at the floor)
//! adds a checked `stress` leg. `--force-guards N` adds `force-K` legs running `PATH` with
//! `QUENCH_DEV=sync-compile,force-guard=K`: they must agree with the reference but are not checked
//! for engagement, since a forced guard may legitimately leave every run. `--fixtures DIR` also runs
//! every `*.js` file of DIR, sorted by name, through the same legs; a mismatch in one is saved as
//! `mismatch-<file stem>.js`.

use super::{QUENCH_DEV, TIER_RUN_TIMEOUT_MS, fail, usage};
use quench_tier_corpus::{DEFAULT_ITERATIONS, Options, Sink, generate, program_seed};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

pub(crate) const FLAG: &str = "--tier-differential";

const DEFAULT_SEED: u64 = 1;
const DEFAULT_COUNT: u64 = 20;
const STDERR_TAIL_BYTES: usize = 400;
const REFERENCE: &str = "no-jit";
const AOT_LABEL: &str = "aot";
const STRESS_LABEL: &str = "stress";
pub(crate) const TRACE_ENV: &str = "QUENCH_TRACE";
pub(crate) const TRACE_VALUE: &str = "js-jit";
/// The marker of the trace line that reports tier events on stderr.
pub(crate) const TIER_EVENTS_MARKER: &str = "QUENCH_TIER_EVENTS ";
const SIGKILL: i32 = 9;

/// Mode labels and the flag each adds to the command line; the reference comes first.
const MODES: &[(&str, Option<&str>)] = &[
    (REFERENCE, Some("--no-jit")),
    ("b-jit", Some("--b-jit")),
    ("u-jit", Some("--u-jit")),
    ("default", None),
];

struct Config {
    seed: u64,
    count: u64,
    quench: PathBuf,
    timeout: Duration,
    iterations: u32,
    out_dir: PathBuf,
    stress_bin: Option<PathBuf>,
    force_guards: u32,
    fixtures: Option<PathBuf>,
}

/// One process to run on the program: its label, binary, flag and forced-deopt setting.
struct Leg {
    label: String,
    binary: PathBuf,
    flag: Option<&'static str>,
    /// The `QUENCH_DEV` value, when the leg forces a guard.
    dev: Option<String>,
    /// Whether the leg must show engagement in its trace.
    checked: bool,
}

#[derive(PartialEq, Eq)]
struct Outcome {
    code: Option<i32>,
    stdout: String,
    stderr: String,
    /// Whether the JIT engaged, from the trace line; `None` when the line is absent.
    engaged: Option<bool>,
}

impl Outcome {
    /// Modes agree when they exit alike and print alike; stderr carries host noise.
    fn agrees_with(&self, other: &Self) -> bool {
        self.code == other.code && self.stdout == other.stdout
    }

    fn describe(&self) -> String {
        format!(
            "exit {:?}\nengaged {:?}\nstdout: {}\nstderr tail: {}",
            self.code,
            self.engaged,
            self.stdout.trim_end(),
            self.stderr
        )
    }
}

/// One leg's label and result; a checked leg must show engagement, the others only agree.
struct Run {
    label: String,
    checked: bool,
    outcome: Outcome,
}

/// What one program produced: a mismatch, an AOT refusal, and how many legs were idle.
struct ProgramResult {
    mismatch: bool,
    aot_refused: bool,
    idle: usize,
}

fn parse_value<T: std::str::FromStr>(value: Option<&String>, flag: &str) -> T {
    value
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| usage(&format!("{flag} requires a number")))
}

fn parse_path(value: Option<&String>, flag: &str) -> PathBuf {
    value
        .map(PathBuf::from)
        .unwrap_or_else(|| usage(&format!("{flag} requires a path")))
}

fn parse(args: &[String]) -> Config {
    let mut config = Config {
        seed: DEFAULT_SEED,
        count: DEFAULT_COUNT,
        quench: PathBuf::new(),
        timeout: Duration::from_millis(TIER_RUN_TIMEOUT_MS),
        iterations: DEFAULT_ITERATIONS,
        out_dir: std::env::temp_dir().join("quench-tier-differential"),
        stress_bin: None,
        force_guards: 0,
        fixtures: None,
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg != FLAG && !number_flag(&mut config, arg, args.next()) {
            usage(&format!("--tier-differential: unknown argument {arg}"));
        }
    }
    validated(config)
}

/// Sets the option `flag` names from `value`; false for a flag that is not the runner's.
fn number_flag(config: &mut Config, flag: &str, value: Option<&String>) -> bool {
    match flag {
        "--seed" => config.seed = parse_value(value, flag),
        "--count" => config.count = parse_value(value, flag),
        "--iterations" => config.iterations = parse_value(value, flag),
        "--force-guards" => config.force_guards = parse_value(value, flag),
        "--timeout-ms" => config.timeout = Duration::from_millis(parse_value(value, flag)),
        _ => return path_flag(config, flag, value),
    }
    true
}

/// Sets the path option `flag` names from `value`; false for a flag that is not one.
fn path_flag(config: &mut Config, flag: &str, value: Option<&String>) -> bool {
    match flag {
        "--quench" => config.quench = parse_path(value, flag),
        "--out-dir" => config.out_dir = parse_path(value, flag),
        "--stress-bin" => config.stress_bin = Some(parse_path(value, flag)),
        "--fixtures" => config.fixtures = Some(parse_path(value, flag)),
        _ => return false,
    }
    true
}

/// `config`, or the usage when it lacks what a run needs.
fn validated(config: Config) -> Config {
    if config.quench.as_os_str().is_empty() {
        usage("--tier-differential requires --quench BIN");
    }
    if config.force_guards > 0 && config.stress_bin.is_none() {
        usage("--force-guards requires --stress-bin PATH");
    }
    config
}

/// The unsigned number that follows `key` in `line`, when there is one.
fn counter(line: &str, key: &str) -> Option<u64> {
    let rest = &line[line.find(key)? + key.len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Whether the tier-events trace line in `stderr` reports engagement; `None` when it is absent.
fn parse_engaged(stderr: &str) -> Option<bool> {
    let line = stderr
        .lines()
        .find(|line| line.contains(TIER_EVENTS_MARKER))?;
    // The default and u-jit modes may run the whole script as its residual program instead.
    if counter(line, "\"residual\":").is_some_and(|runs| runs > 0) {
        return Some(true);
    }
    let entered = counter(line, "\"entered\":")?;
    let osr_entered = counter(line, "\"osr_entered\":")?;
    let osr_left = counter(line, "\"osr_left\":")?;
    Some(entered > 0 || osr_entered + osr_left > 0)
}

/// Runs `command` to completion or kills it at the timeout (reported as no exit code).
fn run_command(mut command: Command, timeout: Duration) -> Outcome {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = command
        .spawn()
        .unwrap_or_else(|error| fail(&format!("cannot run {:?}: {error}", command.get_program())));
    let pid = child.id() as i32;
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || sender.send(child.wait_with_output()));
    let output = receiver.recv_timeout(timeout).unwrap_or_else(|_| {
        // SAFETY: `pid` names the child this function spawned and has not yet reaped.
        unsafe { libc::kill(pid, SIGKILL) };
        receiver.recv().expect("reaper thread")
    });
    let output = output.unwrap_or_else(|error| fail(&format!("wait failed: {error}")));
    // The engagement line may sit anywhere in the full stderr, so it is parsed before truncation.
    let engaged = parse_engaged(&String::from_utf8_lossy(&output.stderr));
    let tail_start = output.stderr.len().saturating_sub(STDERR_TAIL_BYTES);
    Outcome {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr[tail_start..]).into_owned(),
        engaged,
    }
}

/// Runs one leg on `file` with the js-jit trace on.
fn run_leg(config: &Config, leg: &Leg, file: &Path) -> Run {
    let mut command = Command::new(&leg.binary);
    command.args(leg.flag).arg(file).env(TRACE_ENV, TRACE_VALUE);
    if let Some(dev) = &leg.dev {
        command.env(QUENCH_DEV, dev);
    }
    Run {
        label: leg.label.clone(),
        checked: leg.checked,
        outcome: run_command(command, config.timeout),
    }
}

/// The process legs in run order: the modes, then the stress leg and its forced guards.
fn legs(config: &Config) -> Vec<Leg> {
    let mut legs: Vec<Leg> = MODES
        .iter()
        .map(|&(label, flag)| Leg {
            label: label.to_string(),
            binary: config.quench.clone(),
            flag,
            dev: None,
            checked: label != REFERENCE,
        })
        .collect();
    if let Some(binary) = &config.stress_bin {
        legs.push(Leg {
            label: STRESS_LABEL.to_string(),
            binary: binary.clone(),
            flag: None,
            dev: None,
            checked: true,
        });
        legs.extend((0..config.force_guards).map(|guard| Leg {
            label: format!("force-{guard}"),
            binary: binary.clone(),
            flag: None,
            dev: Some(format!("sync-compile,force-guard={guard}")),
            checked: false,
        }));
    }
    legs
}

/// Compiles `file` to an executable and runs it; `None` when the binary cannot compile.
fn run_aot(config: &Config, file: &Path) -> Option<Outcome> {
    let image = file.with_extension("aot");
    let mut compile = Command::new(&config.quench);
    compile.arg("compile").arg(file).arg("-o").arg(&image);
    let built = run_command(compile, config.timeout);
    if built.code != Some(0) || !image.exists() {
        eprintln!(
            "{}: AOT compile refused or failed; the AOT mode is skipped",
            file.display()
        );
    }
    let outcome = (built.code == Some(0) && image.exists())
        .then(|| run_command(Command::new(&image), config.timeout));
    let _ = fs::remove_file(&image);
    outcome
}

/// Every leg's result in run order, and whether an AOT compile was refused (AOT was supported).
fn run_all(config: &Config, file: &Path, aot: bool) -> (Vec<Run>, bool) {
    let mut runs: Vec<Run> = legs(config)
        .iter()
        .map(|leg| run_leg(config, leg, file))
        .collect();
    let mut refused = false;
    if aot {
        match run_aot(config, file) {
            Some(outcome) => runs.push(Run {
                label: AOT_LABEL.to_string(),
                checked: false,
                outcome,
            }),
            None => refused = true,
        }
    }
    (runs, refused)
}

/// The labels of the legs whose outcome differs from the reference, which is the first run.
fn mismatches(runs: &[Run]) -> Vec<&str> {
    let reference = &runs[0].outcome;
    runs[1..]
        .iter()
        .filter(|run| !run.outcome.agrees_with(reference))
        .map(|run| run.label.as_str())
        .collect()
}

/// The checked legs that never engaged (idle), and those whose trace line is absent (unreported).
fn engagement(runs: &[Run]) -> (Vec<&str>, Vec<&str>) {
    let mut idle = Vec::new();
    let mut unreported = Vec::new();
    for run in runs.iter().filter(|run| run.checked) {
        match run.outcome.engaged {
            Some(false) => idle.push(run.label.as_str()),
            None => unreported.push(run.label.as_str()),
            Some(true) => {}
        }
    }
    (idle, unreported)
}

/// The per-program status: the verdict, then any AOT refusal, idle and unreported legs.
fn status_text(bad: &[&str], refused: bool, idle: &[&str], unreported: &[&str]) -> String {
    let mut text = if bad.is_empty() {
        "ok".to_string()
    } else {
        format!("MISMATCH {}", bad.join(","))
    };
    if refused {
        text.push_str(" aot-refused");
    }
    if !idle.is_empty() {
        text.push_str(&format!(" idle={}", idle.join(",")));
    }
    if !unreported.is_empty() {
        text.push_str(&format!(" unreported={}", unreported.join(",")));
    }
    text
}

/// Saves a mismatching program as `mismatch-NAME.js`, with a `.txt` report of every leg.
fn save_failure(
    config: &Config,
    name: &str,
    source: &str,
    features: &str,
    runs: &[Run],
    bad: &[&str],
) -> PathBuf {
    let path = config.out_dir.join(format!("mismatch-{name}.js"));
    fs::write(&path, source).unwrap_or_else(|error| fail(&format!("{}: {error}", path.display())));
    let report: String = runs
        .iter()
        .map(|run| format!("== {}\n{}\n", run.label, run.outcome.describe()))
        .collect();
    let header = format!(
        "features: {features}\nmismatching modes: {}\n",
        bad.join(",")
    );
    let _ = fs::write(path.with_extension("txt"), header + &report);
    path
}

/// A binary supports AOT when it compiles a trivial program and the image runs.
fn probe_aot(config: &Config, scratch: &Path) -> bool {
    let file = scratch.join("probe.js");
    fs::write(&file, "console.log('digest', 0);\n")
        .unwrap_or_else(|error| fail(&error.to_string()));
    run_aot(config, &file).is_some_and(|outcome| outcome.code == Some(0))
}

/// Runs the generated programs, then every fixture; the exit status is non-zero on any mismatch.
/// Refusals and idle legs are counted in the summary but do not change the status.
pub(crate) fn run(args: &[String]) -> i32 {
    let config = parse(args);
    fs::create_dir_all(&config.out_dir)
        .unwrap_or_else(|error| fail(&format!("{}: {error}", config.out_dir.display())));
    let aot = probe_aot(&config, &config.out_dir);
    println!(
        "tier differential: seed {} count {} aot {}",
        config.seed,
        config.count,
        if aot { "yes" } else { "unsupported" }
    );
    let mut results = generated_results(&config, aot);
    if let Some(dir) = &config.fixtures {
        results.extend(
            fixture_files(dir)
                .iter()
                .map(|path| fixture_result(&config, aot, path)),
        );
    }
    let failures = results.iter().filter(|result| result.mismatch).count();
    let refused = results.iter().filter(|result| result.aot_refused).count();
    let idle: usize = results.iter().map(|result| result.idle).sum();
    println!(
        "tier differential: {failures} mismatch(es), {refused} aot refusal(s), {idle} idle leg(s) in {} program(s)",
        results.len()
    );
    i32::from(failures > 0)
}

/// The corpus programs of `config`'s seed, each run through every leg.
fn generated_results(config: &Config, aot: bool) -> Vec<ProgramResult> {
    let options = Options {
        iterations: config.iterations,
        sink: Sink::Print,
    };
    (0..config.count)
        .map(|index| {
            let program = generate(program_seed(config.seed, index), options);
            let features = program.features.join(",");
            let label = format!("{index}: seed {:016x} [{features}]", program.seed);
            let name = format!("{:016x}", program.seed);
            run_case(config, aot, &label, &name, &program.source, &features)
        })
        .collect()
}

/// The fixture at `path` run through every leg.
fn fixture_result(config: &Config, aot: bool, path: &Path) -> ProgramResult {
    let source = fs::read_to_string(path)
        .unwrap_or_else(|error| fail(&format!("{}: {error}", path.display())));
    let label = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    run_case(config, aot, label, name, &source, "")
}

/// The `*.js` files of `dir`, sorted by name.
fn fixture_files(dir: &Path) -> Vec<PathBuf> {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|error| fail(&format!("{}: {error}", dir.display())));
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "js"))
        .collect();
    files.sort();
    files
}

/// Runs one program's source through every leg and prints its status line after `label`. A
/// mismatch is saved as `mismatch-NAME.js`, with `features` in its report.
fn run_case(
    config: &Config,
    aot: bool,
    label: &str,
    name: &str,
    source: &str,
    features: &str,
) -> ProgramResult {
    let file = config.out_dir.join(format!("current-{name}.js"));
    fs::write(&file, source).unwrap_or_else(|error| fail(&error.to_string()));
    let (runs, refused) = run_all(config, &file, aot);
    let _ = fs::remove_file(&file);
    let bad = mismatches(&runs);
    let (idle, unreported) = engagement(&runs);
    println!("{label} {}", status_text(&bad, refused, &idle, &unreported));
    let mismatch = !bad.is_empty();
    if mismatch {
        let path = save_failure(config, name, source, features, &runs, &bad);
        println!("  saved {}", path.display());
    }
    ProgramResult {
        mismatch,
        aot_refused: refused,
        idle: idle.len(),
    }
}

#[cfg(test)]
mod tests;
