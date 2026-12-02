//! Running a batch of stage cases on worker threads, each case in its own test process under a timeout.
use super::*;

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
    let mut child = spawn_worker(executable, root, path, timeout)?;  // AUDIT(TOD-2545 #60) open work order (do it, then delete this comment; never delete it unfixed): replace the spawn and kill logic with the one shared bounded-run primitive (argv, timeout, stderr to status plus output) used by all five runners.
    let stderr = child.stderr.take().expect("piped worker stderr");
    let stderr_reader = drain_stderr(stderr);
    let status = match child.wait_timeout(timeout) {
        Ok(Some(status)) => status,
        Ok(None) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stderr_reader.join();
            return Ok(Err(format!(
                "test timed out after {}ms",
                timeout.as_millis()
            )));
        }
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stderr_reader.join();
            return Err(format!("stage test process wait failed: {error}"));
        }
    };
    let stderr = stderr_reader
        .join()
        .map_err(|_| "stage test stderr reader panicked".to_string())?
        .map_err(|error| format!("stage test stderr read failed: {error}"))?;
    if status.success() {
        Ok(Ok(()))
    } else {
        Ok(Err(quench_test262::reporting::process_failure(
            status,
            String::from_utf8_lossy(&stderr).into_owned(),
        )))
    }
}

fn drain_stderr(stderr: ChildStderr) -> thread::JoinHandle<io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut stderr = stderr;
        let mut output = Vec::new();
        stderr.read_to_end(&mut output)?;
        Ok(output)
    })
}

/// A worker of `run_batch`: claims case indices from `cursor` until none is left, running each
/// case and recording its outcome in `outcomes` at its index.
fn claim_cases(
    cursor: &AtomicUsize,
    paths: &[PathBuf],
    executable: &Path,
    root: &Path,
    timeout: Duration,
    outcomes: &Mutex<Vec<Option<Result<(), String>>>>,
) {
    loop {
        let index = cursor.fetch_add(1, Ordering::Relaxed);
        let Some(path) = paths.get(index) else {
            break;
        };
        let outcome = run_test_with_timeout(executable, root, path, timeout).unwrap_or_else(Err);
        outcomes.lock().expect("stage results poisoned")[index] = Some(outcome);
    }
}

pub(super) fn run_batch(
    executable: &Path,
    root: &Path,
    paths: &[PathBuf],
    timeout: Duration,
) -> Result<Vec<Result<(), String>>, String> {
    let cursor = AtomicUsize::new(0);
    let outcomes = Mutex::new((0..paths.len()).map(|_| None).collect::<Vec<_>>());
    let jobs = worker_jobs().min(paths.len().max(1));
    let mut panicked = false;
    thread::scope(|scope| {
        let handles = (0..jobs)
            .map(|_| {
                let cursor = &cursor;
                let outcomes = &outcomes;
                scope.spawn(move || claim_cases(cursor, paths, executable, root, timeout, outcomes))
            })
            .collect::<Vec<_>>();
        panicked = handles.into_iter().any(|handle| handle.join().is_err());
    });
    if panicked {
        return Err("stage case worker thread panicked".into());
    }
    outcomes
        .into_inner()
        .map_err(|_| "stage results poisoned".to_string())?
        .into_iter()
        .enumerate()
        .map(|(index, outcome)| {
            outcome.ok_or_else(|| {
                format!(
                    "stage scheduler omitted result for {}",
                    paths[index].display()
                )
            })
        })
        .collect()
}
