//! Case execution: each test file runs in its own process, scheduled over worker threads.

use quench_test262::bounded_run::{Bounded, run_bounded};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, Stdio},
    sync::{
        RwLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use quench_runtime::ExecutionMode;
use quench_test262::{
    PoolFailure, Verdict, case_runner, execution_mode_flag, parallel_map, take_dynamic_source,
    take_execution_mode, test262_root, worker_jobs,
};

use super::fail;

const AOT_SERIAL_SOURCE_BYTES_ENV: &str = "TEST262_AOT_SERIAL_SOURCE_BYTES";

/// The inputs and shared state of one parallel case schedule.
struct CaseSchedule<'a> {
    executable: &'a Path,
    root: &'a Path,
    timeout: Duration,
    mode: ExecutionMode,
    dynamic_source: bool,
    serial_source_bytes: Option<u64>,
    jobs: usize,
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
            timeout,
            mode,
            dynamic_source,
            serial_source_bytes: if mode == ExecutionMode::NativeOnly {
                aot_serial_source_bytes()?
            } else {
                None
            },
            jobs: worker_jobs().min(files.len().max(1)),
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
    let completed = AtomicUsize::new(0);
    parallel_map(files, schedule.jobs, |path| {
        let result = schedule.run_admitted(path);
        let count = completed.fetch_add(1, Ordering::Relaxed) + 1;
        if count.is_multiple_of(100) || count == files.len() {
            eprintln!(
                "run-all progress={count}/{} jobs={}",
                files.len(),
                schedule.jobs
            );
        }
        result
    })
    .map_err(|failure| match failure {
        PoolFailure::WorkerPanicked => "run-all case scheduler thread panicked".to_string(),
        PoolFailure::ResultsPoisoned => "run-all case results poisoned".to_string(),
        PoolFailure::Omitted(index) => format!(
            "case scheduler omitted result for {}",
            files[index].display()
        ),
    })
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
fn outcome_exit(outcome: Verdict) -> ExitCode {
    match outcome {
        Verdict::Pass => ExitCode::SUCCESS,
        Verdict::Fail { reason } => {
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
    let (mut runner, mut harness) = match case_runner(&root, mode, dynamic_source) {
        Ok(parts) => parts,
        Err(error) => return fail(error),
    };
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
    let child = spawn_case_process(executable, root, path, mode, dynamic_source)?;
    match run_bounded(child, timeout)? {
        Bounded::Passed => Ok(()),
        Bounded::Failed(report) => Err(report),
        Bounded::TimedOut => Err(format!("timed_out after {}ms", timeout.as_millis())),
    }
}

