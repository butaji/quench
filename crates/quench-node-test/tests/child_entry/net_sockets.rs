//! Node child-process conformance tests: net sockets.

use super::*;
regression!(net_endpoint_invalid_options_preserve_node_error_codes_and_messages);
regression!(net_socket_reference_requests_preserve_public_hooks_and_real_socket_liveness);
regression!(net_option_validation_preserves_coded_prototypes_original_getters_and_messages);
regression!(net_ip_predicates_preserve_original_coercion_exceptions_and_zone_syntax);
regression!(net_socket_close_completion_follows_ticks_and_releases_captured_handle_reference);
regression!(net_family_attempt_timeout_matches_node_ranges_brands_and_defaults);

#[test]
fn net_family_attempt_timeout_cli_preserves_value_and_last_override() {
    const SOURCE: &str = "console.log(require('net').getDefaultAutoSelectFamilyAttemptTimeout())";
    for flags in [
        vec!["--network-family-autoselection-attempt-timeout=1"],
        vec!["--network-family-autoselection-attempt-timeout=123"],
        vec![
            "--network-family-autoselection-attempt-timeout=123",
            "--network-family-autoselection-attempt-timeout=456",
        ],
    ] {
        compare_node_command(
            |command| {
                command.args(&flags).args(["-e", SOURCE]);
            },
            Duration::from_secs(10),
        );
    }
}
regression!(net_socket_end_listener_and_write_after_fin_match_node);
regression!(net_socket_option_normalization_cache_and_metadata_match_node);
regression!(original_socket_option_exception_preserves_identity_and_close_progress);
regression!(native_paused_connected_socket_keeps_reference_bit_without_active_loop_work);
regression!(native_socket_endpoint_getters_follow_original_handle_and_cache_like_node);
regression!(socket_end_counts_final_queued_bytes_and_finishes_without_a_transport);
