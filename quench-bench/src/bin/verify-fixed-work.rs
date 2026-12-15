//! Replay frozen instruction-guard inputs; a process exit alone is not completion.
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

const WORKERS: usize = 2;
/// A guarded fixture has exactly two run counts: N=0 and one positive count.
const GUARD_RUN_COUNTS: usize = 2;
/// Callgrind arguments: INPUT_DIR, FRESH_OUT_DIR, then the baseline and candidate binaries.
const CALLGRIND_ARGUMENT_COUNT: usize = 4;
/// Arguments of the default mode: INPUT_DIR, FRESH_OUT_DIR and at least one BINARY.
const DEFAULT_MODE_MIN_ARGUMENT_COUNT: usize = 3;
/// Arguments that precede the binaries: INPUT_DIR and FRESH_OUT_DIR.
const DIRECTORY_ARGUMENT_COUNT: usize = 2;
/// Hex digits of a SHA-256 digest.
const SHA256_HEX_LENGTH: usize = 64;
/// The percent of a full instruction count, the scale of the reported delta.
const PERCENT_POINTS: f64 = 100.0;
const CASE_TIMEOUT: Duration = Duration::from_secs(60);
const CALLGRIND_TIMEOUT: Duration = Duration::from_secs(600);
const INSTRUCTION_LIMIT_PERCENT: f64 = 1.0;
const POLL_INTERVAL: Duration = Duration::from_millis(10);

#[derive(Clone)]
struct Case {
    fixture: String,
    runs: usize,
    path: PathBuf,
    sha256: String,
}
#[derive(Clone)]
struct Job {
    binary_index: usize,
    binary: PathBuf,
    case: Case,
}

type GuardGroups = BTreeMap<String, Vec<(usize, PathBuf)>>;

fn hash(path: &Path) -> Result<String, String> {
    let output = Command::new("sha256sum")
        .stdin(Stdio::from(
            fs::File::open(path).map_err(|e| e.to_string())?,
        ))
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!("hash failed for {}", path.display()));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let hash = text.split_whitespace().next().unwrap_or("");
    if hash.len() != SHA256_HEX_LENGTH || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid SHA256 output".into());
    }
    Ok(hash.to_owned())
}

/// Splits a guard input stem `FIXTURE-N` into its fixture name and run count.
fn guard_input_key(path: &Path) -> Option<(String, usize)> {
    let (fixture, count) = path.file_stem()?.to_str()?.rsplit_once('-')?;
    Some((fixture.to_owned(), count.parse::<usize>().ok()?))
}

fn collect_guard_inputs(input: &Path) -> Result<GuardGroups, String> {
    let mut groups: GuardGroups = BTreeMap::new();
    for entry in fs::read_dir(input).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("js") {
            continue;
        }
        let Some((fixture, count)) = guard_input_key(&path) else {
            continue;
        };
        let runs = groups.entry(fixture).or_default();
        if runs.iter().any(|(existing, _)| *existing == count) {
            return Err("duplicate guard input".into());
        }
        runs.push((count, path));
    }
    Ok(groups)
}

fn guard_cases(groups: GuardGroups) -> Result<Vec<Case>, String> {
    let mut cases = Vec::new();
    for (fixture, mut runs) in groups {
        runs.sort_by_key(|(count, _)| *count);
        if runs.len() != GUARD_RUN_COUNTS || runs[0].0 != 0 {
            return Err(format!("{fixture} needs N=0 and one positive run count"));
        }
        for (runs, path) in runs {
            cases.push(Case {
                fixture: fixture.clone(),
                runs,
                sha256: hash(&path)?,
                path,
            });
        }
    }
    Ok(cases)
}

fn inventory(input: &Path) -> Result<Vec<Case>, String> {
    let groups = collect_guard_inputs(input)?;
    if groups.is_empty() {
        return Err("no fixed-work guard inputs".into());
    }
    guard_cases(groups)
}

fn command_for(job: &Job, callgrind: bool, instruction_log: &Path) -> Command {
    if !callgrind {
        return Command::new(&job.binary);
    }
    let mut log_option = OsString::from("--log-file=");
    log_option.push(instruction_log.as_os_str());
    let mut command = Command::new("valgrind");
    command
        .args(["--tool=callgrind", "--callgrind-out-file=/dev/null"])
        .arg(log_option)
        .arg(&job.binary);
    command
}

/// Waits for the child, killing it once `timeout` passes; the flag reports a timeout.
fn wait_for_exit(child: &mut Child, timeout: Duration) -> Result<(ExitStatus, bool), String> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok((status, false));
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            return Ok((child.wait().map_err(|e| e.to_string())?, true));
        }
        thread::sleep(POLL_INTERVAL);
    }
}

fn instruction_count(log_path: &Path) -> Result<Option<u64>, String> {
    let log = fs::read_to_string(log_path).map_err(|e| e.to_string())?;
    let counts = log
        .lines()
        .filter(|line| line.contains("I   refs:"))
        .filter_map(|line| {
            line.split_whitespace()
                .last()?
                .replace(',', "")
                .parse::<u64>()
                .ok()
        })
        .collect::<Vec<_>>();
    Ok(match counts.as_slice() {
        [count] => Some(*count),
        _ => None,
    })
}

/// The stdout, stderr and Callgrind log files of one case run.
fn case_paths(job: &Job, out: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let prefix = format!(
        "{}-{}-{}",
        job.binary_index, job.case.fixture, job.case.runs
    );
    (
        out.join(format!("{prefix}.stdout")),
        out.join(format!("{prefix}.stderr")),
        out.join(format!("{prefix}.callgrind.log")),
    )
}

fn timeout_for(callgrind: bool) -> Duration {
    if callgrind {
        CALLGRIND_TIMEOUT
    } else {
        CASE_TIMEOUT
    }
}

fn run(job: &Job, out: &Path, callgrind: bool) -> Result<Value, String> {
    let (stdout_path, stderr_path, instruction_log) = case_paths(job, out);
    let mut command = command_for(job, callgrind, &instruction_log);
    let timeout = timeout_for(callgrind);
    let mut child = command
        .arg(&job.case.path)
        .stdin(Stdio::null())
        .stdout(fs::File::create(&stdout_path).map_err(|e| e.to_string())?)
        .stderr(fs::File::create(&stderr_path).map_err(|e| e.to_string())?)
        .spawn()
        .map_err(|e| e.to_string())?;
    let (status, timed_out) = wait_for_exit(&mut child, timeout)?;
    let stdout = fs::read(&stdout_path).map_err(|e| e.to_string())?;
    let stderr = fs::read(&stderr_path).map_err(|e| e.to_string())?;
    let marker = format!("done {} {}", job.case.fixture, job.case.runs);
    let completed = String::from_utf8_lossy(&stdout)
        .lines()
        .any(|line| line == marker);
    let instructions = if callgrind {
        instruction_count(&instruction_log)?
    } else {
        None
    };
    Ok(json!({
        "binary_index":job.binary_index,"fixture":job.case.fixture,"runs":job.case.runs,
        "input":job.case.path,"input_sha256":job.case.sha256,"exit_code":status.code(),
        "timed_out":timed_out,"completion_marker":completed,"stderr_empty":stderr.is_empty(),
        "valid":status.success() && !timed_out && completed && stderr.is_empty()
            && (!callgrind || instructions.is_some_and(|count| count > 0)),
        "instructions":instructions,"instruction_log":if callgrind {Some(&instruction_log)} else {None},
        "stdout":stdout_path,"stderr":stderr_path
    }))
}

fn failure_row(job: &Job, error: String) -> Value {
    json!({"binary_index":job.binary_index,"fixture":job.case.fixture,"runs":job.case.runs,"valid":false,"error":error})
}

fn run_jobs(pending: VecDeque<Job>, out: &Path, callgrind: bool) -> Vec<Value> {
    let pending = Mutex::new(pending);
    let rows = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for _ in 0..WORKERS {
            scope.spawn(|| {
                loop {
                    let Some(job) = pending.lock().unwrap().pop_front() else {
                        break;
                    };
                    let row =
                        run(&job, out, callgrind).unwrap_or_else(|error| failure_row(&job, error));
                    rows.lock().unwrap().push(row);
                }
            });
        }
    });
    rows.into_inner().unwrap()
}

fn row_order(row: &Value) -> (Option<u64>, String, Option<u64>) {
    (
        row["binary_index"].as_u64(),
        row["fixture"].as_str().unwrap_or("").to_owned(),
        row["runs"].as_u64(),
    )
}

/// Hashes each binary (canonicalised) and queues every case against it.
fn plan_jobs(
    binary_args: &[OsString],
    cases: &[Case],
) -> Result<(Vec<Value>, VecDeque<Job>), String> {
    let mut binaries = Vec::new();
    let mut pending = VecDeque::new();
    for (index, path) in binary_args.iter().enumerate() {
        let path = fs::canonicalize(path).map_err(|e| e.to_string())?;
        binaries.push(json!({"path":path,"sha256":hash(&path)?}));
        pending.extend(cases.iter().map(|case| Job {
            binary_index: index,
            binary: path.clone(),
            case: case.clone(),
        }));
    }
    Ok((binaries, pending))
}

fn identities_unchanged(binaries: &[Value], cases: &[Case]) -> Result<bool, String> {
    let mut unchanged = true;
    for binary in binaries {
        unchanged &= hash(Path::new(binary["path"].as_str().unwrap()))?
            == binary["sha256"].as_str().unwrap();
    }
    for case in cases {
        unchanged &= hash(&case.path)? == case.sha256;
    }
    Ok(unchanged)
}

/// Reads the mode flag and checks the argument count; returns whether Callgrind mode is on.
fn split_mode(args: &mut Vec<OsString>) -> Result<bool, String> {
    let callgrind = args.first().is_some_and(|arg| arg == "--callgrind");
    if callgrind {
        args.remove(0);
    }
    if callgrind && args.len() != CALLGRIND_ARGUMENT_COUNT {
        return Err("Callgrind mode requires exactly a baseline and candidate".into());
    }
    if args.len() < DEFAULT_MODE_MIN_ARGUMENT_COUNT {
        return Err(
            "usage: verify-fixed-work [--callgrind] INPUT_DIR FRESH_OUT_DIR BINARY...".into(),
        );
    }
    Ok(callgrind)
}

fn host_report() -> Value {
    Command::new("uname")
        .arg("-a")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .into()
}

fn verifier_report() -> Result<Value, String> {
    let verifier_path = env::current_exe().map_err(|e| e.to_string())?;
    let verifier_sha256 = hash(&verifier_path)?;
    let revision = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    Ok(json!({"path":verifier_path,"sha256":verifier_sha256,"repository_revision":revision}))
}

fn report_kind(callgrind: bool) -> &'static str {
    if callgrind {
        "validated paired Callgrind instruction counts, not throughput or RSS"
    } else {
        "fixed-work correctness replay, not timing or instruction measurement"
    }
}

fn write_report(out: &Path, report: &Value) -> Result<(), String> {
    fs::write(
        out.join("report.json"),
        serde_json::to_vec_pretty(report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn execute() -> Result<bool, String> {
    let mut args: Vec<OsString> = env::args_os().skip(1).collect();
    let callgrind = split_mode(&mut args)?;
    let inputs = fs::canonicalize(&args[0]).map_err(|e| e.to_string())?;
    let cases = inventory(&inputs)?;
    fs::create_dir(&args[1]).map_err(|e| format!("output must be a fresh directory: {e}"))?;
    let out = fs::canonicalize(&args[1]).map_err(|e| e.to_string())?;
    let (binaries, pending) = plan_jobs(&args[DIRECTORY_ARGUMENT_COUNT..], &cases)?;
    let expected = pending.len();
    let mut rows = run_jobs(pending, &out, callgrind);
    rows.sort_by_key(row_order);
    let identities_unchanged = identities_unchanged(&binaries, &cases)?;
    let valid = identities_unchanged
        && rows.len() == expected
        && rows.iter().all(|row| row["valid"] == true);
    let comparisons = if callgrind && valid {
        instruction_comparisons(&cases, &rows)?
    } else {
        Vec::new()
    };
    let instruction_limit_met =
        (callgrind && valid).then(|| comparisons.iter().all(|row| row["within_limit"] == true));
    let host = host_report();
    let verifier = verifier_report()?;
    let report = json!({
        "kind": report_kind(callgrind),
        "verifier": verifier,
        "identities_unchanged":identities_unchanged,"binaries":binaries,"cases_per_binary":cases.len(),
        "expected_cases":expected,"all_valid":valid,"results":rows,"host":host,
        "cpu_limits":fs::read_to_string("/sys/fs/cgroup/cpu.max").ok(),
        "instruction_limit_percent":callgrind.then_some(INSTRUCTION_LIMIT_PERCENT),
        "instruction_limit_met":instruction_limit_met,"comparisons":comparisons
    });
    write_report(&out, &report)?;
    println!(
        "fixed-work verification: valid={valid}, instruction_limit_met={instruction_limit_met:?}, cases={expected}, report={}",
        out.join("report.json").display()
    );
    Ok(valid)
}

fn instruction_comparisons(cases: &[Case], rows: &[Value]) -> Result<Vec<Value>, String> {
    let mut comparisons = Vec::new();
    for case in cases.iter().filter(|case| case.runs > 0) {
        let count = |side: u64, runs: usize| -> Result<u64, String> {
            rows.iter()
                .find(|row| {
                    row["binary_index"] == side
                        && row["fixture"] == case.fixture
                        && row["runs"] == runs
                })
                .and_then(|row| row["instructions"].as_u64())
                .ok_or_else(|| "missing paired instruction count".into())
        };
        let base_startup = count(0, 0)?;
        let candidate_startup = count(1, 0)?;
        let base = count(0, case.runs)?
            .checked_sub(base_startup)
            .filter(|n| *n > 0)
            .ok_or("invalid baseline startup subtraction")?;
        let candidate = count(1, case.runs)?
            .checked_sub(candidate_startup)
            .filter(|n| *n > 0)
            .ok_or("invalid candidate startup subtraction")?;
        let delta = (candidate as f64 / base as f64 - 1.0) * PERCENT_POINTS;
        comparisons.push(json!({"fixture":case.fixture,"runs":case.runs,"base_startup":base_startup,
            "candidate_startup":candidate_startup,"base_per_run":base as f64 / case.runs as f64,
            "candidate_per_run":candidate as f64 / case.runs as f64,"delta_percent":delta,"within_limit":delta <= INSTRUCTION_LIMIT_PERCENT}));
    }
    Ok(comparisons)
}

fn main() -> std::process::ExitCode {
    const ERROR_EXIT_CODE: u8 = 2;
    match execute() {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => std::process::ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::from(ERROR_EXIT_CODE)
        }
    }
}
