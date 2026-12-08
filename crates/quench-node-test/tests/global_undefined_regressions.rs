//! Reads of `undefined` the compiler folds to the value (`FunctionCompiler::global_undefined`), against Node.

mod support;

use quench_node_test::case_process::RunResult;
use support::{observe_node_source, observe_source};

/// A warmed `x === undefined` beside every binding of the name a fold must not cross (a
/// parameter, a `var`, a block `let`, `with`, a direct eval and eval code, a closure over a
/// local) and a strict write to the global's property, print what Node prints.
#[test]
fn global_undefined_reads_keep_their_bindings() {
    let source = include_str!("../../../tests/lanes/global-undefined-reads.js");
    let node = observe_node_source(source);
    assert!(node.status.success(), "Node oracle failed: {node:?}");
    let quench = observe_source(source);
    assert_eq!(quench.outcome(), RunResult::Pass, "{:?}", quench.worker);
    assert_eq!(quench.stdout, node.stdout, "Node and Quench output differ");
}
