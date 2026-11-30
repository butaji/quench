//! Node child-process conformance tests: process capture.

use super::*;

#[test]
fn process_capture_callback_reset_prioritizes_null_and_original_type_validation() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-capture-callback-reset.js"),
        &[],
    );
}

#[test]
fn process_capture_state_is_canonical_receiver_independent_and_survives_collection() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-capture-canonical-state.js"),
        &["--expose-gc"],
    );
}

#[test]
fn process_uncaught_monitor_precedes_capture_and_can_replace_the_pending_handler() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-monitor-capture-transition.js"),
        &[],
    );
}

#[test]
fn process_uncaught_events_ignore_monitor_results_and_use_emit_truthiness() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-uncaught-emit-truthiness.js"),
        &[],
    );
}

#[test]
fn process_capture_delivery_reloads_the_callback_after_the_null_check() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-capture-getter-order.js"),
        &[],
    );
}

#[test]
fn process_auxiliary_capture_runs_in_reverse_order_with_exact_true_handling() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-capture-auxiliary.js"),
        &[],
    );
}

#[test]
fn process_auxiliary_capture_preserves_length_coercion_fractional_keys_and_replacement() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-capture-auxiliary-coercion.js"),
        &["--expose-gc"],
    );
}

#[test]
fn process_capture_methods_have_public_names_and_ordinary_constructor_shapes() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-capture-method-shape.js"),
        &[],
    );
}

#[test]
fn process_report_configuration_uses_sdk_descriptors_validation_and_shared_native_state() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-report-configuration.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn process_capture_preserves_report_flag_snapshot_restoration_and_accessor_order() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-capture-report-flags.js"),
        &[],
    );
}

#[test]
fn process_report_startup_flags_preserve_environment_precedence_aliases_and_signal_registration() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-report-startup.js"),
        &[],
    );
}

#[test]
fn process_events_share_emitter_storage_inspection_borrowed_methods_and_once_wrappers() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-shared-event-store.js"),
        &[],
    );
}

#[test]
fn native_callback_uncaught_handlers_observe_resource_before_after_hook_and_scope_restore() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-async-callback-error-scope.js"),
        &[],
    );
}

#[test]
fn process_report_native_compact_uses_truthiness_without_coercion_hooks() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-report-native-compact.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn process_binding_uses_sdk_metadata_native_identity_and_original_legacy_type_policy() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-process-binding-native.js"),
        &["--no-warnings"],
    );
}
