//! Captured append calls preserve effects, coercion, completion and collection.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn capture_append_matches_node_in_both_modes() {
    node_both_modes::matches_node("capture_append.cjs", &["--expose-gc"]);
}
