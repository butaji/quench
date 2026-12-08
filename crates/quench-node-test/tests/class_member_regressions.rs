//! Class getters and private names run in lane activations (`get_field_getter_miss`,
//! `private_steps`, `private_store_in_lane`), against Node.

mod support;

use quench_node_test::case_process::RunResult;
use support::{observe_node_source, observe_source};

/// Prints what Node prints for `source`.
fn matches_node(source: &str) {
    let node = observe_node_source(source);
    assert!(node.status.success(), "Node oracle failed: {node:?}");
    let quench = observe_source(source);
    assert_eq!(quench.outcome(), RunResult::Pass, "{:?}", quench.worker);
    assert_eq!(quench.stdout, node.stdout, "Node and Quench output differ");
}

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
