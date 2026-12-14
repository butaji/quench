//! Shared for-in snapshots preserve ordering, mutation, nesting and collection.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn for_in_snapshot_matches_node_in_both_modes() {
    node_both_modes::matches_node("for_in_snapshot.cjs", &["--expose-gc"]);
}
