//! Determinism comparison: run the same test262 fixture set in three modes
//! (individual, sequential, parallel) and write each mode's per-test outcome
//! to its own sorted file. The three files can then be diffed to verify the
//! runner is fully deterministic across modes.
//!
//! Usage: compare-runs [--target <test262-subdir>] [--filter <path-substring>] [--threads N]
//!
//! All three modes run the exact same discovered file list, in the exact same
//! sorted order. The only difference is how the runner is invoked:
//!   - individual: one fresh runner+cache per file, patch-style
//!   - sequential: one runner+cache, files iterated in order
//!   - parallel:   one runner+cache per worker, files split into chunks
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, Mutex},
    thread,
    time::Instant,
};

use quench_test262::{
    HarnessCache, Test262Runner, Test262RuntimeHost, TestMetadata, TestOutcome, discover_js_files,
    select_files,
};

use quench_test262::WORK_BATCH;

/// Tests that crash the runtime with a stack overflow independent of runner
/// state. These are real runtime bugs, not determinism issues; the comparison
/// skips them so the diff focuses on order/thread-induced divergence.
const CRASHED_AT_RUNTIME: &[&str] = &[
    "built-ins/Object/prototype/toString/proxy-revoked-during-get-call.js",
    "built-ins/Array/from/iter-set-elem-prop-non-writable.js",
    "built-ins/Proxy/apply/trap-is-undefined-target-is-proxy.js",
    "built-ins/Proxy/deleteProperty/call-parameters.js",
    "built-ins/Proxy/construct/trap-is-undefined-proto-from-cross-realm-newtarget.js",
    "built-ins/Proxy/construct/trap-is-null.js",
    "built-ins/Proxy/construct/trap-is-null-target-is-proxy.js",
    "built-ins/Proxy/construct/trap-is-undefined-no-property.js",
    "built-ins/Proxy/construct/trap-is-undefined.js",
    "built-ins/Proxy/construct/trap-is-undefined-proto-from-newtarget-realm.js",
    "built-ins/Proxy/construct/trap-is-missing-target-is-proxy.js",
    "built-ins/Function/internals/Construct/base-ctor-revoked-proxy.js",
];

#[path = "compare-runs/compare.rs"]
mod compare;

use compare::compare_outcomes;

fn is_crash_fixture(path: &Path) -> bool {
    let path_str = path.to_string_lossy();
    CRASHED_AT_RUNTIME
        .iter()
        .any(|needle| path_str.contains(needle))
}

#[derive(Default)]
struct Outcomes {
    passed: usize,
    failed: usize,
    per_test: Vec<(PathBuf, TestOutcome)>,
}

#[derive(Debug)]
struct Args {
    target: PathBuf,
    filters: Vec<String>,
    threads: usize,
    out_dir: PathBuf,
}

fn main() -> ExitCode {
    let arguments = env::args().skip(1).collect::<Vec<_>>();
    if arguments
        .first()
        .is_some_and(|argument| argument == "--reports")
    {
        return compare_saved_reports(&arguments[1..]);
    }
    if let Err(error) = required_timeout() {
        return fail(error);
    }
    let args = match parse_args() {
        Ok(args) => args,
        Err(error) => return fail(error),
    };
    let diff = match run_comparison(&args) {
        Ok(diff) => diff,
        Err(error) => return fail(error),
    };
    println!("{}", diff);
    let exit_code = if diff.starts_with("OK") { 0i32 } else { 1i32 };
    // Hard-exit so any leftover timeout workers from test runs don't keep
    // the process alive. The diff is already written; nothing of value
    // remains in those threads.
    std::process::exit(exit_code);
}

/// Runs the three modes over the selected fixtures, writes each mode's outcome and the
/// diff summary, and returns the diff summary text.
fn run_comparison(args: &Args) -> Result<String, String> {
    let root = test262_root();
    let files = select_target_files(&root, args)?;
    if let Err(error) = fs::create_dir_all(&args.out_dir) {
        return Err(format!("create out dir: {error}"));
    }
    let sources = load_test_sources(&files).map_err(|error| format!("load sources: {error}"))?;
    let sources: Vec<TestSource> = sources
        .into_iter()
        .filter(|source| !is_crash_fixture(&source.path))
        .collect();

    let ind_outcome = run_individual(&root, &sources);
    write_mode(&args.out_dir, "individual", &ind_outcome);
    let seq_outcome = run_sequential(&root, &sources);
    write_mode(&args.out_dir, "sequential", &seq_outcome);
    let par_outcome = run_parallel(&root, &sources, args.threads);
    write_mode(&args.out_dir, "parallel", &par_outcome);

    let diff_path = args.out_dir.join("diff-summary.txt");
    let diff = compare_outcomes(&ind_outcome, &seq_outcome, &par_outcome);
    fs::write(&diff_path, &diff).map_err(|error| format!("write diff: {error}"))?;
    Ok(diff)
}

fn select_target_files(root: &Path, args: &Args) -> Result<Vec<PathBuf>, String> {
    let target_dir = root.join(&args.target);
    let discovered =
        discover_js_files(&target_dir).map_err(|error| format!("discover: {error}"))?;
    let files = select_files(discovered, &target_dir, &args.filters);
    if files.is_empty() {
        return Err(format!("no tests found under {}", target_dir.display()));
    }
    println!(
        "target={} files={} threads={}",
        args.target.display(),
        files.len(),
        args.threads
    );
    Ok(files)
}

fn required_timeout() -> Result<std::time::Duration, String> {
    let timeout_ms = env::var("TEST262_TEST_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|timeout_ms| *timeout_ms > 0)
        .ok_or_else(|| {
            "TEST262_TEST_TIMEOUT_MS must be set to a positive timeout in milliseconds".to_string()
        })?; // AUDIT(TOD-2545 #4) open work order (do it, then delete this comment; never delete it unfixed): delete and call the shared runner_support::required_timeout_ms (runner_support.rs:143) converted to Duration.
    Ok(std::time::Duration::from_millis(timeout_ms))
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        target: PathBuf::from("test"),
        filters: Vec::new(),
        threads: thread::available_parallelism().map_or(1, |n| n.get()),
        out_dir: PathBuf::from("/tmp/quench-compare"),
    };
    let mut values = env::args().skip(1);
    while let Some(option) = values.next() {
        apply_option(&mut args, &option, &mut values)?;
    }
    args.threads = args.threads.max(1);
    Ok(args)
}

fn apply_option(
    args: &mut Args,
    option: &str,
    values: &mut impl Iterator<Item = String>,
) -> Result<(), String> {
    match option {
        "--target" => args.target = PathBuf::from(option_value(values, option)?),
        "--threads" => {
            args.threads = option_value(values, option)?
                .parse::<usize>()
                .map_err(|_| "invalid --threads value".to_string())?;
        }
        "--filter" => {
            let filter = option_value(values, option)?;
            if filter.is_empty() {
                return Err("--filter requires a non-empty value".into());
            }
            args.filters.push(filter);
        }
        "--out" => args.out_dir = PathBuf::from(option_value(values, option)?),
        other => return Err(format!("unknown option: {other}")),
    }
    Ok(())
}

fn option_value(values: &mut impl Iterator<Item = String>, option: &str) -> Result<String, String> {
    values
        .next()
        .ok_or_else(|| format!("{option} requires a value"))
}

fn test262_root() -> PathBuf {
    env::var_os("TEST262_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            let manifest = Path::new(env!("CARGO_MANIFEST_DIR")); // AUDIT(TOD-2545 #4) open work order (do it, then delete this comment; never delete it unfixed): replace with the shared runner_support::test262_root; keep the CARGO_MANIFEST_DIR fallback only if it is the one shared behavior.
            manifest
                .parent()
                .and_then(|p| p.parent())
                .map(|root| root.join("tests/test262"))
        })
        .unwrap_or_else(|| PathBuf::from("tests/test262"))
}

#[derive(Clone)]
struct TestSource {
    path: PathBuf,
    source: String,
    metadata: TestMetadata,
}

fn load_test_sources(files: &[PathBuf]) -> Result<Vec<TestSource>, String> {
    files
        .iter()
        .map(|path| {
            let source =
                fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
            let metadata = TestMetadata::parse(&source)
                .map_err(|e| format!("metadata {}: {e}", path.display()))?;
            Ok(TestSource {
                path: path.clone(),
                source,
                metadata,
            })
        })
        .collect()
}

fn run_individual(root: &Path, files: &[TestSource]) -> Outcomes {
    println!("mode=individual starting");
    let start = Instant::now();
    let mut outcomes = Outcomes::default();
    let harness_root = root.join("harness");
    for fixture in files {
        let outcome = dispatch_with_timeout(&harness_root, fixture.clone());
        record(outcome, &mut outcomes, &fixture.path);
    }
    println!(
        "mode=individual finished in {:?} passed={} failed={}",
        start.elapsed(),
        outcomes.passed,
        outcomes.failed
    );
    outcomes
}

fn run_sequential(root: &Path, files: &[TestSource]) -> Outcomes {
    println!("mode=sequential starting");
    let start = Instant::now();
    let mut outcomes = Outcomes::default();
    let mut runner = Test262Runner::new(Test262RuntimeHost::default());
    let mut cache = HarnessCache::new(root.join("harness"));
    for fixture in files {
        let outcome = dispatch_one(&mut runner, &mut cache, fixture);
        record(outcome, &mut outcomes, &fixture.path);
    }
    println!(
        "mode=sequential finished in {:?} passed={} failed={}",
        start.elapsed(),
        outcomes.passed,
        outcomes.failed
    );
    outcomes
}

fn run_parallel(root: &Path, files: &[TestSource], threads: usize) -> Outcomes {
    println!("mode=parallel starting threads={}", threads);
    let start = Instant::now();
    let files: Arc<Vec<TestSource>> = Arc::new(files.to_vec());
    let next = Arc::new(Mutex::new(0usize));
    let aggregated: Arc<Mutex<Outcomes>> = Arc::new(Mutex::new(Outcomes::default()));
    let mut handles = Vec::new();
    let harness_root = root.join("harness");
    for _ in 0..threads {
        let files = Arc::clone(&files);
        let next = Arc::clone(&next);
        let aggregated = Arc::clone(&aggregated);
        let harness_root = harness_root.clone();
        let handle = thread::Builder::new()
            .stack_size(quench_runtime::WORKER_STACK_SIZE)
            .spawn(move || drain_batches(&next, &files, &harness_root, &aggregated))
            .expect("spawn worker");
        handles.push(handle);
    }
    for handle in handles {
        handle.join().expect("worker join");
    }
    let outcomes = take_aggregated(aggregated);
    println!(
        "mode=parallel finished in {:?} passed={} failed={}",
        start.elapsed(),
        outcomes.passed,
        outcomes.failed
    );
    outcomes
}

/// A parallel worker: claims batches of `files` from `next` until none are left, dispatching
/// each fixture and recording its outcome in `aggregated`.
fn drain_batches(
    next: &Mutex<usize>,
    files: &[TestSource],
    harness_root: &Path,
    aggregated: &Mutex<Outcomes>,
) {
    loop {
        let start = {
            let mut guard = next.lock().unwrap();
            if *guard >= files.len() {
                break;
            }
            let value = *guard;
            *guard += WORK_BATCH;
            value
        };
        let stop = (start + WORK_BATCH).min(files.len());
        for fixture in &files[start..stop] {
            let outcome = dispatch_with_timeout(harness_root, fixture.clone());
            record(outcome, &mut aggregated.lock().unwrap(), &fixture.path);
        }
    }
}

/// The outcomes the workers recorded, once they have all finished.
fn take_aggregated(aggregated: Arc<Mutex<Outcomes>>) -> Outcomes {
    Arc::try_unwrap(aggregated)
        .map(|mutex| mutex.into_inner().unwrap())
        .unwrap_or_else(|arc| {
            let mut guard = arc.lock().unwrap();
            Outcomes {
                passed: guard.passed,
                failed: guard.failed,
                per_test: std::mem::take(&mut guard.per_test),
            }
        })
}

fn dispatch_one(
    runner: &mut Test262Runner<Test262RuntimeHost>,
    cache: &mut HarnessCache,
    fixture: &TestSource,
) -> Result<TestOutcome, String> {
    runner.run_test_with_cache_metadata_and_path(
        &fixture.source,
        &fixture.metadata,
        &fixture.path,
        cache,
    )
}

fn dispatch_with_timeout(harness_root: &Path, fixture: TestSource) -> Result<TestOutcome, String> {
    let harness_root = harness_root.to_path_buf(); // AUDIT(TOD-2545 #60) open work order (do it, then delete this comment; never delete it unfixed): route this timeout run through the one shared bounded-run primitive (argv, timeout, stderr to status plus output).
    let (sender, receiver) = std::sync::mpsc::channel();
    let handle = thread::Builder::new()
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(move || {
            let mut runner = Test262Runner::new(Test262RuntimeHost::default());
            let mut cache = HarnessCache::new(harness_root);
            let result = dispatch_one(&mut runner, &mut cache, &fixture);
            let _ = sender.send(result);
        })
        .expect("spawn timeout worker");
    let timeout = required_timeout()?;
    let outcome = match receiver.recv_timeout(timeout) {
        Ok(result) => result,
        Err(_) => Err("test execution timed out".to_string()),
    };
    // Detach the thread so its eventual completion doesn't block exit.
    // The leak is contained: the harness cache is small and the runtime has
    // no global state that survives the test262 main process.
    std::mem::forget(handle);
    outcome
}

fn record(outcome: Result<TestOutcome, String>, sink: &mut Outcomes, path: &Path) {
    match outcome {
        Ok(TestOutcome::Pass) => {
            sink.passed += 1;
            sink.per_test.push((path.to_path_buf(), TestOutcome::Pass));
        }
        Ok(TestOutcome::Fail { reason }) | Err(reason) => {
            sink.failed += 1;
            sink.per_test.push((
                path.to_path_buf(),
                TestOutcome::Fail {
                    reason: trim_reason(&reason),
                },
            ));
        }
    }
}

fn trim_reason(reason: &str) -> String {
    let trimmed = reason.trim();
    let mut text = trimmed.to_string();
    if text.len() > 200 {
        let boundary = text
            .char_indices()
            .map(|(i, _)| i)
            .take_while(|&i| i < 200)
            .last()
            .unwrap_or(0);
        text.truncate(boundary);
        text.push('…');
    }
    text
}

fn write_mode(out_dir: &Path, label: &str, outcomes: &Outcomes) {
    let path = out_dir.join(format!("{label}.txt"));
    let mut entries = outcomes.per_test.clone();
    entries.sort_by(|(left, _), (right, _)| left.cmp(right));
    let mut text = String::new();
    for (path, outcome) in &entries {
        match outcome {
            TestOutcome::Pass => text.push_str(&format!("PASS\t{}\n", path.display())),
            TestOutcome::Fail { reason } => {
                text.push_str(&format!("FAIL\t{}\t{reason}\n", path.display()))
            }
        }
    }
    fs::write(&path, text).expect("write mode output");
    println!("wrote {}", path.display());
}

fn fail<T: AsRef<str>>(message: T) -> ExitCode {
    eprintln!("FAIL: {}", message.as_ref());
    ExitCode::from(1)
}

fn compare_saved_reports(arguments: &[String]) -> ExitCode {
    let [before, after] = arguments else {
        return fail("usage: compare-runs --reports BEFORE AFTER");
    };
    let read = |path: &str| -> Result<serde_json::Value, String> {
        let bytes = fs::read(path).map_err(|error| format!("read {path}: {error}"))?;
        serde_json::from_slice(&bytes).map_err(|error| format!("parse {path}: {error}"))
    };
    let verdict = read(before).and_then(|before| {
        read(after).and_then(|after| quench_test262::reporting::compare_reports(&before, &after))
    });
    match verdict {
        Ok(regressions) => {
            println!("regressions={}", regressions.len());
            for path in &regressions {
                eprintln!("regression: {path}");
            }
            if regressions.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(error) => fail(error),
    }
}
