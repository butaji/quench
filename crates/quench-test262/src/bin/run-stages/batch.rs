//! Running a batch of stage cases on worker threads, each case in its own test process under a timeout.
use super::*;
use quench_test262::bounded_run::{Bounded, run_bounded};
use quench_test262::{PoolFailure, parallel_map};

/// The test process of one case: `executable` run as a test worker on `path` with its piped
/// stderr, under the timeout the worker reads.
fn spawn_worker(
    executable: &Path,
    root: &Path,
    path: &Path,
    timeout: Duration,
) -> Result<std::process::Child, String> {
    Command::new(executable)
        .arg("--test-worker")
        .arg(path)
        .env("TEST262_DIR", root)
        .env("TEST262_TEST_TIMEOUT_MS", timeout.as_millis().to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("stage test process failed: {error}"))
}

fn run_test_with_timeout(
    executable: &Path,
    root: &Path,
    path: &Path,
    timeout: Duration,
) -> Result<Result<(), String>, String> {
    let child = spawn_worker(executable, root, path, timeout)?;
    Ok(match run_bounded(child, timeout)? {
        Bounded::Passed => Ok(()),
        Bounded::Failed(report) => Err(report),
        Bounded::TimedOut => Err(format!("test timed out after {}ms", timeout.as_millis())),
    })
}

pub(super) fn run_batch(
    executable: &Path,
    root: &Path,
    paths: &[PathBuf],
    timeout: Duration,
) -> Result<Vec<Result<(), String>>, String> {
    let jobs = worker_jobs().min(paths.len().max(1));
    parallel_map(paths, jobs, |path| {
        run_test_with_timeout(executable, root, path, timeout).unwrap_or_else(Err)
    })
    .map_err(|failure| match failure {
        PoolFailure::WorkerPanicked => "stage case worker thread panicked".to_string(),
        PoolFailure::ResultsPoisoned => "stage results poisoned".to_string(),
        PoolFailure::Omitted(index) => format!(
            "stage scheduler omitted result for {}",
            paths[index].display()
        ),
    })
}
