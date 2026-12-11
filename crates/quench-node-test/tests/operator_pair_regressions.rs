//! Arithmetic records whose operand pairs leave Number widen to the operator row's `ANY` form
//! (`operator_rows::operator_row_full`), not the general step, against Node.

mod support;

use quench_node_test::case_process::RunResult;
use support::{observe_node_source, observe_source};

/// Warmed `+`, `-` and `<` over strings, BigInts, objects whose conversions run guest code,
/// nullish and Boolean operands and symbols that throw print what Node prints, conversions in
/// the same order.
#[test]
fn warmed_operator_pairs_keep_operator_semantics() {
    let source = include_str!("../../../tests/lanes/operator-non-number-pairs.js");
    let node = observe_node_source(source);
    assert!(node.status.success(), "Node oracle failed: {node:?}");
    let quench = observe_source(source);
    assert_eq!(quench.outcome(), RunResult::Pass, "{:?}", quench.worker);
    assert_eq!(quench.stdout, node.stdout, "Node and Quench output differ");
}
