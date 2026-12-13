#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn handlers_keep_only_enclosing_with_scopes() {
    node_both_modes::matches_node("catch_scope.cjs", &[]);
}

#[test]
fn initializer_plans_and_array_backing_transitions_match_node() {
    node_both_modes::matches_node("initializer_and_backing.cjs", &[]);
}

#[test]
fn ascii_replacement_preserves_boundaries_and_templates() {
    node_both_modes::matches_node("ascii_replace.cjs", &[]);
}

#[test]
fn loops_observe_captured_slot_writes() {
    node_both_modes::matches_node("environment_read.cjs", &[]);
}

#[test]
fn polymorphic_reads_distinguish_absence_from_a_prototype_slot() {
    node_both_modes::matches_node("inherited_reads.cjs", &[]);
}

#[test]
fn options_do_not_execute_the_entry_during_residual_selection() {
    node_both_modes::matches_node("entry_once.cjs", &["--no-warnings"]);
}

#[test]
fn indexed_strings_do_not_supply_dense_array_views_to_hot_loops() {
    node_both_modes::matches_node("string_index.cjs", &[]);
}

#[test]
fn fused_return_reads_the_new_result_across_integer_overflow() {
    node_both_modes::matches_node("fused_return.cjs", &[]);
}
