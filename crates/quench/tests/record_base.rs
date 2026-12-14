//! A bound object range survives storage changes, callbacks and collection.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn record_base_matches_node_in_both_modes() {
    node_both_modes::matches_node("record_base.cjs", &[]);
}
