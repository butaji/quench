//! Public ALS and resource behavior, including continuation propagation, against local Node.

#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn async_local_storage_matches_node_in_both_modes() {
    node_both_modes::matches_node("async_local_storage.cjs", &[]);
}
