//! Reading new source and materializing a deferred function need only the interpreter.
#[path = "support/node_both_modes.rs"]
mod node_both_modes;

#[test]
fn dynamic_functions_keep_their_captured_bindings() {
    node_both_modes::matches_node("dynamic_source.cjs", &[]);
}

#[cfg(feature = "wasm")]
#[test]
fn lazy_wasm_bodies_run_from_a_dynamic_caller() {
    node_both_modes::matches_node("dynamic_wasm.cjs", &[]);
}
