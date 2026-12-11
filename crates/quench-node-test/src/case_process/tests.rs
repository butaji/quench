use super::*;
use std::os::unix::fs::PermissionsExt;

const OUTPUT_CONTROL_BYTES: usize = 131_072;

#[test]
fn parallel_workers_use_checkout_working_directory() {
    let directory = tempfile::tempdir().unwrap();
    let parallel = directory.path().join("test/parallel");
    fs::create_dir_all(&parallel).unwrap();
    let fixture = parallel.join("test-cwd.js");
    fs::write(&fixture, "inert input").unwrap();
    let executable = directory.path().join("worker");
    fs::write(
        &executable,
        "#!/bin/sh\npwd\nprintf '%s' '{\"outcome\":\"pass\"}' >\"$3\"\n",
    )
    .unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
    let observation = observe_parallel_case(&executable, &fixture, Duration::from_secs(5)).unwrap();
    assert_eq!(observation.outcome(), RunResult::Pass);
    assert_eq!(
        String::from_utf8(observation.stdout).unwrap().trim(),
        directory.path().to_string_lossy()
    );
}

#[cfg(target_os = "linux")]
#[test]
fn completed_workers_cannot_leave_live_children() {
    const CONTROL_TIMEOUT: Duration = Duration::from_secs(5);
    let directory = tempfile::tempdir().unwrap();
    let fixture = directory.path().join("case.js");
    let executable = directory.path().join("worker");
    let child_pid = directory.path().join("child.pid");
    fs::write(&fixture, "inert input").unwrap();
    for (completion, expected) in [
        (
            "printf '%s' '{\"outcome\":\"pass\"}' >\"$3\"",
            RunResult::Pass,
        ),
        (
            "printf '%s' '{\"outcome\":\"fail\",\"reason\":\"control\"}' >\"$3\"\nexit 1",
            RunResult::Fail,
        ),
        ("kill -TERM $$", RunResult::Crash),
    ] {
        fs::write(
            &executable,
            format!(
                "#!/bin/sh\nsleep 30 &\necho $! > '{}'\n{completion}\n",
                child_pid.display(),
            ),
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            observe_case(&executable, &fixture, CONTROL_TIMEOUT)
                .unwrap()
                .outcome(),
            expected
        );
        assert_child_exits(&child_pid);
    }
}

/// Waits briefly for the child whose pid is recorded in `child_pid_file` to be reaped.
#[cfg(target_os = "linux")]
fn assert_child_exits(child_pid_file: &Path) {
    const CLEANUP_TIMEOUT: Duration = Duration::from_secs(1);
    let pid = fs::read_to_string(child_pid_file).unwrap();
    let stat = format!("/proc/{}/stat", pid.trim());
    let deadline = Instant::now() + CLEANUP_TIMEOUT;
    loop {
        let state = fs::read_to_string(&stat).ok().and_then(|stat| {
            stat.rsplit_once(") ")
                .and_then(|(_, fields)| fields.chars().next())
        });
        if state.is_none() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "worker left live child {}",
            pid.trim()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn output_and_completion_controls() -> Vec<(String, RunResult)> {
    vec![
        (format!("head -c {OUTPUT_CONTROL_BYTES} /dev/zero\nhead -c {OUTPUT_CONTROL_BYTES} /dev/zero >&2\nprintf '%s' '{{\"outcome\":\"pass\"}}' >\"$3\""), RunResult::Pass),
        ("printf '__QUENCH_RESULT__ pass\\n'\nprintf '%s' '{\"outcome\":\"skip\",\"reason\":\"control skip\"}' >\"$3\"".into(), RunResult::Skip),
        ("printf '__QUENCH_RESULT__ pass\\n'\nprintf '%s' '{\"outcome\":\"fail\",\"reason\":\"control failure\"}' >\"$3\"\nexit 1".into(), RunResult::Fail),
        ("printf '__QUENCH_RESULT__ pass\\n'\nexit 0".into(), RunResult::Unclassified),
        ("printf '{' >\"$3\"\nexit 0".into(), RunResult::Unclassified),
        ("printf '%s' '{\"outcome\":\"pass\"}' >\"$3\"\nexit 1".into(), RunResult::Unclassified),
        ("kill -TERM $$".into(), RunResult::Crash),
    ]
}

#[test]
fn only_completed_consistent_worker_results_can_pass() {
    const CONTROL_TIMEOUT: Duration = Duration::from_secs(5);
    const SHORT_DEADLINE: Duration = Duration::from_secs(1);
    let directory = tempfile::tempdir().unwrap();
    let fixture = directory.path().join("case.js");
    fs::write(&fixture, "inert input; not evaluated by control workers").unwrap();
    let executable = directory.path().join("worker");
    for (body, expected) in output_and_completion_controls() {
        fs::write(&executable, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        let observation = observe_case(&executable, &fixture, CONTROL_TIMEOUT).unwrap();
        assert_eq!(observation.outcome(), expected);
        if expected == RunResult::Pass {
            assert_eq!(observation.stdout, vec![0; OUTPUT_CONTROL_BYTES]);
            assert_eq!(observation.stderr, vec![0; OUTPUT_CONTROL_BYTES]);
        }
    }
    // A result written before terminal exit cannot bypass the deadline.
    fs::write(
        &executable,
        "#!/bin/sh\nprintf '%s' '{\"outcome\":\"pass\"}' >\"$3\"\nsleep 5\n",
    )
    .unwrap();
    let observation = observe_case(&executable, &fixture, SHORT_DEADLINE).unwrap();
    assert_eq!(observation.outcome(), RunResult::Timeout);
    assert!(observation.worker.is_some());
    assert!(observe_case(&executable, &fixture, Duration::ZERO).is_err());
    assert!(
        observe_case(
            &executable,
            &directory.path().join("missing.js"),
            CONTROL_TIMEOUT
        )
        .is_err()
    );
}
