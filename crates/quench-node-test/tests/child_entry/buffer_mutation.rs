//! Node child-process conformance tests: buffer mutation.

use super::*;

#[test]
fn typed_array_fill_matches_node_bytes_coercion_and_live_view_ranges() {
    let observations = compare_node_source(child_source!("typed_array_fill_matches_node_bytes_coercion_and_live_view_ranges.js"), &[], Duration::from_secs(5));
    assert!(observations.iter().all(|observation| !observation.stdout.is_empty()));
}
regression!(native_buffer_backing_getters_preserve_descriptors_membership_and_original_hooks);
regression!(native_buffer_bigint_methods_preserve_layout_original_hooks_errors_and_aliases);
regression!(native_buffer_swaps_preserve_generic_views_thresholds_aliases_and_backing_identity);
regression!(native_buffer_fill_preserves_overloads_views_ranges_coercions_and_overlap);
regression!(native_buffer_binding_fill_preserves_statuses_indices_and_shared_byte_policy);
regression!(native_buffer_inspection_preserves_aliases_limits_properties_and_constructor_errors);
regression!(native_binary_inspection_preserves_view_layouts_backing_and_detached_state);
regression!(native_buffer_static_comparison_preserves_brands_detachment_metadata_and_byte_order);
regression!(typed_array_base_method_receiver_failures_match_node);
