//! Arithmetic records whose operand pairs leave Number widen to the operator row's `ANY` form
//! (`operator_rows::operator_row_full`), not the general step, against Node.

mod support;

use support::matches_node;

/// Warmed `+`, `-` and `<` over strings, BigInts, objects whose conversions run guest code,
/// nullish and Boolean operands and symbols that throw print what Node prints, conversions in
/// the same order.
#[test]
fn warmed_operator_pairs_keep_operator_semantics() {
    matches_node(include_str!(
        "../../../tests/lanes/operator-non-number-pairs.js"
    ));
}
