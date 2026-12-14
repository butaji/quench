//! Forwarded read proofs preserve parameters, receivers and handler effects.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn forwarded_read_matches_node_in_both_modes() {
    node_both_modes::matches_node("forwarded_read.cjs", &["--expose-gc"]);
}
