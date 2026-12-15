//! Fixtures that must print what Node prints, in both execution modes, one table row per test.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

/// One `#[test]` per row: `name: "fixture.cjs", "flag", ...;`.
macro_rules! matches_node_tests {
    ($($name:ident: $file:literal $(, $flag:literal)* ;)*) => {
        $(
            #[test]
            fn $name() {
                node_both_modes::matches_node($file, &[$($flag),*]);
            }
        )*
    };
}

matches_node_tests! {
    captured_arguments_match_node_in_both_modes: "captured_arguments.cjs";
    activation_parameters_match_node_in_both_modes: "activation_parameters.cjs", "--expose-gc";
    async_local_storage_matches_node_in_both_modes: "async_local_storage.cjs";
    capture_append_matches_node_in_both_modes: "capture_append.cjs", "--expose-gc";
    for_in_snapshot_matches_node_in_both_modes: "for_in_snapshot.cjs", "--expose-gc";
    string_case_selection_matches_node_in_both_modes: "string_case_selection.cjs";
    forwarded_read_matches_node_in_both_modes: "forwarded_read.cjs", "--expose-gc";
    shape_slots_matches_node_in_both_modes: "shape_slots.cjs", "--expose-gc";
    record_base_matches_node_in_both_modes: "record_base.cjs";
    platform_fs_report_matches_node_in_both_modes: "platform_fs_report.cjs", "--expose-gc";
    gc_property_strings_matches_node_in_both_modes: "gc_property_strings.cjs", "--expose-gc";
    tagged_record_matches_node_in_both_modes: "tagged_record.cjs", "--expose-gc";
    by_name_bindings_match_node_in_both_modes: "by_name_bindings.cjs";
    text_encoder_matches_node_in_both_modes: "text_encoder.cjs";
}
