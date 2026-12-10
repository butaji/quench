//! Iteration steps the lane makes in place (`iteration_steps::iteration_step_miss`), against Node.

mod support;

use quench_node_test::case_process::RunResult;
use support::{observe_node_source, observe_source};

/// A warmed for-of or destructuring step over built-in iterators (arrays with holes, a hole a
/// prototype fills, arrays mutated under the loop, Map, Set, String, keys and entries, typed arrays,
/// `arguments`), and the steps that stay calls (a patched `%ArrayIteratorPrototype%.next`, a generator,
/// a custom iterator closed by `break`, a throw out of the body), print what Node prints.
#[test]
fn warmed_iteration_steps_keep_iteration_semantics() {
    let source = include_str!("../../../tests/lanes/for-of-in-place-steps.js");
    let node = observe_node_source(source);
    assert!(node.status.success(), "Node oracle failed: {node:?}");
    let quench = observe_source(source);
    assert_eq!(quench.outcome(), RunResult::Pass, "{:?}", quench.worker);
    assert_eq!(quench.stdout, node.stdout, "Node and Quench output differ");
}
