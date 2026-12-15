//! Node child-process conformance tests: function names.

use super::*;
regression!(native_constructor_names_preserve_creation_provenance_and_prototype_roles);
regression!(native_constructor_names_use_safe_mutable_debug_names_and_original_prototype_names);
regression!(native_constructed_names_preserve_base_identity_and_use_prototype_fallback_for_subclasses);
regression!(function_factory_constructor_names_follow_original_realms_and_ignore_public_links);

#[test]
fn constructor_class_names_preserve_iterator_origins_proxy_kinds_and_prototype_roles() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-constructor-class-data.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn inferred_debug_names_preserve_empty_public_names_and_native_name_property_state() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-inferred-function-debug-names.js"),
        &[],
    );
}

#[test]
fn function_constructor_default_debug_names_remain_distinct_from_public_names_and_descriptors() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-function-constructor-debug-names.js"),
        &["--expose-internals", "--no-warnings"],
    );
}

#[test]
fn function_constructor_sources_preserve_whitespace_parameter_positions_and_synthetic_name_scope() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-function-constructor-source-layout.js"),
        &[],
    );
}

#[test]
fn private_eval_environments_cross_static_instance_and_ordinary_function_boundaries() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-private-eval-environments.js"),
        &[],
    );
}

#[test]
fn private_brands_follow_initialization_without_branding_the_declaring_prototype() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-private-brand-initialization.js"),
        &[],
    );
}

#[test]
fn console_global_and_constructor_use_sdk_identity_namespace_and_output_policy() {
    compare_node_source_with_args(
        include_str!("../../node-tests/test-console-sdk-authority.js"),
        &["--expose-internals", "--no-warnings"],
    );
}
