//! Node child-process conformance tests: sync child output.

use super::*;
regression!(synchronous_child_output_limits_match_node_values_and_errors);
regression!(synchronous_child_outputs_preserve_buffer_identity_encoding_and_result_shape);

#[test]
fn process_output_streams_preserve_raw_view_bytes_and_reject_invalid_chunks() {
    let observations = compare_node_source(child_source!("process_output_streams_preserve_raw_view_bytes_and_reject_invalid_chunks.js"), &[], Duration::from_secs(5));
    assert_eq!(observations[0].stderr, observations[1].stderr);
}

#[cfg(unix)]
#[test]
fn synchronous_child_stdin_and_stdio_preserve_raw_views_and_encoded_units() {
    let observations = compare_node_source(child_source!("synchronous_child_stdin_and_stdio_preserve_raw_views_and_encoded_units.js"), &[], Duration::from_secs(10));
    assert_eq!(observations[0].stderr, observations[1].stderr);
}

#[cfg(target_os = "linux")]
regression!(synchronous_child_deadlines_reap_selected_signals_and_preserve_exit_handlers);

#[cfg(target_os = "linux")]
regression!(synchronous_child_timeout_closes_grandchild_pipes_after_direct_exit);
