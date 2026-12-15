//! Node child-process conformance tests: net servers.

use super::*;
regression!(net_server_reference_requests_preserve_public_hooks_and_real_listener_liveness);
regression!(net_server_constructor_rejects_primitive_options_with_direct_node_errors);
regression!(native_net_resource_visibility_follows_original_connection_delivery_and_close);
regression!(native_net_unconsumed_bytes_remain_buffered_and_count_before_data_listeners);
regression!(native_net_accepted_resources_are_visible_inside_original_connection_callback);
regression!(net_server_uses_original_event_emitter_protocol);
regression!(net_resource_counts_exclude_undelivered_accepted_wrappers);
regression!(net_create_server_preserves_options_connection_listener_and_arity);
regression!(net_server_admission_counts_and_drop_addresses_match_node);
regression!(net_server_original_admission_hooks_errors_and_count_timing_match_node);
regression!(net_raw_handle_close_preserves_mutable_callback_and_first_request);
regression!(net_default_listener_and_native_endpoint_addresses_match_node);

#[test]
fn admitted_public_socket_owns_data_and_eof_after_native_read_request() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-native-public-socket-read-owner.js"),
        &["--no-warnings"],
    );
}
