//! Running a batch of stage cases on worker threads, each case in its own test process under a timeout.
use super::*;
use quench_test262::{PoolFailure, parallel_map, run_test_process};

/// Runs one case as a test worker on `path` under `timeout`, its verdict the worker's exit.
fn run_test_with_timeout(
    executable: &Path,
    root: &Path,
    path: &Path,
    timeout: Duration,
) -> Result<(), String> {
    run_test_process(
        Command::new(executable)
            .arg("--test-worker")
            .arg(path)
            .env("TEST262_DIR", root)
            .env("TEST262_TEST_TIMEOUT_MS", timeout.as_millis().to_string()),
        timeout,
    )
}

pub(super) fn run_batch(
    executable: &Path,
    root: &Path,
    paths: &[PathBuf],
    timeout: Duration,
) -> Result<Vec<Result<(), String>>, String> {
    let jobs = worker_jobs().min(paths.len().max(1));
    parallel_map(paths, jobs, |path| {
        run_test_with_timeout(executable, root, path, timeout)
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
