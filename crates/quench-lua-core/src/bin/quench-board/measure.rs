//! One measured process: wall time, peak RSS (from `wait4`), output, and whether it succeeded.

use std::io::Read;
use std::process::Command;
use std::time::{Duration, Instant};

pub struct Run {
    pub ok: bool,
    pub wall: Duration,
    pub max_rss_kb: u64,
    pub minflt: u64,
    pub majflt: u64,
    pub stdout: String,
    pub stderr: String,
    pub note: String,
}

const POLL: Duration = Duration::from_millis(1);

fn reader(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut p) = pipe {
            let _ = p.read_to_string(&mut s);
        }
        s
    })
}

/// Runs `cmd` to completion or until `timeout`, measuring wall time and peak RSS.
pub fn run(mut cmd: Command, timeout: Duration) -> Run {
    let start = Instant::now();
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Run::failed(format!("cannot start: {e}")),
    };
    let (out, err) = (reader(child.stdout.take()), reader(child.stderr.take()));
    let pid = libc::pid_t::try_from(child.id()).unwrap_or(0);
    let (status, usage, timed_out) = wait(pid, start, timeout);
    let wall = start.elapsed();
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    let exited_ok = !timed_out && libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0;
    let note = if timed_out { "timeout".to_owned() } else { stderr.lines().last().unwrap_or("").to_owned() };
    Run {
        ok: exited_ok,
        wall,
        max_rss_kb: u64::try_from(usage.ru_maxrss).unwrap_or(0),
        minflt: u64::try_from(usage.ru_minflt).unwrap_or(0),
        majflt: u64::try_from(usage.ru_majflt).unwrap_or(0),
        stdout,
        stderr,
        note,
    }
}

impl Run {
    /// A run that never started (or failed before measuring anything).
    pub fn failed(note: String) -> Self {
        Run { ok: false, wall: Duration::ZERO, max_rss_kb: 0, minflt: 0, majflt: 0, stdout: String::new(), stderr: String::new(), note }
    }
}

/// Waits for `pid` with `wait4` (so its own rusage is read), killing it after `timeout`.
fn wait(pid: libc::pid_t, start: Instant, timeout: Duration) -> (i32, libc::rusage, bool) {
    let mut status = 0;
    // SAFETY: rusage is plain old data; zeroed is a valid value.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    let mut timed_out = false;
    loop {
        // SAFETY: valid pointers to locals; pid is our child.
        let r = unsafe { libc::wait4(pid, &raw mut status, libc::WNOHANG, &raw mut usage) };
        if r != 0 {
            return (status, usage, timed_out);
        }
        if !timed_out && start.elapsed() > timeout {
            // SAFETY: pid is our child, not yet reaped.
            unsafe { libc::kill(pid, libc::SIGKILL) };
            timed_out = true;
        }
        std::thread::sleep(POLL);
    }
}
