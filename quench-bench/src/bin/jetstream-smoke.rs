//! A crash check of a Quench build on a few JetStream tests: each runs cold, once, through
//! JetStream's own driver and the harness's shell prelude, and must exit successfully and
//! print its test score. It measures nothing; `quench-bench --suite jetstream3` measures.
//!
//! usage: jetstream-smoke QUENCH_NODE [--no-jit] [TEST...]
#[allow(dead_code)]
#[path = "../jetstream.rs"]
mod jetstream;

use std::{
    env, fs,
    path::Path,
    process::{Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant},
};

/// One test per execution path a regression has broken unseen: a large compile-heavy
/// bundle, a generator pipeline, a Proxy-heavy assertion library, async functions, a Wasm
/// module, and small hot callees storing fields past their caches by default (cdjs,
/// gbemu, Box2D: lane leaf calls into views the JS tier claims) and through getters
/// (chai-wtb, jsdom-d3-startup).
const DEFAULT_TESTS: &[&str] = &[
    "typescript-lib",
    "lazy-collections",
    "chai-wtb",
    "doxbee-async",
    "zlib-wasm",
    "cdjs",
    "gbemu",
    "Box2D",
    "jsdom-d3-startup",
];
/// Driver arguments that make each test one short run: a score needs a worst case, which
/// needs more than the one iteration it is the worst of.
const SMOKE_DRIVER_ARGUMENTS: &[&str] = &["--iteration-count=2", "--worst-case-count=1"];
/// A test that takes longer has hung, not slowed: each runs in seconds on the gate's host.
const TEST_TIMEOUT: Duration = Duration::from_secs(240);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// The environment that makes a run cold: a cache home that cannot be created, so the run
/// neither loads compiled programs nor restores a startup snapshot, and stores neither.
const COLD_ENVIRONMENT: &[(&str, &str)] = &[("XDG_CACHE_HOME", "/dev/null")];

fn main() -> ExitCode {
    const ERROR_EXIT_CODE: u8 = 2;
    let mut args = env::args().skip(1);
    let Some(quench) = args.next() else {
        eprintln!("usage: jetstream-smoke QUENCH_NODE [--no-jit] [TEST...]");
        return ExitCode::from(ERROR_EXIT_CODE);
    };
    let (no_jit, tests): (Vec<String>, Vec<String>) = args.partition(|arg| arg == "--no-jit");
    let tests: Vec<String> = if tests.is_empty() {
        DEFAULT_TESTS.iter().map(|test| test.to_string()).collect()
    } else {
        tests
    };
    if let Some(unknown) = tests.iter().find(|test| !known(test)) {
        eprintln!("jetstream-smoke: unknown JetStream test {unknown}");
        return ExitCode::from(ERROR_EXIT_CODE);
    }
    let prelude =
        env::temp_dir().join(format!("jetstream-smoke-prelude-{}.js", std::process::id()));
    if let Err(error) = fs::write(&prelude, jetstream::prelude()) {
        eprintln!("jetstream-smoke: cannot write the prelude: {error}");
        return ExitCode::from(ERROR_EXIT_CODE);
    }
    let failures = tests
        .iter()
        .filter(|test| !passes(&quench, &prelude, no_jit.is_empty(), test))
        .count();
    let _ = fs::remove_file(&prelude);
    if failures == 0 {
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "jetstream-smoke: {failures} of {} tests failed",
            tests.len()
        );
        ExitCode::FAILURE
    }
}

/// Whether `test` is a fixture the harness measures or a test JetStream's driver declares.
fn known(test: &str) -> bool {
    jetstream::FIXTURES.contains(&test)
        || fs::read_to_string(Path::new(jetstream::SUITE_DIR).join("JetStreamDriver.js"))
            .is_ok_and(|driver| driver.contains(&format!("name: \"{test}\"")))
}

/// The last lines of a failed test's stderr that its report repeats.
const STDERR_TAIL_LINES: usize = 5;

/// Whether `test` exits successfully and prints its score, reporting the outcome either way.
fn smoke_command(quench: &str, file: &Path, prelude: &Path, jit: bool) -> Command {
    let mut command = Command::new(quench);
    if !jit {
        command.arg("--no-jit");
    }
    command
        .args(jetstream::arguments(file, prelude))
        .args(SMOKE_DRIVER_ARGUMENTS)
        .envs(COLD_ENVIRONMENT.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Polls `child` until it exits, killing it once `TEST_TIMEOUT` has passed since `started`.
fn wait_or_kill(child: &mut std::process::Child, started: Instant) {
    while child.try_wait().ok().flatten().is_none() {
        if started.elapsed() > TEST_TIMEOUT {
            let _ = child.kill();
            break;
        }
        thread::sleep(POLL_INTERVAL);
    }
}

fn passes(quench: &str, prelude: &Path, jit: bool, test: &str) -> bool {
    let file = jetstream::fixture_path(test);
    let started = Instant::now();
    let mut child = match smoke_command(quench, &file, prelude, jit).spawn() {
        Ok(child) => child,
        Err(error) => {
            println!("FAIL {test}: cannot start {quench}: {error}");
            return false;
        }
    };
    wait_or_kill(&mut child, started);
    let output = match child.wait_with_output() {
        Ok(output) => output,
        Err(error) => {
            println!("FAIL {test}: {error}");
            return false;
        }
    };
    let seconds = started.elapsed().as_secs_f64();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let score = jetstream::score(&file, &stdout).filter(|score| score.is_finite());
    match (output.status.success(), score) {
        (true, Some(score)) => {
            println!("ok   {test}: score {score} in {seconds:.1}s");
            true
        }
        _ => {
            report_failure(test, &output, started);
            false
        }
    }
}

/// Prints why `test` failed (its timeout, its exit status, or its missing score), then the last
/// lines of its stderr.
fn report_failure(test: &str, output: &std::process::Output, started: Instant) {
    let reason = if started.elapsed() > TEST_TIMEOUT {
        format!("timed out after {}s", TEST_TIMEOUT.as_secs())
    } else if !output.status.success() {
        format!("exited with {}", output.status)
    } else {
        "printed no score".into()
    };
    println!("FAIL {test}: {reason}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    for line in stderr
        .lines()
        .rev()
        .take(STDERR_TAIL_LINES)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        println!("     {line}");
    }
}
