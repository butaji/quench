//! Tagged record updates preserve reads, identity, writes and collection behavior.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn tagged_record_matches_node_in_both_modes() {
    node_both_modes::matches_node("tagged_record.cjs", &["--expose-gc"]);
}
