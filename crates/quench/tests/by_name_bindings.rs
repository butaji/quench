//! By-name stores and loads reach the binding Node's do: a block-scoped local stays inside its block.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn by_name_bindings_match_node_in_both_modes() {
    node_both_modes::matches_node("by_name_bindings.cjs", &[]);
}
