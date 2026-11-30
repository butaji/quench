//! Node child-process conformance tests: eval sources.

use super::*;

#[test]
fn fused_field_reads_preserve_each_getter_operation_source() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-fused-field-source-positions.js"),
        &[],
    );
}

#[test]
fn indirect_eval_script_identity_preserves_origins_fresh_values_templates_and_realm_isolation() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-indirect-eval-script-identity.js"),
        &[],
    );
}

#[test]
fn static_blocks_retain_strict_eval_super_receiver_and_separate_var_contexts() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-static-block-context.js"),
        &[],
    );
}

#[test]
fn native_contextify_scripts_compile_once_keep_template_sites_and_return_global_functions() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-native-contextify-owned-script.js"),
        &["--expose-internals", "--no-warnings", "--expose-gc"],
    );
}
