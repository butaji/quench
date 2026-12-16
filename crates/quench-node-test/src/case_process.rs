//! One deadline and result protocol for isolated Node fixture processes.
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use quench_harness::verdict::Verdict;
mod process_wait;
mod reaping;
mod worker;

use process_wait::{try_wait, wait};
pub use reaping::cleanup_adopted_children;
use reaping::{enable_child_subreaper, reap_process_group, terminate_case_descendants};
pub use worker::worker_entry;

pub const DEFAULT_CASE_TIMEOUT_SECS: u64 = 30;
/// How often a running case is checked for exit; it bounds the error of `CaseObservation::wall`.
const POLL_INTERVAL: Duration = Duration::from_millis(1);
pub const NODE_PARALLEL_DIR: &str = "tests/node/test/parallel";
const WORKER_OPTION: &str = "--case-worker";
const CASE_ID_ENV: &str = "QUENCH_NODE_TEST_CASE_ID";
use quench::CASE_RESULT_ENV;
static NEXT_CASE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CaseObservation {
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub timed_out: bool,
    pub worker: Option<Verdict>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// The observed process's resource usage (`wait4`), where the platform reports it.
    pub usage: Option<ResourceUsage>,
    /// From spawn to reaping, within `POLL_INTERVAL`.
    pub wall: Duration,
}

/// What `wait4` reports for a reaped process.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct ResourceUsage {
    /// The process's own peak resident set size (`ru_maxrss`).
    pub peak_rss_bytes: u64,
    /// User plus system CPU time (`ru_utime + ru_stime`).
    pub cpu: Duration,
}

/// The stdout line a fixture prints before it skips itself (TAP plan with no tests).
const SKIP_MARKER: &str = "1..0 # Skipped:";

impl CaseObservation {
    /// The case's verdict: the process's deadline and exit come first, then the worker's report.
    pub fn outcome(&self) -> Verdict {
        if self.timed_out {
            return Verdict::Timeout;
        }
        if self.exit_code.is_none() {
            return Verdict::Crash;
        }
        match (&self.worker, self.exit_code == Some(0)) {
            (Some(Verdict::Pass), true) => Verdict::Pass,
            (Some(Verdict::GuestExit { code: 0 }), true) => self.guest_success(),
            (Some(Verdict::GuestExit { code }), true) => Verdict::Fail {
                reason: format!("guest exit code {code}"),
            },
            (Some(Verdict::Skip { reason }), true) => Verdict::Skip {
                reason: reason.clone(),
            },
            (Some(Verdict::Fail { reason }), false) => Verdict::Fail {
                reason: reason.clone(),
            },
            (Some(Verdict::GuestExit { code }), false) => Verdict::Fail {
                reason: format!("guest exit code {code}"),
            },
            _ => Verdict::Unclassified,
        }
    }

    /// A guest that exited 0 passes, unless it printed the skip marker first.
    fn guest_success(&self) -> Verdict {
        match self.stdout.strip_prefix(SKIP_MARKER.as_bytes()) {
            Some(rest) => Verdict::Skip {
                reason: String::from_utf8_lossy(rest.split(|byte| *byte == b'\n').next().unwrap_or_default())
                    .trim()
                    .to_owned(),
            },
            None => Verdict::Pass,
        }
    }
}

/// Select a frozen production CLI for raw child/API differential fixtures.
/// Unix exec preserves the process ID, groups, descriptors and signal boundary.
pub const NODE_TEST_EXECUTABLE_ENV: &str = "QUENCH_NODE_TEST_EXECUTABLE";

/// Output is file-backed, so a noisy worker cannot block on a full pipe.
/// The worker result has its own channel; guest stdout never classifies a case.
pub fn observe_case(
    executable: &Path,
    fixture: &Path,
    timeout: Duration,
) -> Result<CaseObservation, String> {
    observe_case_with_environment(executable, fixture, timeout, &[], false)
}

/// Run an upstream `test/parallel` fixture with the same metadata boundary as
/// Node's Python harness: apply `// Env:` before the worker and prevent the
/// shared helper from parsing flags a second time.
pub fn observe_parallel_case(
    executable: &Path,
    fixture: &Path,
    timeout: Duration,
) -> Result<CaseObservation, String> {
    let source = fs::read_to_string(fixture)
        .map_err(|error| format!("read {}: {error}", fixture.display()))?;
    let metadata = crate::fixture_metadata::fixture_metadata(&source);
    observe_case_with_environment(executable, fixture, timeout, &metadata.env, true)
}

/// Apply the harness boundary selected by the inventory's fixture source.
pub fn observe_inventory_case(
    executable: &Path,
    fixture: &Path,
    repository: &Path,
    timeout: Duration,
) -> Result<CaseObservation, String> {
    if is_node_parallel_fixture(repository, fixture) {
        observe_parallel_case(executable, fixture, timeout)
    } else {
        observe_case(executable, fixture, timeout)
    }
}

pub fn is_node_parallel_fixture(repository: &Path, fixture: &Path) -> bool {
    fixture.starts_with(repository.join(NODE_PARALLEL_DIR))
}

/// The upstream harness launches parallel fixtures from their Node checkout.
pub(crate) fn parallel_checkout_root(fixture: &Path) -> Option<&Path> {
    fixture
        .ancestors()
        .find(|directory| directory.ends_with("test/parallel"))
        .and_then(Path::parent)
        .and_then(Path::parent)
}

fn observe_case_with_environment(
    executable: &Path,
    fixture: &Path,
    timeout: Duration,
    env: &[(String, String)],
    skip_flag_check: bool,
) -> Result<CaseObservation, String> {
    if timeout.is_zero() || !fixture.is_file() {
        return Err("Node cases require an existing fixture and a positive deadline".into());
    }
    let fixture = if skip_flag_check {
        fs::canonicalize(fixture).map_err(|error| format!("resolve fixture: {error}"))?
    } else {
        fixture.to_path_buf()
    };
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    let result = directory.path().join("result.json");
    let mut command = Command::new(executable);
    command
        .arg(WORKER_OPTION)
        .arg(&fixture)
        .arg(&result)
        .env(quench::shared_run::CHILD_RUNNER_ENV, "1");
    command.envs(env.iter().cloned());
    if skip_flag_check {
        apply_parallel_environment(&mut command, &fixture);
    }
    observe_process_in(command, timeout, &directory, Some(&result))
}

/// Apply the official runner's parallel-fixture directory and environment.
fn apply_parallel_environment(command: &mut Command, fixture: &Path) {
    if let Some(project) = parallel_checkout_root(fixture) {
        command.current_dir(project);
    }
    // The official Node test runner sets this after applying fixture Env.
    command.env("NODE_SKIP_FLAG_CHECK", "true");
    // Node's common/tmpdir.js otherwise defaults every isolated fixture to
    // the same `.tmp.0` path. Parallel workers then delete and recreate one
    // another's files, making the recursive inventory nondeterministic.
    let mut hasher = DefaultHasher::new();
    fixture.hash(&mut hasher);
    command.env(
        "TEST_SERIAL_ID",
        format!("{}-{:x}", std::process::id(), hasher.finish()),
    );
}

/// Capture a raw local process using the same deadline and output path as workers.
pub fn observe_command(command: Command, timeout: Duration) -> Result<CaseObservation, String> {
    if timeout.is_zero() {
        return Err("Node cases require a positive deadline".into());
    }
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    observe_process_in(command, timeout, &directory, None)
}

#[cfg(unix)]
fn exit_signal(status: &std::process::ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status.signal()
}

#[cfg(not(unix))]
fn exit_signal(_status: &std::process::ExitStatus) -> Option<i32> {
    None
}

fn observe_process_in(
    mut command: Command,
    timeout: Duration,
    directory: &tempfile::TempDir,
    result_path: Option<&Path>,
) -> Result<CaseObservation, String> {
    #[cfg(target_os = "linux")]
    enable_child_subreaper()?; // AUDIT(TOD-2545 #60) open work order (do it, then delete this comment; never delete it unfixed): express this timeout and kill path through the one shared bounded-run primitive (argv, timeout, stderr to status plus output) used by all five runners.
    redirect_output(&mut command, directory)?;
    let case_id = format!(
        "{}-{}",
        std::process::id(),
        NEXT_CASE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    command.env(CASE_ID_ENV, &case_id);
    if let Some(result_path) = result_path {
        command.env(CASE_RESULT_ENV, result_path);
    }
    own_process_group(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| format!("spawn observed process: {error}"))?;
    let mut usage = None;
    let (waited, wall) = wait_for_deadline(&mut child, timeout, &mut usage);
    let timed_out = matches!(waited, Ok(None));
    // A fixture may leave child processes running even when its worker exits
    // normally or fails early. The case owns the entire process group, so
    // close that boundary on every terminal outcome, before reading output.
    #[cfg(unix)]
    unsafe {
        libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
    }
    let status = settle_status(&mut child, waited, &mut usage)?;
    #[cfg(target_os = "linux")]
    reap_process_group(child.id() as libc::pid_t)?;
    #[cfg(target_os = "linux")]
    terminate_case_descendants(&case_id);
    collect_observation(directory, result_path, &status, timed_out, usage, wall)
}

/// Start the child in its own process group so the case can close every descendant.
#[cfg(unix)]
fn own_process_group(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    unsafe {
        command.pre_exec(|| {
            if libc::setpgid(0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

#[cfg(not(unix))]
fn own_process_group(_command: &mut Command) {}

/// Send the child's stdout and stderr to files in the case directory.
fn redirect_output(command: &mut Command, directory: &tempfile::TempDir) -> Result<(), String> {
    let stdout = directory.path().join("stdout");
    let stderr = directory.path().join("stderr");
    command
        .stdout(Stdio::from(
            fs::File::create(&stdout).map_err(|error| error.to_string())?,
        ))
        .stderr(Stdio::from(
            fs::File::create(&stderr).map_err(|error| error.to_string())?,
        ));
    Ok(())
}

/// Read the case's result and captured output after its process group is closed.
fn collect_observation(
    directory: &tempfile::TempDir,
    result_path: Option<&Path>,
    status: &std::process::ExitStatus,
    timed_out: bool,
    usage: Option<ResourceUsage>,
    wall: Duration,
) -> Result<CaseObservation, String> {
    Ok(CaseObservation {
        exit_code: status.code(),
        signal: exit_signal(status),
        timed_out,
        worker: result_path
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok()),
        stdout: fs::read(directory.path().join("stdout"))
            .map_err(|error| format!("read worker stdout: {error}"))?,
        stderr: fs::read(directory.path().join("stderr"))
            .map_err(|error| format!("read worker stderr: {error}"))?,
        usage,
        wall,
    })
}

/// Poll `child` until it exits or `timeout` elapses; returns the outcome and elapsed time.
fn wait_for_deadline(
    child: &mut std::process::Child,
    timeout: Duration,
    usage: &mut Option<ResourceUsage>,
) -> (std::io::Result<Option<std::process::ExitStatus>>, Duration) {
    let started = Instant::now();
    let deadline = started + timeout;
    let waited = loop {
        match try_wait(child, usage) {
            Ok(Some(status)) => break Ok(Some(status)),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(POLL_INTERVAL);
            }
            Ok(None) => break Ok(None),
            Err(error) => break Err(error),
        }
    };
    (waited, started.elapsed())
}

/// Return the exit status of a timed-out or exited child, blocking for it when still pending.
fn settle_status(
    child: &mut std::process::Child,
    waited: std::io::Result<Option<std::process::ExitStatus>>,
    usage: &mut Option<ResourceUsage>,
) -> Result<std::process::ExitStatus, String> {
    match waited {
        Ok(Some(status)) => Ok(status),
        pending => {
            #[cfg(not(unix))]
            let _ = child.kill();
            let status = wait(child, usage).map_err(|error| error.to_string())?;
            pending.map_err(|error| format!("wait for Node worker: {error}"))?;
            Ok(status)
        }
    }
}

#[cfg(all(test, unix))]
#[path = "case_process/tests.rs"]
mod tests;
