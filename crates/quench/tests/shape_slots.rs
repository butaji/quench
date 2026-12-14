//! Dense shape slots preserve descriptors, deletion order and collection behavior.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn shape_slots_matches_node_in_both_modes() {
    node_both_modes::matches_node("shape_slots.cjs", &["--expose-gc"]);
}
