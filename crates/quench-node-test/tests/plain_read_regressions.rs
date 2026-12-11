//! Named reads the lane answers in place past their cached entries (`local_field_miss`,
//! `get_field_nested_in_place`, `Vm::nested_field_without_guest`), against Node.

mod support;

use quench_node_test::case_process::RunResult;
use support::{observe_node_source, observe_source};

/// Warmed `this.options.key` reads over frozen, absent, inherited and getter options, nested and
/// local `length` reads of arrays, holes and strings, and a local read whose base alternates
/// between a string, an array, a function and an object, print what Node prints.
#[test]
fn warmed_plain_reads_keep_get_semantics() {
    let source = include_str!("../../../tests/lanes/plain-reads-in-place.js");
    let node = observe_node_source(source);
    assert!(node.status.success(), "Node oracle failed: {node:?}");
    let quench = observe_source(source);
    assert_eq!(quench.outcome(), RunResult::Pass, "{:?}", quench.worker);
    assert_eq!(quench.stdout, node.stdout, "Node and Quench output differ");
}
