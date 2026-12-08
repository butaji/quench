//! Captured bindings of a frame that has not made its environment, read and written in its own locals
//! (`env_frames::uncaptured_local`), against Node.

mod support;

use quench_node_test::case_process::RunResult;
use support::{observe_node_source, observe_source};

/// Warmed reads and writes of captured `let`s before a closure is made, dead-zone reads, sloppy
/// `arguments` aliasing, assignments to a function's own name and per-iteration loop bindings print
/// what Node prints.
#[test]
fn uncaptured_environment_slots_keep_binding_semantics() {
    let source = include_str!("../../../tests/lanes/uncaptured-environment-slots.js");
    let node = observe_node_source(source);
    assert!(node.status.success(), "Node oracle failed: {node:?}");
    let quench = observe_source(source);
    assert_eq!(quench.outcome(), RunResult::Pass, "{:?}", quench.worker);
    assert_eq!(quench.stdout, node.stdout, "Node and Quench output differ");
}
