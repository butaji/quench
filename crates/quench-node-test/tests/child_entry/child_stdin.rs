//! Node child-process conformance tests: child stdin.

use super::*;

#[test]
#[cfg(unix)]
fn stdin_reads_pipe_bytes_and_releases_input_at_end() {
    let source = child_source!("stdin_reads_pipe_bytes_and_releases_input_at_end.js");
    compare_node_command(
        |command| {
            command.args(["-e", source]);
            let (reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
            std::io::Write::write_all(&mut writer, "hello 😀\nworld".as_bytes()).unwrap();
            drop(writer);
            let input: std::os::fd::OwnedFd = reader.into();
            command.stdin(std::process::Stdio::from(input));
        },
        Duration::from_secs(10),
    );
}

#[test]
#[cfg(unix)]
fn cli_stdin_preserves_source_arguments_and_commonjs_origin() {
    let source = "console.log(JSON.stringify([process.argv.slice(1),process.execArgv,__filename,__dirname,module.id,require('path').basename(module.filename)]));";
    for arguments in [vec![], vec!["-", "--argument"]] {
        compare_node_command(
            |command| {
                command.args(&arguments);
                let (reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
                std::io::Write::write_all(&mut writer, source.as_bytes()).unwrap();
                drop(writer);
                let input: std::os::fd::OwnedFd = reader.into();
                command.stdin(std::process::Stdio::from(input));
            },
            Duration::from_secs(10),
        );
    }
}
regression!(open_stdin_repeats_public_getter_and_preserves_resume_receiver);

#[test]
fn child_stdin_backpressure_preserves_bytes_and_finishes_synchronously_drained_tail() {
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = runner_command(executable);
        command.args(["-e", child_source!("child_stdin_backpressure_preserves_bytes_and_finishes_synchronously_drained_tail.js")]);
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
regression!(descriptor_read_write_forwarding_does_not_invoke_public_argument_iterators);

#[test]
fn child_stdin_destruction_closes_pipe_and_precedes_exit_observers() {
    let observations = compare_node_source(child_source!("child_stdin_destruction_closes_pipe_and_precedes_exit_observers.js"), &[], Duration::from_secs(15));
    assert_eq!(
        String::from_utf8_lossy(&observations[1].stdout).trim(),
        r#"{"complete":true}"#
    );
}
