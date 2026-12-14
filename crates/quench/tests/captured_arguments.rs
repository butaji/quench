//! `arguments` of an activation a closure captures reads the values its frame keeps, in every lane.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn captured_arguments_match_node_in_both_modes() {
    node_both_modes::matches_node("captured_arguments.cjs", &[]);
}
