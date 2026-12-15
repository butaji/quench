//! Node child-process conformance tests: abort signals.

use super::*;

#[test]
fn read_file_abort_and_callback_exceptions_match_node() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("small"), b"small").unwrap();
    let source = child_source!("read_file_abort_and_callback_exceptions_match_node.js");
    compare_node_command(
        |command| {
            command.current_dir(directory.path()).args(["-e", source]);
        },
        Duration::from_secs(5),
    );
}
regression!(abort_listener_disposal_and_stopped_propagation_match_node);
regression!(abort_onabort_uses_the_ordered_handler_wrapper);

#[test]
fn events_async_iterator_preserves_queues_cleanup_abort_and_watermarks() {
    let observations = compare_node_source(child_source!("events_async_iterator_preserves_queues_cleanup_abort_and_watermarks.js"), &[], Duration::from_secs(15));
    assert_eq!(
        String::from_utf8_lossy(&observations[1].stdout).trim(),
        r#"{"complete":true}"#
    );
}

#[test]
fn events_async_iterator_descriptor_initialization_captures_original_abort_helper() {
    let observations = compare_node_source(child_source!("events_async_iterator_descriptor_initialization_captures_original_abort_helper.js"), &[], Duration::from_secs(15));
    assert_eq!(
        String::from_utf8_lossy(&observations[1].stdout).trim(),
        r#"{"complete":true}"#
    );
}

node_test! { internal_abort_operation_uses_original_provider_state_reason_and_dependent_delivery, "test-internal-abort-provider.js", &["--no-warnings", "--expose-internals"] }

node_test! { abort_listener_errors_are_reported_on_ticks_without_replacing_source_errors, "test-abort-listener-errors.js", &["--no-warnings", "--experimental-stream-iter"] }

#[test]
fn abort_timeouts_use_original_sdk_weak_owners_and_listener_persistence() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-abort-timeout-native-weak-lifetime.js"),
        &["--no-warnings", "--expose-gc"],
    );
}
