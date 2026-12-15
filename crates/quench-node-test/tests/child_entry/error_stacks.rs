//! Node child-process conformance tests: error stacks.

use super::*;


#[test]
fn error_constructors_capture_stack_at_the_node_observable_phase() {
    let directory = tempfile::tempdir().unwrap();
    compare_node_command(
        |command| {
            command.current_dir(directory.path()).args([
                "-e",
                child_source!("error_constructors_capture_stack_at_the_node_observable_phase.js"),
            ]);
        },
        Duration::from_secs(5),
    );
}
regression!(system_error_names_and_validation_match_node);
regression!(handled_exceptions_do_not_read_stack_or_coerce_thrown_values);
regression!(canceled_preconnect_write_matches_node_callback_error);
regression!(coded_argument_errors_preserve_prototype_shape_and_constant_code_rendering);
regression!(getter_stack_frames_preserve_original_names_and_inline_source_labels);
regression!(callsites_share_native_prototypes_and_supported_methods_preserve_descriptors_and_brands);
regression!(callsite_function_identity_obeys_strict_frame_visibility_and_ignores_name_getters);
regression!(callsite_method_names_follow_receiver_descriptors_without_getters_or_proxy_traps);

node_test! { callsite_type_names_and_constructor_flags_follow_actual_activation_and_receiver_identity, "test-callsite-type-construction.js" }

node_test! { default_node_stack_policy_uses_real_coded_brands_and_system_errors, "test-node-error-stack-policy.js", &["--no-warnings", "--expose-internals"] }

node_test! { callsite_columns_follow_member_parenthesized_and_constructor_call_syntax, "test-callsite-call-columns.js" }

#[test]
fn optional_private_and_complex_call_columns_follow_actual_syntax_tokens() {
    for source in [
        include_str!("../../node-tests/test-optional-private-call-columns.js"),
        include_str!("../../node-tests/test-call-column-trivia.js"),
        include_str!("../../node-tests/test-complex-call-columns.js"),
        include_str!("../../node-tests/test-special-call-columns.js"),
    ] {
        compare_node_source(source, &[], Duration::from_secs(15));
    }
}

#[test]
fn property_reads_and_writes_capture_their_own_operation_positions() {
    for source in [
        include_str!("../../node-tests/test-property-access-columns.js"),
        include_str!("../../node-tests/test-assignment-access-columns.js"),
    ] {
        compare_node_source(source, &[], Duration::from_secs(15));
    }
}

node_test! { callsite_eval_classification_follows_compilation_origin_and_survives_escaped_closures, "test-callsite-eval-origin.js", &["--expose-gc"] }

node_test! { eval_uses_parsed_program_completion_grammar_and_original_source_positions, "test-compiled-eval-source.js" }

node_test! { eval_call_sites_capture_original_compiling_callers_and_hide_absent_script_names, "test-callsite-eval-origins.js", &["--expose-gc"] }

node_test! { errors_reserve_native_stack_before_fields_and_capture_after_observable_conversions, "test-error-stack-layout.js", &["--no-warnings", "--expose-internals"] }
