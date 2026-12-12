//! One test process run to its exit under a timeout: the primitive every process-per-case runner
//! shares, so spawning, stderr draining and the kill on timeout have one home.

use std::{io::Read, process::Child, time::Duration};
use wait_timeout::ChildExt;

/// How a bounded test process ended.
pub enum Bounded {
    Passed,
    /// A failing exit, reported with its status and stderr (`reporting::process_failure`).
    Failed(String),
    TimedOut,
}

/// Runs `child`, whose stderr is piped, until it exits or `timeout` passes; a process still
/// running then, or one whose wait fails, is killed and reaped before its stderr is collected.
pub fn run_bounded(mut child: Child, timeout: Duration) -> Result<Bounded, String> {
    let mut stderr = child.stderr.take().ok_or("test process stderr is not piped")?;
    let reader = std::thread::spawn(move || {
        let mut output = Vec::new();
        stderr.read_to_end(&mut output).map(|_| output)
    });
    let waited = child.wait_timeout(timeout);
    if !matches!(waited, Ok(Some(_))) {
        let _ = child.kill();
        let _ = child.wait();
    }
    let output = reader.join().map_err(|_| "test process stderr reader panicked".to_string())?;
    match waited {
        Ok(Some(status)) if status.success() => Ok(Bounded::Passed),
        Ok(Some(status)) => {
            let output = output.map_err(|error| format!("test process stderr read failed: {error}"))?;
            let stderr = String::from_utf8_lossy(&output).into_owned();
            Ok(Bounded::Failed(crate::reporting::process_failure(status, stderr)))
        }
        Ok(None) => Ok(Bounded::TimedOut),
        Err(error) => Err(format!("test process wait failed: {error}")),
    }
}
