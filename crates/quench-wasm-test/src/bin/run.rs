//! Canonical Wasm testsuite runner on the shared VM, with exact per-directive reports.

use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use quench_wasm_test::TestSuite;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn main() -> ExitCode {
    match run() {
        Ok(passed) => {
            if passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(2)
        }
    }
}

const WORKER_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// What one run of the supervisor executes and writes.
struct RunSettings {
    report_path: PathBuf,
    mode: String,
    timeout_ms: u64,
}

/// The inputs, directive outcomes and file-level errors accumulated over the run.
#[derive(Default)]
struct Ledger {
    inputs: Vec<Value>,
    outcomes: Vec<Value>,
    file_errors: Vec<Value>,
}

/// The files one worker process writes beside the report.
struct WorkerArtifacts {
    report: PathBuf,
    stdout: PathBuf,
    stderr: PathBuf,
}

impl WorkerArtifacts {
    fn new(report_path: &Path, worker_index: usize) -> Self {
        let base =
            report_path.with_extension(format!("{}.{worker_index}.worker", std::process::id()));
        Self {
            report: base.with_extension("json"),
            stdout: base.with_extension("stdout"),
            stderr: base.with_extension("stderr"),
        }
    }

    fn remove(&self) -> Result<(), String> {
        for artifact in [&self.report, &self.stdout, &self.stderr] {
            if artifact.exists() {
                fs::remove_file(artifact).map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }
}

fn run() -> Result<bool, String> {
    if env::args_os().nth(1).is_some_and(|arg| arg == "--worker") {
        return run_worker();
    }
    let timeout_ms = file_timeout_ms()?;
    let binary = env::current_exe().map_err(|error| error.to_string())?;
    let binary_sha256 = sha256_of(&binary)?;
    let (settings, paths) = parse_arguments(env::args_os().skip(1), timeout_ms)?;
    let files = discover_wast_files(paths)?;
    let mut ledger = Ledger::default();
    for file in files {
        run_file(&mut ledger, &settings, file)?;
    }
    let total = ledger.outcomes.len();
    let passed = ledger
        .outcomes
        .iter()
        .filter(|r| r["outcome"] == "pass")
        .count();
    let failed = total - passed;
    if sha256_of(&binary)? != binary_sha256 {
        ledger
            .file_errors
            .push(json!({"path": binary, "error": "runner binary changed during execution"}));
    }
    let inventory_complete = ledger.file_errors.is_empty();
    let report = json!({
        "schema": 1, "engine": "quench", "suite": "wasm", "file_timeout_ms": timeout_ms, "total": total, "passed": passed, "failed": failed,
        "inventory_complete": inventory_complete, "file_errors": ledger.file_errors,
        "inputs": ledger.inputs, "outcomes": ledger.outcomes,
        "provenance": { "binary": binary, "binary_sha256": binary_sha256, "command": env::args_os().collect::<Vec<_>>() },
    });
    write_report(&settings.report_path, &report)?;
    println!(
        "shared Wasm: {total} total, {passed} passed, {failed} failed; report {}",
        settings.report_path.display()
    );
    Ok(total != 0 && failed == 0 && inventory_complete)
}

fn file_timeout_ms() -> Result<u64, String> {
    env::var("WASM_FILE_TIMEOUT_MS")
        .map_err(|_| "WASM_FILE_TIMEOUT_MS must be a positive file deadline")?
        .parse::<u64>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| "WASM_FILE_TIMEOUT_MS must be a positive file deadline".into())
}

fn sha256_of(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

/// The name of the mode a `-name` flag selects, if `arg` is one.
fn mode_flag(arg: &std::ffi::OsStr) -> Option<&str> {
    let text = arg.to_str()?;
    if !text.starts_with('-') {
        return None;
    }
    let name = text.trim_start_matches('-');
    quench_wasm_test::mode_named(name).is_some().then_some(name)
}

/// The usage line of the runner, listing the JIT modes it accepts.
fn usage() -> String {
    let jit_flags = quench_runtime::jit_mode::flags()
        .collect::<Vec<_>>()
        .join("|");
    format!("usage: run [{jit_flags}|--aot] [--report FILE] WAST_FILE_OR_DIRECTORY ...")
}

/// The runner's settings and the input paths named on the command line.
fn parse_arguments(
    mut args: impl Iterator<Item = std::ffi::OsString>,
    timeout_ms: u64,
) -> Result<(RunSettings, Vec<PathBuf>), String> {
    let mut report_path = PathBuf::from("target/iteration/wasm-shared-report.json");
    let mut paths = Vec::new();
    let mut mode = String::from("default");
    while let Some(arg) = args.next() {
        if let Some(name) = mode_flag(&arg) {
            mode = name.to_string();
        } else if arg == "--report" {
            report_path = args
                .next()
                .map(PathBuf::from)
                .ok_or("--report needs a path")?;
        } else {
            paths.push(PathBuf::from(arg));
        }
    }
    if paths.is_empty() {
        return Err(usage());
    }
    let settings = RunSettings {
        report_path,
        mode,
        timeout_ms,
    };
    Ok((settings, paths))
}

/// Adds the `.wast` files under `path` (a file or a directory tree) to `files`.
fn expand_input(path: PathBuf, files: &mut Vec<PathBuf>) -> Result<(), String> {
    if path.is_dir() {
        for entry in walkdir::WalkDir::new(&path) {
            let entry = entry.map_err(|error| error.to_string())?;
            if entry.file_type().is_file() && entry.path().extension().is_some_and(|e| e == "wast")
            {
                files.push(entry.into_path());
            }
        }
        Ok(())
    } else if path.is_file() && path.extension().is_some_and(|e| e == "wast") {
        files.push(path);
        Ok(())
    } else {
        Err(format!(
            "missing Wasm input or wrong extension: {}",
            path.display()
        ))
    }
}

/// The sorted, distinct `.wast` files of the inputs, which must not be empty.
fn discover_wast_files(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for path in paths {
        expand_input(path, &mut files)?;
    }
    files.sort();
    if files.is_empty() {
        return Err("no Wasm directives discovered: empty file scope".into());
    }
    let mut identities = HashSet::new();
    for file in &files {
        let canonical = file.canonicalize().map_err(|error| error.to_string())?;
        if !identities.insert(canonical) {
            return Err(format!("duplicate Wasm input: {}", file.display()));
        }
    }
    Ok(files)
}

fn run_file(ledger: &mut Ledger, settings: &RunSettings, file: PathBuf) -> Result<(), String> {
    let bytes = fs::read(&file).map_err(|error| error.to_string())?;
    ledger
        .inputs
        .push(json!({"path": file, "sha256": format!("{:x}", Sha256::digest(&bytes))}));
    let worker_index = ledger.inputs.len() - 1;
    let artifacts = WorkerArtifacts::new(&settings.report_path, worker_index);
    let (status, timed_out) = supervise_worker(&file, settings, &artifacts)?;
    let raw_stdout = fs::read_to_string(&artifacts.stdout).map_err(|error| error.to_string())?;
    let raw_stderr = fs::read_to_string(&artifacts.stderr).map_err(|error| error.to_string())?;
    ledger.inputs[worker_index]["execution"] = json!({"status": status.code(), "status_text": status.to_string(), "timed_out": timed_out, "stdout": raw_stdout, "stderr": raw_stderr});
    if timed_out || !status.success() {
        ledger.file_errors.push(json!({"path": file, "error": if timed_out { "timed_out" } else { "worker failed" }, "status": status.code()}));
    } else {
        collect_worker_outcomes(ledger, &file, &artifacts.report)?;
    }
    artifacts.remove()
}

/// Runs one worker process on `file` under the file deadline, returning its status and
/// whether the deadline stopped it.
fn supervise_worker(
    file: &Path,
    settings: &RunSettings,
    artifacts: &WorkerArtifacts,
) -> Result<(ExitStatus, bool), String> {
    if let Some(parent) = artifacts
        .report
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let stdout = fs::File::create(&artifacts.stdout).map_err(|error| error.to_string())?;
    let stderr = fs::File::create(&artifacts.stderr).map_err(|error| error.to_string())?;
    let started = Instant::now();
    let mut child = Command::new(env::current_exe().map_err(|error| error.to_string())?)
        .env(quench_wasm_test::EXECUTION_MODE_VARIABLE, &settings.mode)
        .arg("--worker")
        .arg(file)
        .arg(&artifacts.report)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .spawn()
        .map_err(|error| error.to_string())?;
    await_worker(&mut child, started, settings.timeout_ms)
}

/// Waits for `child` until it exits or `timeout_ms` has passed since `started`.
fn await_worker(
    child: &mut Child,
    started: Instant,
    timeout_ms: u64,
) -> Result<(ExitStatus, bool), String> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok((status, false)),
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.to_string());
            }
        }
        if started.elapsed() >= Duration::from_millis(timeout_ms) {
            let _ = child.kill();
            let status = child.wait().map_err(|error| error.to_string())?;
            return Ok((status, true));
        }
        thread::sleep(WORKER_POLL_INTERVAL);
    }
}

/// Records the directive outcomes a successful worker wrote to `worker_report`.
fn collect_worker_outcomes(
    ledger: &mut Ledger,
    file: &Path,
    worker_report: &Path,
) -> Result<(), String> {
    let worker: Value =
        serde_json::from_slice(&fs::read(worker_report).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    let results = worker
        .as_array()
        .ok_or("worker report is not an outcome array")?;
    if results.is_empty() {
        ledger
            .file_errors
            .push(json!({"path": file, "error": "empty directive discovery"}));
    }
    for result in results {
        if result["kind"] == "wast" {
            ledger
                .file_errors
                .push(json!({"path": file, "error": result["got"]}));
        }
        ledger.outcomes.push(result.clone());
    }
    Ok(())
}

fn write_report(report_path: &Path, report: &Value) -> Result<(), String> {
    if let Some(parent) = report_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let encoded = serde_json::to_vec_pretty(report).map_err(|error| error.to_string())?;
    fs::write(report_path, encoded).map_err(|error| error.to_string())
}

fn run_worker() -> Result<bool, String> {
    let mut args = env::args_os().skip(2);
    let file = args
        .next()
        .map(PathBuf::from)
        .ok_or("worker needs an input path")?;
    let output = args
        .next()
        .map(PathBuf::from)
        .ok_or("worker needs an output path")?;
    if args.next().is_some() {
        return Err("unexpected worker arguments".into());
    }
    let worker_file = file.clone();
    let report = thread::Builder::new()
        .stack_size(quench_stack::WORKER_STACK_SIZE)
        .spawn(move || {
            let suite = TestSuite::new(quench_wasm_test::testsuite_root());
            suite.run_file(&worker_file)
        })
        .map_err(|error| format!("could not reserve Wasm worker stack: {error}"))?
        .join()
        .map_err(|_| "Wasm worker panicked".to_owned())?;
    let outcomes = directive_outcomes(&file, report.results);
    fs::write(
        output,
        serde_json::to_vec(&outcomes).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    // The supervisor owns the verdict; a completed script can contain failures.
    Ok(true)
}

/// One JSON outcome per directive of `file`, keyed by its position in the script.
fn directive_outcomes(file: &Path, results: Vec<quench_wasm_test::DirectiveResult>) -> Vec<Value> {
    results
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            json!({
                "path": format!("{}#directive={index}", file.display()), "file": file, "stage": "wasm", "directive_index": index, "line": result.line,
                "kind": result.kind.as_str(), "outcome": if result.passed { "pass" } else { "failed" },
                "expected": result.expected, "got": result.got,
            })
        })
        .collect()
}
