//! Iteration steps the lane makes in place (`iteration_steps::iteration_step_miss`), against Node.

mod support;

use support::matches_node;

/// A warmed for-of or destructuring step over built-in iterators (arrays with holes, a hole a
/// prototype fills, arrays mutated under the loop, Map, Set, String, keys and entries, typed arrays,
/// `arguments`), and the steps that stay calls (a patched `%ArrayIteratorPrototype%.next`, a generator,
/// a custom iterator closed by `break`, a throw out of the body), print what Node prints.
#[test]
fn warmed_iteration_steps_keep_iteration_semantics() {
    matches_node(include_str!(
        "../../../tests/lanes/for-of-in-place-steps.js"
    ));
}
