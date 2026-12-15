//! Node child-process conformance tests: event listeners.

use super::*;
regression!(events_listener_count_preserves_target_branding_and_method_dispatch);

#[test]
fn event_listener_limits_share_defaults_and_match_target_symbols_and_errors() {
    assert!(!compare_node_source(child_source!("event_listener_limits_share_defaults_and_match_target_symbols_and_errors.js"), &[], Duration::from_secs(5))[0].stdout.is_empty());
}

#[test]
fn event_listener_warnings_preserve_error_identity_types_and_once_delivery() {
    assert!(!compare_node_source(child_source!("event_listener_warnings_preserve_error_identity_types_and_once_delivery.js"), &["--no-warnings"], Duration::from_secs(5))[0].stdout.is_empty(),
    );
}

#[test]
fn warning_options_validation_and_deprecation_delivery_match_node() {
    assert!(!compare_node_source(child_source!("warning_options_validation_and_deprecation_delivery_match_node.js"), &["--no-warnings"], Duration::from_secs(5))[0].stdout.is_empty(),
    );
}

#[test]
fn dom_event_phase_constants_match_node_descriptors() {
    assert!(!compare_node_source(child_source!("dom_event_phase_constants_match_node_descriptors.js"), &[], Duration::from_secs(5))[0].stdout.is_empty());
}
regression!(borrowed_emit_and_domain_errors_preserve_original_values);
regression!(static_event_listeners_project_records_and_delegate_public_hooks);
regression!(error_monitors_use_public_emit_and_capture_listener_mutations);
regression!(native_timer_duration_coercion_warning_policy_and_overflow_delay_match_node);
regression!(native_buffer_constructor_preserves_calls_species_original_methods_and_warning_identity);
regression!(native_buffer_of_avoids_legacy_warnings_and_preserves_original_coercions);

#[test]
fn domain_sdk_owns_emitter_association_without_compatibility_global() {
    compare_node_file_source_with_args(
        include_str!("../../node-tests/test-domain-source-emitter-policy.js"),
        &["--no-warnings", "--expose-internals"],
    );
}
