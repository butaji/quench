//! The AOT facts solver's closed-world tests (`compile::aot_facts`): call targets, class layouts,
//! index bounds, reads and identities, and the soundness regressions. An integration test, so the
//! layer crates are linked in (`extern crate quench_layers`) and the solver's items are reached
//! through the `test-support` feature.

extern crate quench_layers;

#[path = "aot_facts/bounds.rs"]
mod bounds;
#[path = "aot_facts/calls.rs"]
mod calls;
#[path = "aot_facts/identities.rs"]
mod identities;
#[path = "aot_facts/layouts.rs"]
mod layouts;
#[path = "aot_facts/reads.rs"]
mod reads;
#[path = "aot_facts/soundness.rs"]
mod soundness;
#[path = "aot_facts/support.rs"]
mod support;

/// A reached lazy namespace keeps both natives that materialize it in the image's VM: its initializer
/// (`MathInitialize`) and the one lazy accessor (`Native::LazyDataProperty`). A closed Core image that
/// names `Math` must therefore link them, or its first `Math` read aborts.
#[test]
fn a_reached_lazy_namespace_keeps_its_initializer_and_accessor() {
    use quench_runtime::tier_surface::Native;
    use quench_runtime::{reachable_realm, Engine, RealmRoots};
    let program = Engine::specialize(
        "Math.log(2); Math.random = function () { return 0.5; }; Math.random();",
        "lazy-math.js",
    )
    .expect("the program compiles");
    let globals: std::collections::BTreeSet<Box<str>> = ["Math".into()].into_iter().collect();
    let natives = std::collections::BTreeSet::new();
    let realm = reachable_realm(&[&program], RealmRoots { globals: &globals, natives: &natives }).unwrap();
    assert!(realm.natives.contains(&Native::MathInitialize), "the lazy initializer is reached");
    assert!(realm.natives.contains(&Native::LazyDataProperty), "the lazy accessor is reached");
}
