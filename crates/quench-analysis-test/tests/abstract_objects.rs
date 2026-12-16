//! The abstract VM's objects (`staged::abstract_objects`): a literal's fields, a prototype's
//! methods and a construction's receiver are cells of their allocation sites, so a method call
//! resolves to the closures its receiver's chain holds, and a closure handed to code the solve
//! does not see is entered with any arguments.

mod common;
#[path = "abstract_objects/calls.rs"]
mod calls;
#[path = "abstract_objects/elements.rs"]
mod elements;
#[path = "abstract_objects/entries.rs"]
mod entries;
#[path = "abstract_objects/joins.rs"]
mod joins;
#[path = "abstract_objects/keys.rs"]
mod keys;
#[path = "abstract_objects/prototypes.rs"]
mod prototypes;
#[path = "abstract_objects/stores.rs"]
mod stores;

use common::solved_from_script;

/// `name` is entered by the solve of `source` from its script.
fn entered(source: &str, name: &str) {
    let solved = solved_from_script(source, name);
    assert!(!solved.returned.value.word.is_bottom(), "{name} is entered");
}

/// The unversioned solve points directly at the source body.
fn assert_method_target(source: &str, solved: &quench_runtime::staged::abstract_flow::Solved) {
    use quench_runtime::staged::abstract_frame::Effect;
    let program = quench_runtime::Engine::specialize(source, "abstract.js").unwrap();
    let expected = common::named(&program, "answer");
    let mut calls = solved.before.iter().flatten().filter_map(|frame| match frame.effect {
        Some(Effect::Direct(target)) => Some(target as usize),
        _ => None,
    });
    assert_eq!(calls.next(), Some(expected));
    assert_eq!(calls.next(), None);
}
