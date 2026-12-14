//! Argument and local initialization survive activation reuse and collection.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn activation_parameters_matches_node_in_both_modes() {
    node_both_modes::matches_node("activation_parameters.cjs", &["--expose-gc"]);
}
