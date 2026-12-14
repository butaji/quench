//! Property string leaves survive collection across storage and root forms.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn gc_property_strings_matches_node_in_both_modes() {
    node_both_modes::matches_node("gc_property_strings.cjs", &["--expose-gc"]);
}
