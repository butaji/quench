//! Reads of `undefined` the compiler folds to the value (`FunctionCompiler::global_undefined`), against Node.

mod support;

use support::matches_node;

/// A warmed `x === undefined` beside every binding of the name a fold must not cross (a
/// parameter, a `var`, a block `let`, `with`, a direct eval and eval code, a closure over a
/// local) and a strict write to the global's property, print what Node prints.
#[test]
fn global_undefined_reads_keep_their_bindings() {
    matches_node(include_str!(
        "../../../tests/lanes/global-undefined-reads.js"
    ));
}
