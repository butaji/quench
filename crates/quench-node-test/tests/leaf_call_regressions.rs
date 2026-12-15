//! Leaf calls (`leaf_calls`, `body_entry::leaf_window_argc`) against Node.

mod support;

use support::matches_node as run_regression;

/// Arrows and strict leaves called with more values than parameters drop the extras, a function
/// reading `arguments` keeps them, and a leaf's getter read still activates it.
#[test]
fn leaves_drop_unobservable_extra_arguments() {
    run_regression(include_str!("../../../tests/lanes/leaf-extra-arguments.js"));
}

// A sloppy function's legacy `f.arguments` reflects every value its call passed.
#[macro_use]
#[path = "support/fixture.rs"]
mod fixture;
regression!(sloppy_legacy_arguments_keep_extra_values);
