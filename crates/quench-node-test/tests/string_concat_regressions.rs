//! `+` sites that settle on strings (`binary_operands::concatenation_in_lane`) against Node.

mod support;

use support::matches_node;

/// A string with Numbers, strings, converting objects, BigInts and a Symbol, and a site whose
/// operands change kind, print what Node prints.
#[test]
fn string_concatenation_sites_keep_addition_semantics() {
    matches_node(include_str!("../../../tests/lanes/string-concat-sites.js"));
}
