//! Case execution: each test file runs in its own process, scheduled over worker threads.

use std::{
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
use quench_test262::{
    HarnessCache, Test262Runner, Test262RuntimeHost, TestOutcome, execution_mode_flag,
    take_dynamic_source, take_execution_mode, worker_jobs,
};
use wait_timeout::ChildExt;

use super::{fail, test262_root};

const AOT_SERIAL_SOURCE_BYTES_ENV: &str = "TEST262_AOT_SERIAL_SOURCE_BYTES";

/// The inputs and shared state of one parallel case schedule.
struct CaseSchedule<'a> {
    executable: &'a Path,
    root: &'a Path,
    files: &'a [PathBuf],
    timeout: Duration,
    mode: ExecutionMode,
    dynamic_source: bool,
    serial_source_bytes: Option<u64>,
    jobs: usize,
    cursor: AtomicUsize,
    completed: AtomicUsize,
    outcomes: Mutex<Vec<Option<Result<(), String>>>>,
    // Large native compilations need the host's memory alone. Admission precedes
    // process creation, so time spent waiting never consumes a case's deadline.
    compilation_admission: RwLock<()>,
}

impl<'a> CaseSchedule<'a> {
    fn new(
        executable: &'a Path,
        root: &'a Path,
        files: &'a [PathBuf],
        timeout: Duration,
        mode: ExecutionMode,
        dynamic_source: bool,
    ) -> Result<Self, String> {
        Ok(Self {
            executable,
            root,
            files,
            timeout,
            mode,
            dynamic_source,
            serial_source_bytes: if mode == ExecutionMode::NativeOnly {
                aot_serial_source_bytes()?
            } else {
                None
            },
            jobs: worker_jobs().min(files.len().max(1)),
            cursor: AtomicUsize::new(0),
            completed: AtomicUsize::new(0),
            outcomes: Mutex::new((0..files.len()).map(|_| None).collect()),
            compilation_admission: RwLock::new(()),
        })
    }

    /// Run one case, exclusively when its source is large enough to compile alone.
    fn run_admitted(&self, path: &Path) -> Result<(), String> {
        let exclusive = self.serial_source_bytes.is_some_and(|threshold| {
            fs::metadata(path).map_or(true, |metadata| metadata.len() >= threshold)
        });
        if exclusive {
            let _admission = self
                .compilation_admission
                .write()
                .expect("compilation admission poisoned");
            self.run_process(path)
        } else {
            let _admission = self
                .compilation_admission
                .read()
                .expect("compilation admission poisoned");
            self.run_process(path)
        }
    }

    fn run_process(&self, path: &Path) -> Result<(), String> {
        run_case_process(
            self.executable,
            self.root,
            path,
            self.timeout,
            self.mode,
            self.dynamic_source,
        )
    }
}

/// Run every case in its own process across the worker threads; results keep the input order.
pub(super) fn run_parallel_cases(
    executable: &Path,
    root: &Path,
    files: &[PathBuf],
    timeout: Duration,
    mode: ExecutionMode,
    dynamic_source: bool,
) -> Result<Vec<Result<(), String>>, String> {
    let schedule = CaseSchedule::new(executable, root, files, timeout, mode, dynamic_source)?;
    let mut panicked = false;
    thread::scope(|scope| {
        let handles = (0..schedule.jobs)
            .map(|_| scope.spawn(|| run_case_worker(&schedule)))
            .collect::<Vec<_>>();
        panicked = handles.into_iter().any(|handle| handle.join().is_err());
    });
    if panicked {
        return Err("run-all case scheduler thread panicked".into());
    }
    ordered_results(schedule)
}

/// The outcome of every file in input order; a slot the schedule left empty is an error.
fn ordered_results(schedule: CaseSchedule<'_>) -> Result<Vec<Result<(), String>>, String> {
    let files = schedule.files;
    schedule
        .outcomes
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

/// Claim cases from the shared cursor until none remain, recording each outcome by index.
fn run_case_worker(schedule: &CaseSchedule<'_>) {
    loop {
        let index = schedule.cursor.fetch_add(1, Ordering::Relaxed);
        let Some(path) = schedule.files.get(index) else {
            break;
        };
        let result = schedule.run_admitted(path);
        schedule.outcomes.lock().expect("case results poisoned")[index] = Some(result);
        let count = schedule.completed.fetch_add(1, Ordering::Relaxed) + 1;
        if count.is_multiple_of(100) || count == schedule.files.len() {
            eprintln!(
                "run-all progress={count}/{} jobs={}",
                schedule.files.len(),
                schedule.jobs
            );
        }
    }
}

/// The byte threshold above which AOT cases compile one at a time, if configured.
pub(super) fn aot_serial_source_bytes() -> Result<Option<u64>, String> {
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

pub(super) fn run_case_entry() -> ExitCode {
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

/// Spawn one case process, its stderr piped for the outcome.
fn spawn_case_process(
    executable: &Path,
    root: &Path,
    path: &Path,
    mode: ExecutionMode,
    dynamic_source: bool,
) -> Result<Child, String> {
    Command::new(executable)
        .arg("--case")
        .args(execution_mode_flag(mode))
        .args(dynamic_source.then_some(quench_test262::DYNAMIC_SOURCE_FLAG))
        .arg(path)
        .env("TEST262_DIR", root)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Test262 case process spawn failed: {error}"))
}

pub(super) fn run_case_process(
    executable: &Path,
    root: &Path,
    path: &Path,
    timeout: Duration,
    mode: ExecutionMode,
    dynamic_source: bool,
) -> Result<(), String> {
    let mut child = spawn_case_process(executable, root, path, mode, dynamic_source)?;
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
