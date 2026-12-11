use serde_json::{Value, json};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::{
    fs::File,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use wait_timeout::ChildExt;

const BYTES_PER_KIBIBYTE: u64 = 1024;
#[path = "process_tree.rs"]
mod process_tree;

/// Measure each command in a fresh process group, keeping compiler memory out
/// of runtime observations. OS time reports a process maximum, not a sampled
/// concurrent process-tree resident sum.
pub fn run(
    program: &Path,
    arguments: &[String],
    directory: &Path,
    label: &str,
    timeout: Duration,
    empty_environment: bool,
) -> Result<Value, String> {
    run_observed(
        program,
        arguments,
        directory,
        label,
        timeout,
        empty_environment,
        false,
    )
}

pub fn run_with_tree(
    program: &Path,
    arguments: &[String],
    directory: &Path,
    label: &str,
    timeout: Duration,
    empty_environment: bool,
) -> Result<Value, String> {
    run_observed(
        program,
        arguments,
        directory,
        label,
        timeout,
        empty_environment,
        true,
    )
}

/// The `/usr/bin/time` command that runs `program` with `arguments`, its output going to
/// `stdout` and `stderr` and its resource report to `resources`; `empty_environment` clears the
/// environment and runs it from `/`.
fn resource_command(
    program: &Path,
    arguments: &[String],
    stdout: &Path,
    stderr: &Path,
    resources: &Path,
    empty_environment: bool,
) -> Result<Command, String> {
    let mut command = Command::new("/usr/bin/time");
    if cfg!(target_os = "macos") {
        command.arg("-l");
    } else if cfg!(target_os = "linux") {
        command.arg("-v");
    } else {
        return Err("AOT stage measurements support macOS and Linux".into());
    }
    command
        .arg("-o")
        .arg(resources)
        .arg(program)
        .args(arguments)
        .stdout(Stdio::from(
            File::create(stdout).map_err(|e| e.to_string())?,
        ))
        .stderr(Stdio::from(
            File::create(stderr).map_err(|e| e.to_string())?,
        ));
    #[cfg(unix)]
    command.process_group(0);
    if empty_environment {
        command.env_clear().current_dir("/");
    }
    Ok(command)
}

/// The exit status of `child`: `status` when it has finished, else the status after killing its
/// process group (or the child, where there are no groups).
fn finish_child(
    child: &mut std::process::Child,
    status: Option<std::process::ExitStatus>,
) -> Result<std::process::ExitStatus, String> {
    if let Some(status) = status {
        return Ok(status);
    }
    // SAFETY: the child created its own process group with this PID. The
    // unreaped child still owns that identifier; no unrelated group is hit.
    #[cfg(unix)]
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    #[cfg(not(unix))]
    child.kill().map_err(|e| e.to_string())?;
    child.wait().map_err(|e| e.to_string())
}

/// The maximum resident set size in bytes that the `/usr/bin/time` report in `text` gives.
fn resident_bytes_of(text: &str) -> Option<u64> {
    if cfg!(target_os = "macos") {
        text.lines()
            .find(|line| line.contains("maximum resident set size"))
            .and_then(|line| line.split_whitespace().next()?.parse::<u64>().ok())
    } else {
        text.lines()
            .find(|line| line.contains("Maximum resident set size (kbytes):"))
            .and_then(|line| line.split_once(':')?.1.trim().parse::<u64>().ok())
            .and_then(|value| value.checked_mul(BYTES_PER_KIBIBYTE))
    }
}

fn run_observed(
    program: &Path,
    arguments: &[String],
    directory: &Path,
    label: &str,
    timeout: Duration,
    empty_environment: bool,
    sample_tree: bool,
) -> Result<Value, String> {
    let stdout = directory.join(format!("{label}.stdout"));
    let stderr = directory.join(format!("{label}.stderr"));
    let resources = directory.join(format!("{label}.resources"));
    let mut command = resource_command(
        program,
        arguments,
        &stdout,
        &stderr,
        &resources,
        empty_environment,
    )?;
    let run = run_child(&mut command, timeout, sample_tree)?;
    let text = std::fs::read_to_string(&resources).unwrap_or_default();
    let maximum_resident_bytes = resident_bytes_of(&text);
    Ok(
        json!({"program":program,"arguments":arguments,"exit":run.status.code(),"success":run.status.success() && !run.timed_out,
        "timed_out":run.timed_out,"wall_nanoseconds":run.elapsed.as_nanos(),"maximum_resident_bytes":maximum_resident_bytes,
        "sampled_process_tree":run.tree,
        "memory_scope":"OS time per-command maximum RSS; concurrent process-tree peak not measured",
        "stdout":stdout,"stderr":stderr,"resources":resources,"empty_environment":empty_environment}),
    )
}

/// What one timed child run observed.
struct ChildRun {
    status: std::process::ExitStatus,
    timed_out: bool,
    elapsed: Duration,
    tree: Option<Value>,
}

fn run_child(
    command: &mut Command,
    timeout: Duration,
    sample_tree: bool,
) -> Result<ChildRun, String> {
    let mut observer = if sample_tree {
        Some(process_tree::Monitor::prepare()?)
    } else {
        None
    };
    let started = Instant::now();
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    if let Some(observer) = &mut observer {
        observer.observe(child.id())?;
    }
    let status = child.wait_timeout(timeout).map_err(|e| e.to_string())?;
    let timed_out = status.is_none();
    let status = finish_child(&mut child, status)?;
    let elapsed = started.elapsed();
    let tree = observer.map(process_tree::Monitor::finish).transpose()?;
    Ok(ChildRun {
        status,
        timed_out,
        elapsed,
        tree,
    })
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;
    #[test]
    fn command_measurements_preserve_failures_and_report_resident_memory() {
        let root = tempfile::tempdir().unwrap();
        for (program, success) in [("/usr/bin/true", true), ("/usr/bin/false", false)] {
            let record = run(
                Path::new(program),
                &[],
                root.path(),
                if success { "pass" } else { "fail" },
                Duration::from_secs(5),
                true,
            )
            .unwrap();
            assert_eq!(record["success"], success);
            assert_eq!(record["timed_out"], false);
            assert!(record["maximum_resident_bytes"].as_u64().unwrap() > 0);
        }
    }
    #[test]
    fn command_timeout_terminates_the_owned_process_group() {
        let root = tempfile::tempdir().unwrap();
        let record = run(
            Path::new("/bin/sleep"),
            &["5".into()],
            root.path(),
            "timeout",
            Duration::from_millis(20),
            true,
        )
        .unwrap();
        assert_eq!(record["timed_out"], true);
        assert_eq!(record["success"], false);
        assert!(
            record["wall_nanoseconds"].as_u64().unwrap() < Duration::from_secs(5).as_nanos() as u64
        );
    }
    #[test]
    fn memory_observer_captures_concurrent_descendants() {
        let root = tempfile::tempdir().unwrap();
        let record = run_with_tree(
            Path::new("/bin/sh"),
            &["-c".into(), "sleep 0.2 & sleep 0.2 & wait".into()],
            root.path(),
            "tree",
            Duration::from_secs(5),
            true,
        )
        .unwrap();
        assert_eq!(record["success"], true);
        let tree = &record["sampled_process_tree"];
        assert!(tree["sampled_peak_resident_bytes"].as_u64().unwrap() > 0);
        assert!(
            tree["maximum_observed_processes"].as_u64().unwrap() >= 3,
            "{tree}"
        );
        assert!(tree["observed_samples"].as_u64().unwrap() > 0);
    }
    #[test]
    fn prepared_observer_captures_short_processes() {
        const REPETITIONS: usize = 16;
        let root = tempfile::tempdir().unwrap();
        for attempt in 0..REPETITIONS {
            let record = run_with_tree(
                Path::new("/bin/sleep"),
                &["0.005".into()],
                root.path(),
                &format!("short-{attempt}"),
                Duration::from_secs(5),
                true,
            )
            .unwrap();
            assert_eq!(record["success"], true);
            let tree = &record["sampled_process_tree"];
            assert!(
                tree["observed_samples"].as_u64().unwrap() > 0,
                "attempt {attempt}: {tree}"
            );
        }
    }
}
