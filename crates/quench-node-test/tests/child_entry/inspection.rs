//! Node child-process conformance tests: inspection.

use super::*;

#[test]
fn util_type_predicates_match_node_internal_brands() {
    let directory = tempfile::tempdir().unwrap();
    compare_node_command(
        |command| {
            command
                .current_dir(directory.path())
                .args(["-e", child_source!("util_type_predicates_match_node_internal_brands.js")]);
        },
        Duration::from_secs(5),
    );
}

#[test]
fn deep_comparison_modes_match_node_values_keys_and_prototypes() {
    let directory = tempfile::tempdir().unwrap();
    compare_node_command(
        |command| {
            command.current_dir(directory.path()).args([
                "-e",
                child_source!("deep_comparison_modes_match_node_values_keys_and_prototypes.js"),
            ]);
        },
        Duration::from_secs(5),
    );
}

#[test]
fn primitive_constructor_names_descriptors_and_prototype_aliases_match_node() {
    let observations = compare_node_source(child_source!("primitive_constructor_names_descriptors_and_prototype_aliases_match_node.js"), &[], Duration::from_secs(5));
    assert!(observations.iter().all(|observation| !observation.stdout.is_empty()));
}

#[test]
fn internal_inspect_retains_canonical_identity_when_public_alias_changes() {
    let observations = compare_node_source(child_source!("internal_inspect_retains_canonical_identity_when_public_alias_changes.js"), &[], Duration::from_secs(5));
    assert!(observations.iter().all(|observation| !observation.stdout.is_empty()));
}
regression!(inspect_shallow_null_prototype_records_preserve_empty_hidden_and_symbol_keys);
regression!(native_util_extend_preserves_reverse_copy_effects_metadata_errors_and_deprecation);

node_test! { util_parse_args_preserves_defaults_getter_order_tokens_and_strict_writes, "test-util-parse-args-contract.js" }
regression!(util_parse_args_uses_captured_intrinsics_after_nonconfigurable_guest_replacement);
regression!(worker_message_port_transfer_validation_and_inspection_match_node);

node_test! { canonical_assertions_validate_rejections_and_share_success_results, "test-canonical-assertions.js" }

#[cfg(unix)]
regression!(os_memory_functions_report_native_values_names_and_primitive_conversion);

#[cfg(unix)]
regression!(os_canonical_exports_reflection_constants_and_stable_host_values_match_node);
regression!(canonical_inspection_preserves_inherited_getter_receivers_cycles_and_depth);
regression!(canonical_inspection_unwraps_proxies_without_traps_and_keeps_binding_identity);
regression!(native_inspection_class_fallback_uses_slots_and_data_tags_without_public_getters);

node_test! { native_proxy_details_preserve_slot_identity_revocation_and_trap_isolation, "test-native-proxy-details.js", &["--no-warnings", "--expose-internals"] }

node_test! { native_collection_previews_keep_iterator_positions_live_slots_and_return_conventions, "test-native-collection-preview.js", &["--no-warnings", "--expose-internals"] }
regression!(canonical_util_types_preserve_native_sources_javascript_sources_export_order_and_identity);

node_test! { boxed_primitive_brands_use_internal_values_and_reject_forged_properties_and_proxies, "test-boxed-primitive-slots.js" }
