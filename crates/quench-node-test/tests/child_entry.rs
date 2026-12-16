use std::{process::Command, time::Duration};
#[path = "support/node_pair.rs"]
mod node_pair;
use node_pair::{
    NodePair, assert_clean_run, assert_node_pair_matches, compare_node_command, observe_node_pair, runner_command,
};
#[macro_use]
#[path = "support/fixture.rs"]
mod fixture;

/// Declares the `#[test]` that compares `node-tests/<file>` under Node and Quench with `flags`.
macro_rules! node_test {
    ($name:ident, $file:literal) => {
        node_test!($name, $file, &[]);
    };
    ($name:ident, $file:literal, $flags:expr) => {
        #[test]
        fn $name() {
            compare_node_source(
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/node-tests/", $file)),
                $flags,
                std::time::Duration::from_secs(15),
            );
        }
    };
}

/// A child fixture, optionally formatted with explicitly bound arguments.
macro_rules! child_source {
    ($name:literal, $($arg:ident),+ $(,)?) => {
        format!(child_source!($name), $($arg = $arg),+)
    };
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/child_entry/",
            $name
        ))
    };
}
#[path = "child_entry/abort_signals.rs"]
mod abort_signals;
#[path = "child_entry/assertions_gc.rs"]
mod assertions_gc;
#[path = "child_entry/async_hooks.rs"]
mod async_hooks;
#[path = "child_entry/buffer_construction.rs"]
mod buffer_construction;
#[path = "child_entry/buffer_mutation.rs"]
mod buffer_mutation;
#[path = "child_entry/child_ipc.rs"]
mod child_ipc;
#[path = "child_entry/child_spawn_options.rs"]
mod child_spawn_options;
#[path = "child_entry/child_stdin.rs"]
mod child_stdin;
#[path = "child_entry/child_stdout_pipes.rs"]
mod child_stdout_pipes;
#[path = "child_entry/class_private_members.rs"]
mod class_private_members;
#[path = "child_entry/commonjs_cache.rs"]
mod commonjs_cache;
#[path = "child_entry/commonjs_namespaces.rs"]
mod commonjs_namespaces;
#[path = "child_entry/console_cli.rs"]
mod console_cli;
#[path = "child_entry/crypto_jobs.rs"]
mod crypto_jobs;
#[path = "child_entry/dns_lookup.rs"]
mod dns_lookup;
#[path = "child_entry/error_stacks.rs"]
mod error_stacks;
#[path = "child_entry/esm_modules.rs"]
mod esm_modules;
#[path = "child_entry/eval_sources.rs"]
mod eval_sources;
#[path = "child_entry/event_emitters.rs"]
mod event_emitters;
#[path = "child_entry/event_listeners.rs"]
mod event_listeners;
#[path = "child_entry/exec_child_process.rs"]
mod exec_child_process;
#[path = "child_entry/fs_metadata.rs"]
mod fs_metadata;
#[path = "child_entry/fs_read.rs"]
mod fs_read;
#[path = "child_entry/fs_watchers.rs"]
mod fs_watchers;
#[path = "child_entry/fs_write_vfs.rs"]
mod fs_write_vfs;
#[path = "child_entry/function_names.rs"]
mod function_names;
#[path = "child_entry/http_protocol.rs"]
mod http_protocol;
#[path = "child_entry/inspection.rs"]
mod inspection;
#[path = "child_entry/module_loader.rs"]
mod module_loader;
#[path = "child_entry/module_resolution.rs"]
mod module_resolution;
#[path = "child_entry/net_servers.rs"]
mod net_servers;
#[path = "child_entry/net_sockets.rs"]
mod net_sockets;
#[path = "child_entry/os_facts.rs"]
mod os_facts;
#[path = "child_entry/process_capture.rs"]
mod process_capture;
#[path = "child_entry/process_exit.rs"]
mod process_exit;
#[path = "child_entry/process_facts.rs"]
mod process_facts;
#[path = "child_entry/process_signals.rs"]
mod process_signals;
#[path = "child_entry/process_warnings.rs"]
mod process_warnings;
#[path = "child_entry/recursive_watchers.rs"]
mod recursive_watchers;
#[path = "child_entry/runtime_policy.rs"]
mod runtime_policy;
#[path = "child_entry/stat_watchers.rs"]
mod stat_watchers;
#[path = "child_entry/streams.rs"]
mod streams;
#[path = "child_entry/string_encodings.rs"]
mod string_encodings;
#[path = "child_entry/structured_clone.rs"]
mod structured_clone;
#[path = "child_entry/sync_child_output.rs"]
mod sync_child_output;
#[path = "child_entry/tcp_sockets.rs"]
mod tcp_sockets;
#[path = "child_entry/text_decoders.rs"]
mod text_decoders;
#[path = "child_entry/timers.rs"]
mod timers;
#[path = "child_entry/tls_contexts.rs"]
mod tls_contexts;
#[path = "child_entry/tls_sessions.rs"]
mod tls_sessions;
#[path = "child_entry/tracing.rs"]
mod tracing;
#[path = "child_entry/zlib_streams.rs"]
mod zlib_streams;

fn compare_node_source(source: &str, flags: &[&str], timeout: Duration) -> NodePair {
    compare_node_command(
        |command| {
            command.args(flags).args(["-e", source]);
        },
        timeout,
    )
}

/// Runs a regression fixture with `-e` under both runners. Its leading `// flags:`,
/// `// timeout:` and `// tempdir` lines set the flags, the timeout (default 15 seconds) and
/// whether it runs in a fresh temporary directory.
fn run_regression(source: &str) {
    let mut flags = Vec::new();
    let mut timeout = Duration::from_secs(15);
    let mut directory = None;
    for line in source.lines().take_while(|line| line.starts_with("// ")) {
        if let Some(list) = line.strip_prefix("// flags:") {
            flags = list.split_whitespace().collect();
        } else if let Some(seconds) = line.strip_prefix("// timeout:") {
            timeout = Duration::from_secs(seconds.trim().parse().unwrap());
        } else if line == "// tempdir" {
            directory = Some(tempfile::tempdir().unwrap());
        }
    }
    compare_node_command(
        |command| {
            if let Some(directory) = &directory {
                command.current_dir(directory.path());
            }
            command.args(&flags).args(["-e", source]);
        },
        timeout,
    );
}

/// Runs the entry file under Node and under the shared worker: each run must exit 0, print
/// `stdout` and leave stderr empty.
fn assert_entry_prints(entry: &std::path::Path, timeout: Duration, stdout: &[u8]) {
    let observations = compare_node_command(
        |command| {
            command.arg(entry);
        },
        timeout,
    );
    assert_node_pair_matches(&observations, |observation| {
        assert_eq!(observation.stdout, stdout);
    });
}

fn tls_peer_first_line(
    child: &mut std::process::Child,
) -> (std::io::BufReader<std::process::ChildStdout>, String) {
    use std::io::{BufRead, BufReader};
    let stdout = child.stdout.take().unwrap();
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        let mut stdout = BufReader::new(stdout);
        let mut line = String::new();
        let result = stdout.read_line(&mut line);
        let _ = send.send((stdout, line, result));
    });
    let result = receive.recv_timeout(Duration::from_secs(5));
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    reader.join().unwrap();
    let (stdout, line, result) =
        result.expect("TLS peer did not announce its port before the startup deadline");
    result.expect("TLS peer stdout failed");
    (stdout, line)
}

fn compare_node_file_source_with_args(source: &str, flags: &[&str]) {
    let directory = tempfile::tempdir().unwrap();
    let fixture = directory.path().join("test.cjs");
    std::fs::write(&fixture, source).unwrap();
    compare_node_command(
        |command| {
            command.args(flags).arg(&fixture);
        },
        Duration::from_secs(15),
    );
}

fn buffer_parity_directory() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("parity.cjs"), child_source!("buffer_parity.cjs")).unwrap();
    // Below Node's unpooled size, above it, and within the heap-buffer size.
    let pattern =
        |length: u32, modulus: u32| (0..length).map(|i| (i % modulus) as u8).collect::<Vec<_>>();
    std::fs::write(directory.path().join("small.bin"), pattern(7684, 251)).unwrap();
    std::fs::write(directory.path().join("big.bin"), pattern(100_000, 241)).unwrap();
    std::fs::write(directory.path().join("tiny.bin"), pattern(50, 256)).unwrap();
    directory
}

fn run_quench(entry: &std::path::Path, args: &[&str]) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_run-parallel"));
    command
        .arg(entry)
        .args(args)
        .env(quench::shared_run::CHILD_RUNNER_ENV, "1");
    let result =
        quench_node_test::case_process::observe_command(command, Duration::from_secs(20)).unwrap();
    assert_eq!(
        result.exit_code,
        Some(0),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8_lossy(&result.stdout).into_owned()
}
