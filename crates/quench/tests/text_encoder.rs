//! Native TextEncoder must preserve Node's observable semantics in both execution modes.

#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn text_encoder_matches_node_in_both_modes() {
    node_both_modes::matches_node("text_encoder.cjs", &[]);
}
