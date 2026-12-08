//! Leaf calls (`leaf_calls`, `body_entry::leaf_window_argc`) against Node.

mod support;

use support::matches_node;

/// Arrows and strict leaves called with more values than parameters drop the extras, a function
/// reading `arguments` keeps them, and a leaf's getter read still activates it.
#[test]
fn leaves_drop_unobservable_extra_arguments() {
    matches_node(include_str!("../../../tests/lanes/leaf-extra-arguments.js"));
}

/// A sloppy function's legacy `f.arguments` reflects every value its call passed.
#[test]
fn sloppy_legacy_arguments_keep_extra_values() {
    matches_node(
        "function sloppyOne(a) { return reflects(); }\n\
         function reflects() { return sloppyOne.arguments.length; }\n\
         let s = 0; for (let n = 0; n < 3000; n++) s += sloppyOne(1, 2, 3);\n\
         console.log(s);\n",
    );
}
