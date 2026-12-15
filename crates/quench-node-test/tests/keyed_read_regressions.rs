//! Keyed reads the lane answers in place past the element row (`indexed_rows::get_index_miss`), against Node.

mod support;

use support::matches_node;

/// A warmed `base[key]` over absent, inherited, symbol, getter and index-named keys, a hole the
/// prototype fills, a string's, a typed array's and a Proxy's element, and reads after the
/// prototype changes, print what Node prints.
#[test]
fn warmed_keyed_reads_keep_get_semantics() {
    matches_node(include_str!("../../../tests/lanes/keyed-reads-in-place.js"));
}
