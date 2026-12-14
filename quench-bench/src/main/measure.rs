use crate::*;

pub(crate) fn run(engine: &EngineSpec, arguments: &[OsString], timeout_ms: u64) -> Sample {
    let host_before = host_snapshot();
    let mut sample = run_measured(engine, arguments, timeout_ms);
    sample.host_before = Some(host_before);
    sample.host_after = Some(host_snapshot());
    sample
}

/// Runs the engine under coreutils `timeout` and BSD `time -l`, which reports its counters.
#[cfg(target_os = "macos")]
fn timed_command(
    engine: &EngineSpec,
    arguments: &[OsString],
    timeout_ms: u64,
) -> std::io::Result<std::process::Output> {
    let timeout_seconds = format!("{:.3}", timeout_ms as f64 / 1000.0);
    Command::new("timeout")
        .args([
            "--signal=TERM",
            "--kill-after=1",
            &timeout_seconds,
            "/usr/bin/time",
            "-l",
        ])
        .arg(&engine.executable)
        .args(&engine.argv)
        .args(arguments)
        .env_clear()
        .envs(&engine.env)
        .output()
}

#[cfg(target_os = "macos")]
pub(crate) fn run_measured(engine: &EngineSpec, arguments: &[OsString], timeout_ms: u64) -> Sample {
    let started = Instant::now();
    let output = timed_command(engine, arguments, timeout_ms);
    let (status, stdout, stderr) = match output {
        Ok(output) => (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ),
        Err(error) => (-1, String::new(), error.to_string()),
    };
    let timed_out = matches!(status, 124 | 137);
    Sample {
        status,
        timed_out,
        wall_ns: started.elapsed().as_nanos(),
        peak_rss_bytes: time_metric(&stderr, "maximum resident set size"),
        score: None,
        instructions: time_metric(&stderr, "instructions retired"),
        cycles: time_metric(&stderr, "cycles elapsed"),
        page_faults: time_metric(&stderr, "page faults"),
        page_reclaims: time_metric(&stderr, "page reclaims"),
        involuntary_context_switches: time_metric(&stderr, "involuntary context switches"),
        host_before: None,
        host_after: None,
        contention: None,
        stdout,
        stderr,
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn run_measured(engine: &EngineSpec, arguments: &[OsString], timeout_ms: u64) -> Sample {
    run_wait4(engine, arguments, timeout_ms)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn run_wait4(engine: &EngineSpec, arguments: &[OsString], timeout_ms: u64) -> Sample {
    let started = Instant::now();
    let mut child = match spawn_engine(engine, arguments) {
        Ok(child) => child,
        Err(error) => return invalid_sample(started, error.to_string()),
    };
    let stdout_reader = child.stdout.take().expect("piped stdout");
    let stderr_reader = child.stderr.take().expect("piped stderr");
    let stdout_thread = std::thread::spawn(move || read_pipe(stdout_reader));
    let stderr_thread = std::thread::spawn(move || read_pipe(stderr_reader));
    let waited = wait_child(child.id(), timeout_ms);
    // `wait4` reaps the process directly to return its resource counters.
    // Child has no Drop behavior that waits or kills a reaped process.
    drop(child);
    let stdout_result = stdout_thread.join();
    let stderr_result = stderr_thread.join();
    collect_sample(started, waited, stdout_result, stderr_result)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn spawn_engine(
    engine: &EngineSpec,
    arguments: &[OsString],
) -> std::io::Result<std::process::Child> {
    let mut command = Command::new(&engine.executable);
    command
        .args(&engine.argv)
        .args(arguments)
        .env_clear()
        .envs(&engine.env)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn()
}

/// The captured stderr, with any pipe read failure appended to it.
#[cfg(all(unix, not(target_os = "macos")))]
fn annotated_stderr(
    stderr: &[u8],
    stdout_error: Option<String>,
    stderr_error: Option<String>,
) -> String {
    let mut stderr = String::from_utf8_lossy(stderr).into_owned();
    if let Some(error) = stdout_error {
        stderr.push_str(&format!("\nstdout read failed: {error}"));
    }
    if let Some(error) = stderr_error {
        stderr.push_str(&format!("\nstderr read failed: {error}"));
    }
    stderr
}

type PipeResult = std::thread::Result<(Vec<u8>, Option<String>)>;

#[cfg(all(unix, not(target_os = "macos")))]
fn collect_sample(
    started: Instant,
    waited: std::io::Result<(i32, bool, ProcessUsage)>,
    stdout_result: PipeResult,
    stderr_result: PipeResult,
) -> Sample {
    let (status, timed_out, usage) = match waited {
        Ok(result) => result,
        Err(error) => {
            return invalid_sample(started, format!("waiting for engine failed: {error}"));
        }
    };
    let (stdout, stdout_error) = match stdout_result {
        Ok(result) => result,
        Err(_) => return invalid_sample(started, "stdout reader panicked".into()),
    };
    let (stderr, stderr_error) = match stderr_result {
        Ok(result) => result,
        Err(_) => return invalid_sample(started, "stderr reader panicked".into()),
    };
    let stderr = annotated_stderr(&stderr, stdout_error, stderr_error);
    Sample {
        status,
        timed_out,
        wall_ns: started.elapsed().as_nanos(),
        peak_rss_bytes: usage.peak_rss_bytes,
        score: None,
        instructions: None,
        cycles: None,
        page_faults: Some(usage.page_faults),
        page_reclaims: Some(usage.page_reclaims),
        involuntary_context_switches: Some(usage.involuntary_context_switches),
        host_before: None,
        host_after: None,
        contention: None,
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr,
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn read_pipe(mut reader: impl Read) -> (Vec<u8>, Option<String>) {
    let mut output = Vec::new();
    let error = reader
        .read_to_end(&mut output)
        .err()
        .map(|error| error.to_string());
    (output, error)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) struct ProcessUsage {
    pub(crate) peak_rss_bytes: Option<u64>,
    pub(crate) page_faults: u64,
    pub(crate) page_reclaims: u64,
    pub(crate) involuntary_context_switches: u64,
}

/// Reaps the child if it has exited, without blocking; interrupted calls retry.
#[cfg(all(unix, not(target_os = "macos")))]
fn poll_reaped(pid: libc::pid_t) -> std::io::Result<Option<(i32, libc::rusage)>> {
    loop {
        let mut status = 0;
        // SAFETY: wait4 writes its status and usage outputs to these live values.
        let mut raw_usage: libc::rusage = unsafe { std::mem::zeroed() };
        let result = unsafe { libc::wait4(pid, &mut status, libc::WNOHANG, &mut raw_usage) };
        if result == pid {
            return Ok(Some((status, raw_usage)));
        }
        if result != -1 {
            return Ok(None);
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Wake on exit instead of rounding short runs up to the next polling interval.
/// This does not reap the child. If pidfds are unavailable or poll is interrupted,
/// the wait4 loop still owns the original deadline, status and resource counters.
#[cfg(target_os = "linux")]
fn await_exit(pid: libc::pid_t, timeout_ms: u64) {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    // SAFETY: pidfd_open takes a process ID and zero flags, with no pointers.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0u32) };
    if fd < 0 {
        return;
    }
    // SAFETY: a successful pidfd_open returns a new descriptor owned by this caller.
    let child = unsafe { OwnedFd::from_raw_fd(fd as libc::c_int) };
    let mut event = libc::pollfd {
        fd: child.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let timeout = libc::c_int::try_from(timeout_ms).unwrap_or(libc::c_int::MAX);
    // SAFETY: one live pollfd, and its descriptor stays open throughout the wait.
    unsafe { libc::poll(&mut event, 1, timeout) };
}

/// Group signals use the negated child ID. Zero would target the runner's own group.
#[cfg(all(unix, not(target_os = "macos")))]
fn child_pid(id: u32) -> std::io::Result<libc::pid_t> {
    libc::pid_t::try_from(id)
        .ok()
        .filter(|pid| *pid > 0)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid child ID"))
}

#[cfg(all(test, unix, not(target_os = "macos")))]
#[test]
fn group_signal_requires_a_positive_child_id() {
    assert!(child_pid(0).is_err());
    assert!(child_pid(u32::MAX).is_err());
    assert_eq!(child_pid(42).unwrap(), 42);
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn wait_child(
    child_id: u32,
    timeout_ms: u64,
) -> std::io::Result<(i32, bool, ProcessUsage)> {
    use std::{os::unix::process::ExitStatusExt, time::Duration};

    let pid = child_pid(child_id)?;
    let started = Instant::now();
    #[cfg(target_os = "linux")]
    await_exit(pid, timeout_ms);
    let mut timed_out = false;
    let mut sent_term_at = None;
    loop {
        if let Some((status, raw_usage)) = poll_reaped(pid)? {
            if timed_out {
                // The leader may exit on SIGTERM while descendants still hold the
                // captured pipes. Finish the group timeout before the caller joins.
                // SAFETY: `pid` is the process-group ID established before spawn.
                unsafe { libc::kill(-pid, libc::SIGKILL) };
            }
            let exit_status = std::process::ExitStatus::from_raw(status);
            return Ok((
                exit_status.code().unwrap_or(-1),
                timed_out,
                process_usage(&raw_usage),
            ));
        }
        if !timed_out && started.elapsed() >= Duration::from_millis(timeout_ms) {
            timed_out = true;
            sent_term_at = Some(send_term(pid));
        } else {
            escalate_after_term(pid, &mut sent_term_at);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Asks the process group to stop, returning when the request was sent.
#[cfg(all(unix, not(target_os = "macos")))]
fn send_term(pid: libc::pid_t) -> Instant {
    let sent_at = Instant::now();
    // SAFETY: `pid` is the process-group ID established before spawn.
    unsafe { libc::kill(-pid, libc::SIGTERM) };
    sent_at
}

/// Kills the process group once a SIGTERM has had a second to take effect.
#[cfg(all(unix, not(target_os = "macos")))]
fn escalate_after_term(pid: libc::pid_t, sent_term_at: &mut Option<Instant>) {
    use std::time::Duration;
    if let Some(term_at) = *sent_term_at {
        if term_at.elapsed() >= Duration::from_secs(1) {
            // SAFETY: terminate any process in this benchmark's process group.
            unsafe { libc::kill(-pid, libc::SIGKILL) };
            *sent_term_at = None;
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn process_usage(raw_usage: &libc::rusage) -> ProcessUsage {
    ProcessUsage {
        peak_rss_bytes: peak_rss_bytes(raw_usage.ru_maxrss),
        page_faults: nonnegative(raw_usage.ru_majflt)
            .saturating_add(nonnegative(raw_usage.ru_minflt)),
        page_reclaims: nonnegative(raw_usage.ru_minflt),
        involuntary_context_switches: nonnegative(raw_usage.ru_nivcsw),
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn nonnegative(value: libc::c_long) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn peak_rss_bytes(raw_rss: libc::c_long) -> Option<u64> {
    let rss = u64::try_from(raw_rss).ok()?;
    if cfg!(target_os = "linux") {
        rss.checked_mul(KIBIBYTE)
    } else {
        Some(rss)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn invalid_sample(started: Instant, error: String) -> Sample {
    Sample {
        status: -1,
        timed_out: false,
        wall_ns: started.elapsed().as_nanos(),
        peak_rss_bytes: None,
        score: None,
        instructions: None,
        cycles: None,
        page_faults: None,
        page_reclaims: None,
        involuntary_context_switches: None,
        host_before: None,
        host_after: None,
        contention: None,
        stdout: String::new(),
        stderr: error,
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn time_metric(stderr: &str, suffix: &str) -> Option<u64> {
    stderr.lines().find_map(|line| {
        line.trim()
            .strip_suffix(suffix)
            .and_then(|value| value.trim().parse().ok())
    })
}
