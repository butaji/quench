//! Node child-process conformance tests: child stdout pipes.

use super::*;
regression!(tcp_write_completion_retains_buffers_and_applies_backpressure);

#[test]
#[cfg(unix)]
fn child_stdio_specs_match_node_pipe_ignore_inherit_and_descriptors() {
    let source = child_source!("child_stdio_specs_match_node_pipe_ignore_inherit_and_descriptors.js");
    compare_node_command(
        |command| {
            command.args(["-e", source]);
            let (reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
            std::io::Write::write_all(&mut writer, b"inherited").unwrap();
            drop(writer);
            let input: std::os::fd::OwnedFd = reader.into();
            command.stdin(std::process::Stdio::from(input));
        },
        Duration::from_secs(10),
    );
}

#[test]
fn readable_pipe_matches_node_stdio_lifetime_and_captured_end_option() {
    let source = child_source!("readable_pipe_matches_node_stdio_lifetime_and_captured_end_option.js");
    let observations = compare_node_source(source, &[], Duration::from_secs(5));
    assert_eq!(observations[0].stderr, observations[1].stderr);
}

#[cfg(unix)]
#[test]
fn child_stdio_stream_forwarding_matches_node_pipe_ownership() {
    const SOURCES: [&str; 2] = [
        child_source!("child_stdio_stream_forwarding_matches_node_pipe_ownership.js"),
        child_source!("child_stdio_stream_forwarding_matches_node_pipe_ownership_2.js"),
    ];
    for source in SOURCES {
        for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
            let mut command = runner_command(executable);
            command.args(["-e", source]);
            let observation =
                quench_node_test::case_process::observe_command(command, Duration::from_secs(10))
                    .unwrap();
            assert!(
                !observation.timed_out,
                "{executable}: {}",
                String::from_utf8_lossy(&observation.stderr)
            );
            assert_eq!(
                observation.exit_code,
                Some(0),
                "{executable}: {}",
                String::from_utf8_lossy(&observation.stderr)
            );
            assert_eq!(observation.stdout, b"complete\n");
            assert!(observation.stderr.is_empty());
        }
    }
}
regression!(legacy_pipe_close_and_throwing_completion_match_node_without_destroying_readables);
regression!(native_net_delivery_gates_preserve_connection_before_bytes_and_write_completion);
regression!(stream_once_readable_pipe_preserves_original_resume_calls_and_completion);

#[cfg(unix)]
#[test]
fn write_sync_reports_partial_nonblocking_pipe_progress_and_kernel_errors() {
    let directory = tempfile::tempdir().unwrap();
    let fifo = directory.path().join("pipe");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let source = format!(
        child_source!("write_sync_reports_partial_nonblocking_pipe_progress_and_kernel_errors.js"),
        serde_json::to_string(&fifo.to_string_lossy()).unwrap()
    );
    compare_node_source(&source, &[], Duration::from_secs(15));
}

#[cfg(unix)]
#[test]
fn filesystem_errors_use_platform_errno_names_for_loops_long_names_and_empty_pipes() {
    let directory = tempfile::tempdir().unwrap();
    let loop_path = directory.path().join("loop");
    std::os::unix::fs::symlink("loop", &loop_path).unwrap();
    let fifo = directory.path().join("pipe");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let source = format!(
        child_source!("filesystem_errors_use_platform_errno_names_for_loops_long_names_and_empty_pipes.js"),
        serde_json::to_string(&directory.path().to_string_lossy()).unwrap()
    );
    compare_node_source(&source, &[], Duration::from_secs(15));
}

node_test! { native_zlib_streaming_counts_bytes_pending_close_and_iterable_pipelines_match_node, "test-native-zlib-streaming.js", &["--no-warnings", "--expose-internals", "--experimental-stream-iter"] }
