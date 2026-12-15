//! Node child-process conformance tests: http protocol.

use super::*;
regression!(http_agent_pool_names_preserve_property_reads_and_coercion);
regression!(http_response_preserves_http10_close_framing_raw_send_and_date_setting);
regression!(http_header_validators_preserve_metadata_coercions_errors_and_byte_rules);

#[test]
fn binary_http_response_views_match_the_node_oracle() {
    let source = child_source!("binary_http_response_views_match_the_node_oracle.js");
    let mut observations = Vec::new();
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = runner_command(executable);
        command.args(["-e", source]);
        let result =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(10))
                .unwrap();
        assert_eq!(
            result.exit_code,
            Some(0),
            "{executable}: {:?}",
            result.stderr
        );
        observations.push(result.stdout);
    }
    assert_eq!(observations[0], b"0080ff0d0a01feff00ff true true\n");
    assert_eq!(observations[0], observations[1]);
}

#[test]
fn headers_and_host_clone_markers_match_the_node_oracle() {
    let mut observations = Vec::new();
    for executable in ["node", env!("CARGO_BIN_EXE_run-parallel")] {
        let mut command = runner_command(executable);
        command.args([
            "-e",
            child_source!("headers_and_host_clone_markers_match_the_node_oracle.js"),
        ]);
        let result =
            quench_node_test::case_process::observe_command(command, Duration::from_secs(15))
                .unwrap();
        assert_eq!(
            result.exit_code,
            Some(0),
            "{executable}: {:?}",
            result.stderr
        );
        observations.push(result.stdout);
    }
    assert_eq!(observations[0], observations[1]);
}
regression!(native_http_status_reasons_preserve_mutable_map_coercion_errors_and_wire_bytes);
regression!(http_transfer_codings_match_node_default_error_order_and_wire_bytes);

node_test! { native_protocol_constants_derive_from_configured_sdk_headers_and_preserve_descriptors, "test-native-protocol-constants.js", &["--expose-internals", "--no-warnings"] }

node_test! { http_listening_derives_from_the_handle_and_close_cancels_pending_notification, "test-http-listening-handle.js" }
