//! String switches preserve source order, UTF-16 contents and constants across collection.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn string_case_selection_matches_node_in_both_modes() {
    node_both_modes::matches_node("string_case_selection.cjs", &[]);
}
