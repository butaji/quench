//! One child process run to its exit under a deadline, with both output streams captured.

use std::{
    ffi::OsStr,
    io::{self, Read},
    process::{Command, ExitStatus, Stdio},
    thread::{self, JoinHandle},
    time::Duration,
};
use wait_timeout::ChildExt;

/// The standard output of `program args` as text. Empty when the program cannot run or exits
/// unsuccessfully.
pub fn output_text(program: impl AsRef<OsStr>, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default()
}

/// How a bounded process ended: its status (the kill's status when the deadline stopped it),
/// whether the deadline did, and what it wrote to each stream.
pub struct Outcome {
    pub status: ExitStatus,
    pub timed_out: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Runs `command` with stdin closed and both streams piped, waiting up to `deadline`. A process
/// still running then, or one whose wait fails, is killed and reaped before its output is collected.
pub fn run_bounded(command: &mut Command, deadline: Duration) -> io::Result<Outcome> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let waited = child.wait_timeout(deadline);
    let timed_out = matches!(waited, Ok(None));
    let status = match waited {
        Ok(Some(status)) => status,
        Ok(None) => {
            let _ = child.kill();
            child.wait()?
        }
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    Ok(Outcome {
        status,
        timed_out,
        stdout: collect(stdout)?,
        stderr: collect(stderr)?,
    })
}

/// Reads a pipe to its end on a thread, so a child writing past the pipe buffer never blocks.
/// A stream that was not piped reads as empty.
fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> JoinHandle<io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        match pipe {
            Some(mut pipe) => pipe.read_to_end(&mut bytes).map(|_| bytes),
            None => Ok(bytes),
        }
    })
}

fn collect(reader: JoinHandle<io::Result<Vec<u8>>>) -> io::Result<Vec<u8>> {
    reader
        .join()
        .map_err(|_| io::Error::other("process output reader panicked"))?
}
