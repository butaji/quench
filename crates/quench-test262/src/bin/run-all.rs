#[path = "run-all/cases.rs"]
mod cases;
#[path = "run-all/ratchet.rs"]
mod ratchet;
#[path = "run-all/report.rs"]
mod report;
#[cfg(test)]
#[path = "run-all/tests.rs"]
mod tests;

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
    thread,
    time::Duration,
};

use cases::{run_case_entry, run_parallel_cases};
use quench_runtime::ExecutionMode;
use quench_test262::ratchet::relative_test_path as report_path;
use quench_test262::waivers::Waivers;
use quench_test262::{
    AOT_FLAG, NO_JIT_FLAG, ResolvedStage, StageReport, discover_js_files, execution_mode_name,
    required_timeout_ms, resolve_stages, take_dynamic_source, take_execution_mode, test262_root,
};
use ratchet::{freeze_expected_pass_set, update_ratchet};
use report::{collect_report, write_report};

struct RatchetResult {
    verdict: RatchetVerdict,
    regressions: Vec<String>,
}

/// The state this run left the expected pass set in; `name` is its spelling in the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RatchetVerdict {
    NativeBaselineNotFrozen,
    SkippedPartial,
    Regressed,
    Clean,
    BaselineCreated,
    Incomplete,
    AwaitingBaseline,
}

impl RatchetVerdict {
    fn name(self) -> &'static str {
        match self {
            Self::NativeBaselineNotFrozen => "native-baseline-not-frozen",
            Self::SkippedPartial => "skipped_partial",
            Self::Regressed => "regressed",
            Self::Clean => "clean",
            Self::BaselineCreated => "baseline_created",
            Self::Incomplete => "incomplete",
            Self::AwaitingBaseline => "awaiting_baseline",
        }
    }
}

/// The switches `run` accepts once the execution-mode flags are removed.
struct RunOptions {
    mode: ExecutionMode,
    dynamic_source: bool,
    freeze_expected: bool,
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
    let options = match parse_run_options(&mut args) {
        Ok(options) => options,
        Err(error) => return fail(error),
    };
    let root = test262_root();
    let all_files = match discover_js_files(root.join("test")) {
        Ok(files) => files,
        Err(error) => return fail(error),
    };
    if options.freeze_expected && options.mode == ExecutionMode::NativeOnly {
        return fail("AOT qualification cannot freeze the interpreter baseline".into());
    }
    if options.freeze_expected {
        return match freeze_expected_pass_set(&root, &all_files) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => fail(error),
        };
    }
    match measure(&root, all_files, options) {
        Ok(code) => code,
        Err(error) => fail(error),
    }
}

/// Parse the execution switches and the optional freeze flag; mode switches are removed.
fn parse_run_options(args: &mut Vec<String>) -> Result<RunOptions, String> {
    if args.iter().any(|arg| arg == AOT_FLAG) && args.iter().any(|arg| arg == NO_JIT_FLAG) {
        return Err("choose one execution mode".into());
    }
    let dynamic_source = take_dynamic_source(args);
    let mode = take_execution_mode(args);
    if dynamic_source && mode != ExecutionMode::NativeOnly {
        return Err("--dynamic-source requires --aot".into());
    }
    let freeze_expected = match args.as_slice() {
        [] => false,
        [option] if option == "--freeze-expected-pass-set" => true,
        _ => {
            return Err(format!(
                "usage: run-all [{NO_JIT_FLAG}|{AOT_FLAG} [--dynamic-source]] [--freeze-expected-pass-set]"
            ));
        }
    };
    Ok(RunOptions {
        mode,
        dynamic_source,
        freeze_expected,
    })
}

/// Everything a run needs before its first case starts.
struct RunPlan {
    discovered: usize,
    files: Vec<PathBuf>,
    stages: Vec<ResolvedStage>,
    executable: PathBuf,
    timeout: Duration,
    waivers: Waivers,
}

/// Run every selected case, then write the report and grade the outcomes.
fn measure(root: &Path, all_files: Vec<PathBuf>, options: RunOptions) -> Result<ExitCode, String> {
    let (mode, dynamic_source) = (options.mode, options.dynamic_source);
    let plan = plan_run(root, all_files, mode)?;
    let outcomes = run_parallel_cases(
        &plan.executable,
        root,
        &plan.files,
        plan.timeout,
        mode,
        dynamic_source,
    )?;
    let test_root = root.join("test");
    let report = collect_report(&plan.files, &outcomes, &plan.waivers, &test_root);
    let ratchet = ratchet_for(mode, root, &plan.files, &outcomes, &report, plan.timeout)?;
    write_report(
        &report,
        plan.discovered,
        root,
        &plan.stages,
        &plan.files,
        &outcomes,
        &plan.waivers,
        &ratchet,
        plan.timeout,
        mode,
        dynamic_source,
    )?;
    Ok(grade(
        mode,
        plan.discovered,
        &report,
        &ratchet,
        &plan.waivers,
        &test_root,
        plan.files.len(),
    ))
}

fn plan_run(root: &Path, all_files: Vec<PathBuf>, mode: ExecutionMode) -> Result<RunPlan, String> {
    let discovered = all_files.len();
    if discovered == 0 {
        return Err("Test262 inventory is empty".into());
    }
    if mode == ExecutionMode::NativeOnly {
        prepare_case_report_directory()?;
    }
    let files = select_batch(all_files)?;
    let stages = resolve_stages(root)?;
    let executable =
        env::current_exe().map_err(|error| format!("run-all executable lookup failed: {error}"))?;
    let timeout = Duration::from_millis(required_timeout_ms()?);
    let waivers = Waivers::pinned()?;
    Ok(RunPlan {
        discovered,
        files,
        stages,
        executable,
        timeout,
        waivers,
    })
}

/// The ratchet verdict of this run; native qualification never freezes a baseline.
fn ratchet_for(
    mode: ExecutionMode,
    root: &Path,
    files: &[PathBuf],
    outcomes: &[Result<(), String>],
    report: &StageReport,
    timeout: Duration,
) -> Result<RatchetResult, String> {
    if mode == ExecutionMode::NativeOnly {
        return Ok(RatchetResult {
            verdict: RatchetVerdict::NativeBaselineNotFrozen,
            regressions: Vec::new(),
        });
    }
    let full_inventory = env::var_os("TEST262_BATCH_SIZE").is_none();
    update_ratchet(root, files, outcomes, report, timeout, full_inventory)
}

/// Print the run summary and waiver mismatches, then choose the exit status.
fn grade(
    mode: ExecutionMode,
    discovered: usize,
    report: &StageReport,
    ratchet: &RatchetResult,
    waivers: &Waivers,
    test_root: &Path,
    file_count: usize,
) -> ExitCode {
    println!(
        "mode={} passed={} waived={} failed={} total={} discovered={discovered} ratchet={}",
        execution_mode_name(mode),
        report.passed,
        report.waived.len(),
        report.failures.len(),
        report.total,
        ratchet.verdict.name()
    );
    for (path, reason) in &report.failures {
        if waivers.group(&report_path(path, test_root)).is_some() {
            eprintln!("waiver mismatch {}: {reason}", report_path(path, test_root));
        }
    }
    if !ratchet.regressions.is_empty() {
        eprintln!("ratchet regressions={}", ratchet.regressions.len());
    }
    if report.failures.is_empty()
        && (mode != ExecutionMode::NativeOnly || report.failed == 0)
        && report.total == file_count
        && ratchet.regressions.is_empty()
    {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// AOT qualification writes one report per case into a directory that starts empty.
fn prepare_case_report_directory() -> Result<(), String> {
    let Some(directory) = env::var_os("TEST262_CASE_REPORT_DIR").map(PathBuf::from) else {
        return Err(
            "AOT qualification requires TEST262_CASE_REPORT_DIR for variant accounting".into(),
        );
    };
    if directory.exists()
        && fs::read_dir(&directory).map_or(true, |mut entries| entries.next().is_some())
    {
        return Err("AOT case report directory must be empty to prevent stale outcomes".into());
    }
    fs::create_dir_all(&directory).map_err(|error| format!("case report directory: {error}"))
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

fn fail(error: String) -> ExitCode {
    eprintln!("FAIL: {error}");
    ExitCode::from(2)
}
