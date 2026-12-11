//! Keyed reads the lane answers in place past the element row (`indexed_rows::get_index_miss`), against Node.

mod support;

use quench_node_test::case_process::RunResult;
use support::{observe_node_source, observe_source};

/// A warmed `base[key]` over absent, inherited, symbol, getter and index-named keys, a hole the
/// prototype fills, a string's, a typed array's and a Proxy's element, and reads after the
/// prototype changes, print what Node prints.
#[test]
fn warmed_keyed_reads_keep_get_semantics() {
    let source = include_str!("../../../tests/lanes/keyed-reads-in-place.js");
    let node = observe_node_source(source);
    assert!(node.status.success(), "Node oracle failed: {node:?}");
    let quench = observe_source(source);
    assert_eq!(quench.outcome(), RunResult::Pass, "{:?}", quench.worker);
    assert_eq!(quench.stdout, node.stdout, "Node and Quench output differ");
}
