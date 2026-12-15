//! Node child-process conformance tests: streams.

use super::*;
regression!(stream_defaults_match_node_mutation_descriptors_and_validation);

#[test]
fn console_write_error_policy_preserves_identity_and_guards_stream_errors() {
    assert!(!compare_node_source(child_source!("console_write_error_policy_preserves_identity_and_guards_stream_errors.js"), &[], Duration::from_secs(5))[0].stdout.is_empty());
}
regression!(stream_emit_close_option_suppresses_only_close_and_preserves_destroy_errors);
regression!(native_socket_paused_accept_defers_actual_reads_until_resume);
regression!(stream_resume_preserves_readable_listener_buffer_ownership);
regression!(stream_explicit_flowing_false_prevents_automatic_data_resume);
regression!(native_stream_duplex_pair_preserves_metadata_demand_finish_and_peer_destruction);
regression!(native_stream_emitters_preserve_capture_flags_limits_and_domain_owner);
regression!(canonical_web_streams_share_globals_and_preserve_byte_and_abort_algorithms);

#[test]
fn stream_callable_duplex_transform_and_passthrough_initialize_supplied_receivers() {
    let observations = compare_node_source(child_source!("stream_callable_duplex_transform_and_passthrough_initialize_supplied_receivers.js"), &[], Duration::from_secs(15));
    assert_node_pair_matches(&observations, |observation| {
        let result: serde_json::Value = serde_json::from_slice(&observation.stdout).unwrap();
        assert_eq!(result["complete"], true);
    });
}

#[test]
fn implemented_cli_option_snapshots_tokenization_and_stream_iterator_policy_match_node() {
    for flags in [
        &["--no-warnings", "--expose-internals"][..],
        &[
            "--no-warnings",
            "--expose-internals",
            "--experimental-stream-iter",
        ][..],
    ] {
        compare_node_source(include_str!("../../node-tests/test-cli-options-stream-iter.js"), flags, Duration::from_secs(15));
    }
}

node_test! { stream_iterator_webidl_uses_genuine_original_abort_signal_brands, "test-stream-iter-abort-brand.js", &["--no-warnings", "--expose-internals", "--experimental-stream-iter"] }

#[test]
fn native_tcp_constructor_bind_and_inherited_stream_prototypes_match_node() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-native-tcp-constructor.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_stream_reads_and_synchronous_writes_project_real_buffers_and_state() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-native-tcp-stream.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_stream_pressure_completes_actual_write_request_once() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-native-tcp-async.js"),
        &["--no-warnings", "--expose-internals"],
    );
}

#[test]
fn native_stream_close_cancels_pending_write_before_handle_close() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-native-tcp-cancel.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
