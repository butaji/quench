//! Node child-process conformance tests: tracing.

use super::*;
use quench_node_test::case_process::CaseObservation;

#[test]
fn emitter_listener_store_tracks_nested_emission_and_copy_on_mutation() {
    assert!(!compare_node_source(child_source!("emitter_listener_store_tracks_nested_emission_and_copy_on_mutation.js"), &[], Duration::from_secs(5))[0].stdout.is_empty());
}

#[test]
fn trace_categories_retain_enabled_objects_and_capture_array_policy() {
    let directory = tempfile::tempdir().unwrap();
    compare_node_command(
        |command| {
            command.current_dir(directory.path()).args([
                "--expose-gc",
                "--no-warnings",
                "-e",
                child_source!("trace_categories_retain_enabled_objects_and_capture_array_policy.js"),
            ]);
        },
        Duration::from_secs(5),
    );
}

const TRACING_WRITES_CONSOLE_EVENTS_TO_EXPANDED_FILE_PATTERN_SOURCE: &str = "console.count('x');console.count('x');console.countReset('x');console.time('a');setImmediate(()=>{console.timeLog('a');setImmediate(()=>console.timeEnd('a'))})";

#[test]
fn tracing_writes_console_events_to_expanded_file_pattern() {
    let projections = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let (directory, _) = observe_traced_run(
            executable,
            &[
                "--trace-event-categories",
                "node.console",
                "--trace-event-file-pattern",
                "${pid}-${rotation}.trace.json",
                "-e",
                TRACING_WRITES_CONSOLE_EVENTS_TO_EXPANDED_FILE_PATTERN_SOURCE,
            ],
        );
        let paths: Vec<_> = std::fs::read_dir(directory.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(paths.len(), 1);
        let document: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&paths[0]).unwrap()).unwrap();
        let events = document["traceEvents"].as_array().unwrap();
        let pid = events[0]["pid"].as_u64().unwrap();
        assert_eq!(
            paths[0].file_name().unwrap().to_string_lossy(),
            format!("{pid}-1.trace.json")
        );
        events
            .iter()
            .filter(|event| event["cat"] != "__metadata")
            .map(|event| {
                assert_eq!(event["pid"].as_u64(), Some(pid));
                serde_json::json!([event["cat"], event["name"], event["ph"], event["args"]])
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(projections[0], projections[1]);
}

#[test]
fn tracing_intrinsics_validate_in_order_and_serialize_with_original_json() {
    let observations = ["node", env!("CARGO_BIN_EXE_run-parallel")].map(|executable| {
        let (directory, observation) = observe_traced_run(
            executable,
            &[
                "--no-warnings",
                "--expose-internals",
                "--trace-event-categories=custom",
                "-e",
                child_source!("tracing_intrinsics_validate_in_order_and_serialize_with_original_json.js"),
            ],
        );
        let file: serde_json::Value = serde_json::from_slice(
            &std::fs::read(directory.path().join("node_trace.1.log")).unwrap(),
        )
        .unwrap();
        let events = file["traceEvents"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["cat"] != "__metadata")
            .map(|e| serde_json::json!([e["ph"], e["cat"], e["name"], e["id"], e["args"]]))
            .collect::<Vec<_>>();
        (observation.stdout, events)
    });
    assert_eq!(observations[0], observations[1]);
}

#[test]
fn trace_category_buffers_follow_activation_without_retaining_dead_views() {
    let directory = tempfile::tempdir().unwrap();
    compare_node_command(
        |command| {
            command.current_dir(directory.path()).args([
                "--expose-gc",
                "--expose-internals",
                "--no-warnings",
                "-e",
                child_source!("trace_category_buffers_follow_activation_without_retaining_dead_views.js"),
            ]);
        },
        Duration::from_secs(5),
    );
}

const ENVIRONMENT_TRACE_SOURCE: &str = "setImmediate(()=>{});setTimeout(()=>{},1)";

/// Runs `executable` with `args` inside a fresh directory, which the caller keeps alive while it
/// reads what the run wrote, and asserts a clean exit with no stderr.
fn observe_traced_run(executable: &str, args: &[&str]) -> (tempfile::TempDir, CaseObservation) {
    let directory = tempfile::tempdir().unwrap();
    let mut command = runner_command(executable);
    command.current_dir(directory.path()).args(args);
    let observation =
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap();
    assert!(!observation.timed_out);
    assert_eq!(
        observation.exit_code,
        Some(0),
        "{}",
        String::from_utf8_lossy(&observation.stderr)
    );
    assert!(observation.stderr.is_empty());
    (directory, observation)
}

/// Runs `executable` with environment tracing and returns the `(name, phase)` pairs of its
/// non-metadata trace events, after checking the environment lifetime and timing fields.
fn environment_trace_projection(executable: &str) -> std::collections::BTreeSet<(String, String)> {
    let directory = tempfile::tempdir().unwrap();
    let mut command = runner_command(executable);
    command.current_dir(directory.path()).args([
        "--trace-event-categories=node.environment",
        "-e",
        ENVIRONMENT_TRACE_SOURCE,
    ]);
    let observation =
        quench_node_test::case_process::observe_command(command, Duration::from_secs(5)).unwrap();
    assert!(!observation.timed_out);
    assert_eq!(
        observation.exit_code,
        Some(0),
        "{}",
        String::from_utf8_lossy(&observation.stderr)
    );
    assert!(observation.stderr.is_empty());
    let file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.path().join("node_trace.1.log")).unwrap())
            .unwrap();
    let events = file["traceEvents"].as_array().unwrap();
    let pid = assert_environment_lifetime(events);
    project_trace_events(events, pid)
}

/// Checks the matching begin and end of the environment lifetime and returns its process id.
fn assert_environment_lifetime(events: &[serde_json::Value]) -> u64 {
    let lifetime: Vec<_> = events
        .iter()
        .filter(|e| e["name"] == "Environment")
        .collect();
    assert_eq!(lifetime.len(), 2);
    assert_eq!(lifetime[0]["id"], lifetime[1]["id"]);
    assert_eq!(lifetime[0]["ph"], "b");
    assert_eq!(lifetime[1]["ph"], "e");
    assert_eq!(
        lifetime[0]["args"]["args"]["exec_args"],
        serde_json::json!([
            "--trace-event-categories=node.environment",
            "-e",
            ENVIRONMENT_TRACE_SOURCE
        ])
    );
    lifetime[0]["pid"].as_u64().unwrap()
}

fn project_trace_events(
    events: &[serde_json::Value],
    pid: u64,
) -> std::collections::BTreeSet<(String, String)> {
    let mut projected = std::collections::BTreeSet::new();
    for event in events.iter().filter(|e| e["cat"] != "__metadata") {
        assert_eq!(event["pid"].as_u64(), Some(pid));
        assert!(event["ts"].as_u64().is_some());
        assert!(event["tts"].as_u64().is_some());
        assert!(event["dur"].as_u64().is_some());
        assert!(event["tdur"].as_u64().is_some());
        projected.insert((
            event["name"].as_str().unwrap().to_owned(),
            event["ph"].as_str().unwrap().to_owned(),
        ));
    }
    projected
}

#[test]
fn environment_tracing_records_real_spans_and_matching_lifetime_ids() {
    let projections =
        ["node", env!("CARGO_BIN_EXE_run-parallel")].map(environment_trace_projection);
    assert_eq!(projections[0], projections[1]);
}

#[cfg(target_os = "linux")]
regression!(local_abstract_socket_uses_kernel_namespace_and_releases_on_close);
regression!(error_capture_stack_trace_primitive_targets_match_node);

node_test! { tcp_default_listen_backlog_matches_node_when_syscall_tracing_is_available, "test-tcp-default-listen-backlog.js" }

node_test! { tcp_option_listen_backlog_matches_node_truthiness_and_int32_when_tracing_is_available, "test-tcp-option-listen-backlog.js" }

node_test! { sdk_mock_tracker_preserves_call_records_restoration_and_virtual_timer_queue, "test-sdk-mock-tracker.js", &["--no-warnings"] }
