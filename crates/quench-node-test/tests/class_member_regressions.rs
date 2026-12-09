//! Class getters and private names run in lane activations (`get_field_getter_miss`,
//! `private_steps`, `private_store_in_lane`), against Node.

mod support;

use support::matches_node;

/// Getters whose bodies compute, call `super`, throw, or are redefined keep their results at
/// sites read past the first.
#[test]
fn getter_reads_run_their_bodies() {
    matches_node(include_str!("../../../tests/lanes/getter-activations.js"));
}

/// Private fields defined, branded, checked and stored, with the double-initialization, missing
/// brand and method-write errors, frozen receivers and static private names.
#[test]
fn private_names_keep_their_errors() {
    matches_node(include_str!("../../../tests/lanes/private-steps.js"));
}

/// Invalid private reads, writes, calls, brand checks and declarations keep Node's messages, on the
/// lane path past its threshold.
#[test]
fn private_errors_match_node_wording() {
    matches_node(include_str!("../../../tests/lanes/private-errors.js"));
}

/// Constructors whose arrows read `this` construct in place; arrows reading `new.target`,
/// `arguments` or `super`, and an early object return, keep their values.
#[test]
fn constructor_arrows_keep_their_bindings() {
    matches_node(include_str!("../../../tests/lanes/construct-arrow-bindings.js"));
}
