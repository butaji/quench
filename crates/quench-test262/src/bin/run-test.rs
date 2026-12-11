use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::ExitCode,
};

use quench_test262::{
    AOT_FLAG, HarnessCache, NO_JIT_FLAG, Test262Runner, Test262RuntimeHost, TestOutcome,
    TestVariant, VariantOutcome, take_dynamic_source, take_execution_mode,
};

fn main() -> ExitCode {
    match std::thread::Builder::new()
        .name("run-test-main".into())
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(run)
    {
        Ok(worker) => worker.join().unwrap_or_else(|_| ExitCode::from(1)),
        Err(error) => fail(format!("run-test worker thread: {error}")),
    }
}

fn run() -> ExitCode {
    if !timeout_configured() {
        eprintln!(
            "FAIL: TEST262_TEST_TIMEOUT_MS must be set to a positive timeout in milliseconds"
        );
        return ExitCode::from(2);
    }
    let mut args = env::args_os().skip(1).collect::<Vec<_>>();
    let dynamic_source = take_dynamic_source(&mut args);
    let mode = take_execution_mode(&mut args);
    let selected = match take_variant(&mut args) {
        Ok(selected) => selected,
        Err(message) => return fail(message),
    };
    let path = match test_path(args) {
        Ok(path) => path,
        Err(code) => return code,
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
    match run_outcomes(&mut runner, &mut harness, &path, selected) {
        Ok(outcomes) => match quench_test262::aggregate_variants(&outcomes) {
            TestOutcome::Pass => ExitCode::SUCCESS,
            TestOutcome::Fail { reason } => fail(reason),
        },
        Err(error) => fail(error),
    }
}

/// The outcomes of the one selected variant, or of every declared variant when none is named.
fn run_outcomes(
    runner: &mut Test262Runner<Test262RuntimeHost>,
    harness: &mut HarnessCache,
    path: &Path,
    selected: Option<TestVariant>,
) -> Result<Vec<VariantOutcome>, String> {
    match selected {
        Some(variant) => runner
            .run_file_variant_with_cache(path, harness, variant)
            .map(|outcome| vec![outcome]),
        None => runner.run_file_variants_with_cache(path, harness),
    }
}

/// Whether `TEST262_TEST_TIMEOUT_MS` is a positive timeout in milliseconds.
fn timeout_configured() -> bool {
    env::var("TEST262_TEST_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .is_some_and(|timeout_ms| timeout_ms > 0)
}

/// Takes the `--variant NAME` pair out of `args`, when there is one, as the variant it names.
fn take_variant(args: &mut Vec<OsString>) -> Result<Option<TestVariant>, String> {
    let Some(index) = args.iter().position(|arg| arg == "--variant") else {
        return Ok(None);
    };
    args.remove(index);
    if index >= args.len() {
        return Err("--variant requires a declared variant name".into());
    }
    let value = args.remove(index);
    match value.to_str().and_then(TestVariant::from_name) {
        Some(variant) => Ok(Some(variant)),
        None => Err("unknown variant name".into()),
    }
}

/// The one test path left in `args`; the error is the exit code of a usage failure.
fn test_path(args: Vec<OsString>) -> Result<PathBuf, ExitCode> {
    if args.len() > 1 {
        return Err(fail("run-test requires exactly one test path".into()));
    }
    let Some(path) = args.into_iter().next().map(PathBuf::from) else {
        eprintln!(
            "usage: cargo run -p quench-test262 --bin run-test -- [{NO_JIT_FLAG}|{AOT_FLAG}] [--variant NAME] <test.js>"
        );
        return Err(ExitCode::from(2));
    };
    Ok(path)
}

fn test262_root() -> PathBuf {
    env::var_os("TEST262_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("tests/test262"))
}

fn fail(message: String) -> ExitCode {
    eprintln!("FAIL: {message}");
    ExitCode::from(1)
} // AUDIT(TOD-2545 #4) open work order (do it, then delete this comment; never delete it unfixed): move to one shared runner_support::test262_root (quench-test262 lib) and delete this copy.
