//! Node child-process conformance tests: string encodings.

use super::*;

#[test]
fn util_text_operations_match_node_without_utf16_loss() {
    let directory = tempfile::tempdir().unwrap();
    compare_node_command(
        |command| {
            command.current_dir(directory.path()).args([
                "-e",
                child_source!("util_text_operations_match_node_without_utf16_loss.js"),
            ]);
        },
        Duration::from_secs(5),
    );
}
regression!(binary_base64_globals_preserve_utf16_coercion_validation_and_identity);
regression!(buffer_string_encoding_uses_intrinsic_bytes_without_guest_iterator_hooks);
regression!(buffer_private_encoding_does_not_consult_typed_length_or_subarray_hooks);
regression!(string_repeat_node_limit_errors_and_lazy_lengths_match_node);
regression!(native_buffer_search_matches_node_offsets_bounds_encodings_and_original_hooks);
regression!(native_buffer_write_preserves_overloads_encodings_bounds_backing_and_hooks);
regression!(native_buffer_string_conversion_preserves_bounds_metadata_encodings_and_original_hooks);
regression!(native_buffer_string_slices_preserve_detached_views_and_original_conversion_errors);

node_test! { native_encoding_and_array_buffer_copy_match_stable_slots_and_byte_ranges, "test-native-encoding-bytes.js", &["--no-warnings", "--expose-internals"] }
regression!(uri_globals_preserve_node_error_messages_and_utf16);
regression!(write_sync_raw_views_positions_encoding_fallbacks_and_native_errors_match_node);

#[cfg(unix)]
regression!(os_user_info_reads_account_records_and_native_encodings_without_public_hooks);
regression!(stack_function_names_follow_mutation_after_capture_and_preserve_utf16_without_getters);
regression!(errors_and_stack_rendering_preserve_utf16_and_capture_targets_observe_original_getters);

node_test! { source_positions_use_javascript_line_terminators_and_utf16_columns, "test-source-line-terminators.js" }
