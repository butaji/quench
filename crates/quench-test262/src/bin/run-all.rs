use quench_test262::reporting::{case_outcome, normalize_failure};
use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, ChildStderr, Command, ExitCode, Stdio},
    sync::{
        Mutex, RwLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use quench_runtime::ExecutionMode;
use quench_test262::ratchet::{
    DEFAULT_RATCHET, PassSet, RATCHET_ENGINE, RATCHET_SCHEMA_VERSION,
    relative_test_path as report_path,
};
use quench_test262::waivers::{Adjudication, Waivers};
use quench_test262::{
    AOT_FLAG, HarnessCache, NO_JIT_FLAG, ResolvedStage, StageReport, Test262Runner,
    Test262RuntimeHost, TestOutcome, discover_js_files, execution_mode_flag, execution_mode_name,
    required_timeout_ms, resolve_stages, take_dynamic_source, take_execution_mode, worker_jobs,
};
use wait_timeout::ChildExt;

const DEFAULT_REPORT: &str = "target/test262-report.json";
const DEFAULT_AOT_REPORT: &str = "target/test262-report-aot.json";
const DEFAULT_AOT_DYNAMIC_REPORT: &str = "target/test262-report-aot-dynamic.json";
const AOT_SERIAL_SOURCE_BYTES_ENV: &str = "TEST262_AOT_SERIAL_SOURCE_BYTES";
const METADATA_TEST_BASENAMES: [&str; 4] = [
    "name.js",
    "length.js",
    "prop-desc.js",
    "not-a-constructor.js",
];

struct RatchetResult {
    verdict: &'static str,
    regressions: Vec<String>,
}

fn main() -> ExitCode {
    if let Err(error) = required_timeout_ms() {
        return fail(error);
    }
    if env::args().nth(1).as_deref() == Some("--case") {
        return match thread::Builder::new()
            .name("test262-case".into())
            .stack_size(quench_runtime::WORKER_STACK_SIZE)
            .spawn(run_case_entry)
        {
            Ok(worker) => worker.join().unwrap_or_else(|_| ExitCode::from(1)),
            Err(error) => fail(format!("test worker thread: {error}")),
        };
    }
    let handle = thread::Builder::new()
        .name("run-all-main".into())
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(run)
        .unwrap_or_else(|error| panic!("run-all thread: {error}"));
    handle.join().unwrap_or_else(|_| ExitCode::from(1))
}

fn run() -> ExitCode {
    let mut args = env::args().skip(1).collect::<Vec<_>>();
    if args.iter().any(|arg| arg == AOT_FLAG) && args.iter().any(|arg| arg == NO_JIT_FLAG) {
        return fail("choose one execution mode".into());
    }
    let dynamic_source = take_dynamic_source(&mut args);
    let mode = take_execution_mode(&mut args);
    if dynamic_source && mode != ExecutionMode::NativeOnly {
        return fail("--dynamic-source requires --aot".into());
    }
    let freeze_expected = match args.as_slice() {
        [] => false,
        [option] if option == "--freeze-expected-pass-set" => true,
        _ => {
            return fail(format!(
                "usage: run-all [{NO_JIT_FLAG}|{AOT_FLAG} [--dynamic-source]] [--freeze-expected-pass-set]"
            ));
        }
    };
    let root = env::var_os("TEST262_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("tests/test262"));
    let all_files = match discover_js_files(root.join("test")) {
        Ok(files) => files,
        Err(error) => return fail(error),
    };
    if freeze_expected && mode == ExecutionMode::NativeOnly {
        return fail("AOT qualification cannot freeze the interpreter baseline".into());
    }
    if freeze_expected {
        return match freeze_expected_pass_set(&root, &all_files) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => fail(error),
        };
    }
    let discovered = all_files.len();
    if discovered == 0 {
        return fail("Test262 inventory is empty".into());
    }
    if mode == ExecutionMode::NativeOnly {
        let Some(directory) = env::var_os("TEST262_CASE_REPORT_DIR").map(PathBuf::from) else {
            return fail(
                "AOT qualification requires TEST262_CASE_REPORT_DIR for variant accounting".into(),
            );
        };
        if directory.exists()
            && fs::read_dir(&directory).map_or(true, |mut entries| entries.next().is_some())
        {
            return fail(
                "AOT case report directory must be empty to prevent stale outcomes".into(),
            );
        }
        if let Err(error) = fs::create_dir_all(&directory) {
            return fail(format!("case report directory: {error}"));
        }
    }
    let files = match select_batch(all_files) {
        Ok(files) => files,
        Err(error) => return fail(error),
    };
    let stages = match resolve_stages(&root) {
        Ok(stages) => stages,
        Err(error) => return fail(error),
    };
    let executable = match env::current_exe() {
        Ok(executable) => executable,
        Err(error) => return fail(format!("run-all executable lookup failed: {error}")),
    };
    let timeout = match required_timeout_ms() {
        Ok(timeout) => Duration::from_millis(timeout),
        Err(error) => return fail(error),
    };
    let waivers = match Waivers::pinned() {
        Ok(waivers) => waivers,
        Err(error) => return fail(error),
    };
    let outcomes =
        match run_parallel_cases(&executable, &root, &files, timeout, mode, dynamic_source) {
            Ok(outcomes) => outcomes,
            Err(error) => return fail(error),
        };
    let test_root = root.join("test");
    let report = collect_report(&files, &outcomes, &waivers, &test_root);
    let full_inventory = env::var_os("TEST262_BATCH_SIZE").is_none();
    let ratchet = match if mode == ExecutionMode::NativeOnly {
        Ok(RatchetResult {
            verdict: "native-baseline-not-frozen",
            regressions: Vec::new(),
        })
    } else {
        update_ratchet(&root, &files, &outcomes, &report, timeout, full_inventory)
    } {
        Ok(ratchet) => ratchet,
        Err(error) => return fail(error),
    };
    if let Err(error) = write_report(
        &report,
        discovered,
        &root,
        &stages,
        &files,
        &outcomes,
        &waivers,
        &ratchet,
        timeout,
        mode,
        dynamic_source,
    ) {
        return fail(error);
    }
    println!(
        "mode={} passed={} waived={} failed={} total={} discovered={discovered} ratchet={}",
        execution_mode_name(mode),
        report.passed,
        report.waived.len(),
        report.failures.len(),
        report.total,
        ratchet.verdict
    );
    for (path, reason) in &report.failures {
        if waivers.group(&report_path(path, &test_root)).is_some() {
            eprintln!(
                "waiver mismatch {}: {reason}",
                report_path(path, &test_root)
            );
        }
    }
    if !ratchet.regressions.is_empty() {
        eprintln!("ratchet regressions={}", ratchet.regressions.len());
    }
    if report.failures.is_empty()
        && (mode != ExecutionMode::NativeOnly || report.failed == 0)
        && report.total == files.len()
        && ratchet.regressions.is_empty()
    {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn run_parallel_cases(
    executable: &Path,
    root: &Path,
    files: &[PathBuf],
    timeout: Duration,
    mode: ExecutionMode,
    dynamic_source: bool,
) -> Result<Vec<Result<(), String>>, String> {
    let cursor = AtomicUsize::new(0);
    let completed = AtomicUsize::new(0);
    let outcomes = Mutex::new((0..files.len()).map(|_| None).collect::<Vec<_>>());
    let jobs = worker_jobs().min(files.len().max(1));
    let serial_source_bytes = if mode == ExecutionMode::NativeOnly {
        aot_serial_source_bytes()?
    } else {
        None
    };
    // Large native compilations need the host's memory alone. Admission precedes
    // process creation, so time spent waiting never consumes a case's deadline.
    let compilation_admission = RwLock::new(());
    let mut panicked = false;
    thread::scope(|scope| {
        let handles = (0..jobs)
            .map(|_| {
                let cursor = &cursor;
                let completed = &completed;
                let outcomes = &outcomes;
                let compilation_admission = &compilation_admission;
                scope.spawn(move || {
                    loop {
                        let index = cursor.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = files.get(index) else {
                            break;
                        };
                        let exclusive = serial_source_bytes.is_some_and(|threshold| {
                            fs::metadata(path).map_or(true, |metadata| metadata.len() >= threshold)
                        });
                        let result = if exclusive {
                            let _admission = compilation_admission
                                .write()
                                .expect("compilation admission poisoned");
                            run_case_process(executable, root, path, timeout, mode, dynamic_source)
                        } else {
                            let _admission = compilation_admission
                                .read()
                                .expect("compilation admission poisoned");
                            run_case_process(executable, root, path, timeout, mode, dynamic_source)
                        };
                        outcomes.lock().expect("case results poisoned")[index] = Some(result);
                        let count = completed.fetch_add(1, Ordering::Relaxed) + 1;
                        if count.is_multiple_of(100) || count == files.len() {
                            eprintln!("run-all progress={count}/{} jobs={jobs}", files.len());
                        }
                    }
                })
            })
            .collect::<Vec<_>>();
        panicked = handles.into_iter().any(|handle| handle.join().is_err());
    });
    if panicked {
        return Err("run-all case scheduler thread panicked".into());
    }
    outcomes
        .into_inner()
        .map_err(|_| "run-all case results poisoned".to_string())?
        .into_iter()
        .enumerate()
        .map(|(index, outcome)| {
            outcome.ok_or_else(|| {
                format!(
                    "case scheduler omitted result for {}",
                    files[index].display()
                )
            })
        })
        .collect()
}

/// Raw counts plus the outcomes the run rejects after Node waivers.
fn collect_report(
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    waivers: &Waivers,
    test_root: &Path,
) -> StageReport {
    let mut report = StageReport::default();
    for (path, outcome) in files.iter().zip(outcomes) {
        report.total += 1;
        if outcome.is_ok() {
            report.passed += 1;
        } else {
            report.failed += 1;
        }
        match waivers.adjudicate(&report_path(path, test_root), outcome) {
            Adjudication::Pass => {}
            Adjudication::Waived(_) => report.waived.push(path.clone()),
            Adjudication::Failed(reason) => report.failures.push((path.clone(), reason)),
        }
    }
    report
}

fn aot_serial_source_bytes() -> Result<Option<u64>, String> {
    match env::var(AOT_SERIAL_SOURCE_BYTES_ENV) {
        Err(env::VarError::NotPresent) => Ok(None),
        Ok(value) => value
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .map(Some)
            .ok_or_else(|| format!("{AOT_SERIAL_SOURCE_BYTES_ENV} must be a positive byte count")),
        Err(error) => Err(format!("{AOT_SERIAL_SOURCE_BYTES_ENV}: {error}")),
    }
}

/// The test262 checkout: `TEST262_DIR`, or `tests/test262` beside the working directory.
fn test262_root() -> PathBuf {
    env::var_os("TEST262_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("tests/test262"))
}

/// The exit of a case: success for a pass, else its reason on stderr and a failure exit.
fn outcome_exit(outcome: TestOutcome) -> ExitCode {
    match outcome {
        TestOutcome::Pass => ExitCode::SUCCESS,
        TestOutcome::Fail { reason } => {
            eprintln!("{reason}");
            ExitCode::from(1)
        }
    }
}

fn run_case_entry() -> ExitCode {
    let mut args = env::args_os().skip(2).collect::<Vec<_>>();
    let dynamic_source = take_dynamic_source(&mut args);
    let mode = take_execution_mode(&mut args);
    if dynamic_source && mode != ExecutionMode::NativeOnly {
        return fail("--dynamic-source requires --aot".into());
    }
    let Some(path) = args.into_iter().next().map(PathBuf::from) else {
        return fail("--case requires a test path".into());
    };
    let root = test262_root();
    let host = match Test262RuntimeHost::new(mode).with_native_support(
        dynamic_source.then_some(quench_runtime::NativeImageSupport::DynamicSource),
    ) {
        Ok(host) => host,
        Err(error) => return fail(error),
    };
    let mut runner = Test262Runner::new(host);
    let mut harness = HarnessCache::new(root.join("harness"));
    // The bare failure is the case outcome, as run-stages' worker reports it.
    match runner.run_file_variants_with_cache(&path, &mut harness) {
        Ok(outcomes) => {
            if let Err(error) =
                quench_test262::reporting::write_variant_report(&root, &path, &outcomes)
            {
                return fail(error);
            }
            outcome_exit(quench_test262::aggregate_variants(&outcomes))
        }
        Err(failure) => {
            eprintln!("{failure}");
            ExitCode::from(1)
        }
    }
}

fn run_case_process(
    executable: &Path,
    root: &Path,
    path: &Path,
    timeout: Duration,
    mode: ExecutionMode,
    dynamic_source: bool,
) -> Result<(), String> {
    let mut child = Command::new(executable)
        .arg("--case")
        .args(execution_mode_flag(mode))
        .args(dynamic_source.then_some(quench_test262::DYNAMIC_SOURCE_FLAG))
        .arg(path)
        .env("TEST262_DIR", root)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Test262 case process spawn failed: {error}"))?;
    let stderr = child.stderr.take().expect("piped Test262 case stderr");
    let stderr_reader = drain_stderr(stderr);
    let status = match child.wait_timeout(timeout) {
        Ok(Some(status)) => status,
        Ok(None) => {
            terminate_case_process(&mut child, stderr_reader);
            return Err(format!("timed_out after {}ms", timeout.as_millis()));
        }
        Err(error) => {
            terminate_case_process(&mut child, stderr_reader);
            return Err(format!("Test262 case process wait failed: {error}"));
        }
    };
    let stderr = stderr_reader
        .join()
        .map_err(|_| "Test262 case stderr reader panicked".to_string())?
        .map_err(|error| format!("Test262 case stderr read failed: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(quench_test262::reporting::process_failure(
            status,
            String::from_utf8_lossy(&stderr).into_owned(),
        ))
    }
}

fn terminate_case_process(
    child: &mut Child,
    stderr_reader: thread::JoinHandle<std::io::Result<Vec<u8>>>,
) {
    let _ = child.kill();
    let _ = child.wait();
    let _ = stderr_reader.join();
}

fn drain_stderr(stderr: ChildStderr) -> thread::JoinHandle<std::io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut output = Vec::new();
        let mut stderr = stderr;
        stderr.read_to_end(&mut output)?;
        Ok(output)
    })
}

fn select_batch(files: Vec<PathBuf>) -> Result<Vec<PathBuf>, String> {
    let Some(size) = env::var_os("TEST262_BATCH_SIZE") else {
        return Ok(files);
    };
    let size = size
        .to_string_lossy()
        .parse::<usize>()
        .map_err(|_| "TEST262_BATCH_SIZE must be a positive integer".to_string())?;
    if size == 0 {
        return Err("TEST262_BATCH_SIZE must be a positive integer".into());
    }
    let index = env::var("TEST262_BATCH_INDEX")
        .unwrap_or_else(|_| "0".into())
        .parse::<usize>()
        .map_err(|_| "TEST262_BATCH_INDEX must be a non-negative integer".to_string())?;
    let start = index
        .checked_mul(size)
        .ok_or_else(|| "TEST262 batch index overflow".to_string())?;
    if start >= files.len() {
        return Err(format!(
            "TEST262 batch {index} starts at {start}, beyond discovered file count {}",
            files.len()
        ));
    }
    Ok(files.into_iter().skip(start).take(size).collect())
}

fn write_report(
    report: &StageReport,
    discovered: usize,
    root: &Path,
    stages: &[ResolvedStage],
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    waivers: &Waivers,
    ratchet: &RatchetResult,
    timeout: Duration,
    mode: ExecutionMode,
    dynamic_source: bool,
) -> Result<(), String> {
    let default_report = match mode {
        ExecutionMode::Interpreted => DEFAULT_REPORT.to_string(),
        ExecutionMode::Compiled => {
            format!("target/test262-report-{}.json", execution_mode_name(mode))
        }
        ExecutionMode::NativeOnly if dynamic_source => DEFAULT_AOT_DYNAMIC_REPORT.to_string(),
        ExecutionMode::NativeOnly => DEFAULT_AOT_REPORT.to_string(),
    };
    let path = env::var_os("TEST262_REPORT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default_report));
    let test_root = root.join("test");
    let failures = report
        .failures
        .iter()
        .map(|(path, reason)| {
            serde_json::json!({
                "path": report_path(path, &test_root),
                "reason": reason,
            })
        })
        .collect::<Vec<_>>();
    let mut stage_counts = BTreeMap::<String, (usize, usize, BTreeMap<String, usize>)>::new();
    let outcomes = files
        .iter()
        .zip(outcomes)
        .map(|(path, outcome)| {
            let stage = stage_for(path, stages);
            let counts = stage_counts.entry(stage.clone()).or_default();
            counts.0 += 1;
            match outcome {
                Ok(()) => counts.1 += 1,
                Err(reason) => *counts.2.entry(normalize_failure(reason)).or_default() += 1,
            }
            let relative = report_path(path, &test_root);
            let waiver = waivers.adjudicate(&relative, outcome).waiver();
            let mut record = case_outcome(relative, stage, outcome, waiver);
            record["variants"] = quench_test262::reporting::variant_report_path(root, path)
                .and_then(|path| fs::read(path).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_else(|| {
                    let metadata = fs::read_to_string(path).ok().and_then(|source| quench_test262::TestMetadata::parse(&source).ok());
                    serde_json::json!(metadata.map(|metadata| metadata.variants().into_iter().map(|variant| serde_json::json!({
                        "variant":variant.name(),"outcome":"not_completed","reason":outcome.as_ref().err(),
                    })).collect::<Vec<_>>()).unwrap_or_default())
                });
            record
        })
        .collect::<Vec<_>>();
    let mut variant_counts = BTreeMap::<String, usize>::new();
    let mut native_units = 0_u64;
    let mut native_functions = 0_u64;
    let mut native_object_bytes = 0_u64;
    let mut native_rejections = 0_u64;
    for record in &outcomes {
        for variant in record["variants"].as_array().into_iter().flatten() {
            *variant_counts
                .entry(
                    variant["outcome"]
                        .as_str()
                        .unwrap_or("not_completed")
                        .into(),
                )
                .or_default() += 1;
            native_rejections += variant["native_rejections"].as_u64().unwrap_or(0);
            for unit in variant["native_units"].as_array().into_iter().flatten() {
                native_units += 1;
                native_functions += unit["functions"].as_u64().unwrap_or(0);
                native_object_bytes += unit["object_bytes"].as_u64().unwrap_or(0);
            }
        }
    }
    let mut families = BTreeMap::<String, usize>::new();
    let mut metadata_families = BTreeMap::<String, usize>::new();
    for (_, reason) in &report.failures {
        *families.entry(normalize_failure(reason)).or_default() += 1;
    }
    for (path, _) in &report.failures {
        if let Some(basename) = metadata_test_basename(path) {
            *metadata_families.entry(basename).or_default() += 1;
        }
    }
    let stages = stage_counts
        .into_iter()
        .map(|(stage, (total, passed, families))| {
            (
                stage,
                serde_json::json!({
                    "total": total,
                    "passed": passed,
                    "failed": total - passed,
                    "families": families,
                }),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let binary =
        env::current_exe().map_err(|error| format!("runner executable lookup failed: {error}"))?;
    let (source_revision, source_dirty) = source_provenance();
    let value = serde_json::json!({
        "schema": 1,
        "engine": RATCHET_ENGINE,
        "provenance": {
            "test262_revision": Command::new("git").arg("-C").arg(root).args(["rev-parse", "HEAD"]).output().ok()
                .filter(|output| output.status.success()).map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned()),
            "source_revision": source_revision,
            "source_dirty": source_dirty,
            "binary": binary,
            "host": format!("{}-{}", env::consts::OS, env::consts::ARCH),
            "timeout_ms": timeout.as_millis(),
            "jobs": worker_jobs(),
            "aot_serial_source_bytes": if mode == ExecutionMode::NativeOnly { aot_serial_source_bytes()? } else { None },
            "execution_mode": execution_mode_name(mode),
        },
        "variant_counts": variant_counts,
        "native_qualification": (mode == ExecutionMode::NativeOnly).then(|| serde_json::json!({
            "units": native_units, "functions": native_functions, "object_bytes": native_object_bytes,
            "capability_rejections": native_rejections, "compiler_present_in_host": true,
            "separately_linked_executables": false,
            "dynamic_source": dynamic_source,
        })),
        "discovered": discovered,
        "total": report.total,
        "passed": report.passed,
        "failed": report.failed,
        "waived": report.waived.len(),
        "failures": failures,
        "families": families,
        "metadata_families": metadata_families,
        "stages": stages,
        "outcomes": outcomes,
        "ratchet": ratchet.verdict,
        "regressions": ratchet.regressions,
    });
    write_json(path, &value)
}

fn metadata_test_basename(path: &Path) -> Option<String> {
    let basename = path.file_name()?.to_str()?;
    METADATA_TEST_BASENAMES
        .contains(&basename)
        .then(|| basename.to_owned())
}

fn stage_for(path: &Path, stages: &[ResolvedStage]) -> String {
    stages
        .iter()
        .find(|stage| stage.owns_file(path, stages))
        .map_or_else(|| "unassigned".into(), |stage| stage.id.to_string())
}

// Explicit planning assumption: no case processes or observed outcomes are created.
fn freeze_expected_pass_set(root: &Path, files: &[PathBuf]) -> Result<(), String> {
    let path = env::var_os("TEST262_RATCHET")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_RATCHET));
    if path.exists() || files.is_empty() {
        return Err(
            "expected pass set requires a nonempty inventory and a new ratchet path".into(),
        );
    }
    let (revision, source_dirty) = source_provenance();
    let suite_revision = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|error| format!("suite revision: {error}"))?;
    if !suite_revision.status.success() {
        return Err("cannot identify the expected inventory's suite revision".into());
    }
    let baseline = serde_json::json!({
        "schema":RATCHET_SCHEMA_VERSION, "engine":RATCHET_ENGINE, "basis":"user_assumption",
        "provenance":{
            "source_revision":revision, "source_dirty":source_dirty,
            "suite_revision":String::from_utf8_lossy(&suite_revision.stdout).trim(),
        },
        "discovered":files.len(),
        "passes":files.iter().map(|path| report_path(path, &root.join("test"))).collect::<Vec<_>>(),
    });
    write_json(path.clone(), &baseline)?;
    println!(
        "next expected pass set={} basis=user_assumption path={}",
        files.len(),
        path.display()
    );
    Ok(())
}

fn update_ratchet(
    root: &Path,
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    report: &StageReport,
    timeout: Duration,
    full_inventory: bool,
) -> Result<RatchetResult, String> {
    let path = env::var_os("TEST262_RATCHET")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_RATCHET));
    let accepted = report.failures.is_empty();
    let test_root = root.join("test");
    let waived = report
        .waived
        .iter()
        .map(|path| report_path(path, &test_root))
        .collect::<HashSet<_>>();
    update_ratchet_at(
        &path,
        root,
        files,
        outcomes,
        accepted,
        &waived,
        timeout,
        full_inventory,
    )
}

/// `accepted` says every outcome passed or failed exactly as its Node waiver
/// records; a clean run freezes only the observed passes. A formerly passing
/// case that now fails as its waiver records (`waived`) is no regression: the
/// manifest records that Node arbitrated it.
#[allow(clippy::too_many_arguments)]
fn update_ratchet_at(
    path: &Path,
    root: &Path,
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    accepted: bool,
    waived: &HashSet<String>,
    timeout: Duration,
    full_inventory: bool,
) -> Result<RatchetResult, String> {
    if !full_inventory {
        return Ok(RatchetResult {
            verdict: "skipped_partial",
            regressions: Vec::new(),
        });
    }
    let had_baseline = path.exists();
    let test_root = root.join("test");
    let current_passes = files
        .iter()
        .zip(outcomes)
        .filter(|&(_path, outcome)| outcome.is_ok())
        .map(|(path, _outcome)| report_path(path, &test_root))
        .collect::<HashSet<_>>();
    let mut regressions = Vec::new();
    if path.exists() {
        let baseline = PassSet::read(path)?;
        if outcomes.len() == files.len() && !files.is_empty() {
            let settled = current_passes.union(waived).cloned().collect();
            regressions = baseline.regressions(&settled, |_| true);
        }
    }
    let clean = outcomes.len() == files.len() && accepted && !files.is_empty();
    if regressions.is_empty() && clean {
        let mut passes = current_passes.into_iter().collect::<Vec<_>>();
        passes.sort();
        let (revision, source_dirty) = source_provenance();
        let binary = env::current_exe()
            .map_err(|error| format!("runner executable lookup failed: {error}"))?;
        let baseline = serde_json::json!({
            "schema": RATCHET_SCHEMA_VERSION,
            "engine": RATCHET_ENGINE,
            "basis": "observed",
            "provenance": {
                "source_revision": revision,
                "source_dirty": source_dirty,
                "binary": binary,
                "host": format!("{}-{}", env::consts::OS, env::consts::ARCH),
                "timeout_ms": timeout.as_millis(),
                "jobs": worker_jobs(),
            },
            "discovered": files.len(),
            "passes": passes,
        });
        write_json(path.to_path_buf(), &baseline)?;
    }
    let verdict = if !regressions.is_empty() {
        "regressed"
    } else if clean && had_baseline {
        "clean"
    } else if clean {
        "baseline_created"
    } else if had_baseline {
        "incomplete"
    } else {
        "awaiting_baseline"
    };
    Ok(RatchetResult {
        verdict,
        regressions,
    })
}

fn source_provenance() -> (String, bool) {
    let revision = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".into());
    let dirty = Command::new("git")
        .args(["status", "--porcelain", "--untracked-files=no"])
        .output()
        .ok()
        .is_none_or(|output| !output.status.success() || !output.stdout.is_empty());
    (revision, dirty)
}

fn write_json(path: PathBuf, value: &serde_json::Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, format!("{value}\n"))
        .map_err(|error| format!("write {}: {error}", temporary.display()))?;
    fs::rename(&temporary, &path).map_err(|error| {
        format!(
            "replace Test262 report {} with {}: {error}",
            path.display(),
            temporary.display()
        )
    })
}

fn fail(error: String) -> ExitCode {
    eprintln!("FAIL: {error}");
    ExitCode::from(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quench_test262::reporting::classify_outcome;

    #[test]
    fn failure_families_normalize_values_and_numbers() {
        assert_eq!(
            normalize_failure("Expected SameValue(«17», «false») at 'fixture-42.js'"),
            "Expected SameValue(«…», «…») at '…'"
        );
    }

    #[test]
    fn metadata_failures_cluster_by_their_specified_basename() {
        assert_eq!(
            metadata_test_basename(Path::new("test/built-ins/Array/prototype/name.js")),
            Some("name.js".into())
        );
        assert_eq!(
            metadata_test_basename(Path::new("test/built-ins/TypedArray/prototype/length.js")),
            Some("length.js".into())
        );
        assert_eq!(
            metadata_test_basename(Path::new("test/built-ins/Array/prop-desc.js")),
            Some("prop-desc.js".into())
        );
        assert_eq!(
            metadata_test_basename(Path::new("test/built-ins/Array/prototype/set.js")),
            None
        );
        assert_eq!(
            metadata_test_basename(Path::new("test/built-ins/Array/not-a-constructor.js")),
            Some("not-a-constructor.js".into())
        );
    }

    #[test]
    fn case_failures_keep_timeout_and_crash_categories() {
        assert_eq!(classify_outcome("timed_out after 15ms"), "timed_out");
        assert_eq!(
            classify_outcome("case process exited with signal: 11"),
            "crashed"
        );
        assert_eq!(classify_outcome("quench runtime: TypeError"), "failed");
    }

    #[cfg(unix)]
    #[test]
    fn case_process_drains_large_stderr_before_deadline() {
        use std::os::unix::fs::PermissionsExt;

        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = env::temp_dir().join(format!("quench-test262-stderr-{unique}"));
        fs::create_dir_all(&directory).unwrap();
        let executable = directory.join("case-worker");
        fs::write(
            &executable,
            "#!/bin/sh\nhead -c 131072 /dev/zero >&2\nexit 1\n",
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        let fixture = directory.join("fixture.js");

        let failure = run_case_process(
            &executable,
            &directory,
            &fixture,
            Duration::from_secs(5),
            ExecutionMode::Interpreted,
            false,
        )
        .unwrap_err();

        assert_eq!(failure.len(), 131072);
        assert!(!failure.starts_with("timed_out"));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn ratchet_preserves_baseline_and_names_lost_passes() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = env::temp_dir().join(format!("quench-test262-ratchet-{unique}"));
        let baseline = directory.join("ratchet.json");
        let root = directory.join("suite");
        let files = [root.join("test/a.js"), root.join("test/b.js")];
        let timeout = Duration::from_millis(900_000);

        let first = update_ratchet_at(
            &baseline,
            &root,
            &files,
            &[Ok(()), Ok(())],
            true,
            &HashSet::new(),
            timeout,
            true,
        )
        .unwrap();
        assert_eq!(first.verdict, "baseline_created");
        assert!(first.regressions.is_empty());
        let mut saved: serde_json::Value =
            serde_json::from_slice(&fs::read(&baseline).unwrap()).unwrap();
        saved["test_marker"] = serde_json::json!("keep on incomplete run");
        fs::write(&baseline, format!("{saved}\n")).unwrap();

        let truncated = update_ratchet_at(
            &baseline,
            &root,
            &files,
            &[Ok(())],
            true,
            &HashSet::new(),
            timeout,
            true,
        )
        .unwrap();
        assert_eq!(truncated.verdict, "incomplete");
        assert!(truncated.regressions.is_empty());

        let added_file = root.join("test/c.js");
        let incomplete = update_ratchet_at(
            &baseline,
            &root,
            &[files[0].clone(), files[1].clone(), added_file],
            &[Ok(()), Ok(()), Err("new test failed".into())],
            false,
            &HashSet::new(),
            timeout,
            true,
        )
        .unwrap();
        assert_eq!(incomplete.verdict, "incomplete");
        assert!(incomplete.regressions.is_empty());
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(&baseline).unwrap()).unwrap();
        assert_eq!(saved["test_marker"], "keep on incomplete run");

        let second = update_ratchet_at(
            &baseline,
            &root,
            &files,
            &[Ok(()), Err("expected failure".into())],
            false,
            &HashSet::new(),
            timeout,
            true,
        )
        .unwrap();
        assert_eq!(second.verdict, "regressed");
        assert_eq!(second.regressions, ["b.js"]);

        let contents = fs::read_to_string(&baseline).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&contents).unwrap();
        assert_eq!(saved["passes"], serde_json::json!(["a.js", "b.js"]));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn accepted_waived_failures_freeze_only_observed_passes() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = env::temp_dir().join(format!("quench-test262-waived-{unique}"));
        let baseline = directory.join("ratchet.json");
        let root = directory.join("suite");
        let files = [root.join("test/a.js"), root.join("test/waived.js")];
        let waivers = Waivers::from_json(&serde_json::json!({
            "schema":1,"engine":"quench","groups":[{"id":"node","reason":"Node agrees",
            "cases":[{"path":"waived.js","failure":"FAIL: as Node"}]}]
        }))
        .unwrap();
        let test_root = root.join("test");
        let outcomes = [Ok(()), Err("FAIL: as Node".to_owned())];
        let report = collect_report(&files, &outcomes, &waivers, &test_root);
        assert_eq!(
            (report.passed, report.failed, report.waived.len()),
            (1, 1, 1)
        );
        assert!(report.failures.is_empty());
        let timeout = Duration::from_millis(900_000);
        let created = update_ratchet_at(
            &baseline,
            &root,
            &files,
            &outcomes,
            report.failures.is_empty(),
            &HashSet::new(),
            timeout,
            true,
        )
        .unwrap();
        assert_eq!(created.verdict, "baseline_created");
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(&baseline).unwrap()).unwrap();
        assert_eq!(saved["passes"], serde_json::json!(["a.js"]));

        // A case that passed when frozen and is now waived is settled, not lost.
        let all_passed = [Ok(()), Ok(())];
        update_ratchet_at(
            &baseline,
            &root,
            &files,
            &all_passed,
            true,
            &HashSet::new(),
            timeout,
            true,
        )
        .unwrap();
        let lost = update_ratchet_at(
            &baseline,
            &root,
            &files,
            &outcomes,
            true,
            &HashSet::new(),
            timeout,
            true,
        )
        .unwrap();
        assert_eq!(lost.regressions, ["waived.js"]);
        let waived = HashSet::from(["waived.js".to_owned()]);
        let settled = update_ratchet_at(
            &baseline, &root, &files, &outcomes, true, &waived, timeout, true,
        )
        .unwrap();
        assert!(settled.regressions.is_empty());

        let drifted = [Ok(()), Err("FAIL: different".to_owned())];
        let report = collect_report(&files, &drifted, &waivers, &test_root);
        assert_eq!(report.failures.len(), 1);
        let stale = [Ok(()), Ok(())];
        let report = collect_report(&files, &stale, &waivers, &test_root);
        assert!(report.failures[0].1.contains("now passes"));
        fs::remove_dir_all(directory).unwrap();
    }
}
