//! Named reads the lane answers in place past their cached entries (`local_field_miss`,
//! `get_field_nested_in_place`, `Vm::nested_field_without_guest`), against Node.

mod support;

use support::matches_node;

/// Warmed `this.options.key` reads over frozen, absent, inherited and getter options, nested and
/// local `length` reads of arrays, holes and strings, and a local read whose base alternates
/// between a string, an array, a function and an object, print what Node prints.
#[test]
fn warmed_plain_reads_keep_get_semantics() {
    matches_node(include_str!("../../../tests/lanes/plain-reads-in-place.js"));
}
