//! The abstract VM's objects (`staged::abstract_objects`): a literal's fields, a prototype's
//! methods and a construction's receiver are cells of their allocation sites, so a method call
//! resolves to the closures its receiver's chain holds, and a closure handed to code the solve
//! does not see is entered with any arguments.

mod common;

use common::{returns_number, solved_from_script};

#[test]
fn a_literal_method_reads_its_own_field() {
    let source = "var o = { x: 3, m: function () { return this.x + 4; } }; \
                  function run() { return o.m(); } run();";
    returns_number(solved_from_script(source, "run"), "run", 7);
}

#[test]
fn a_construction_calls_its_prototype_method() {
    let source = "function C() { this.x = 1; } C.prototype.m = function () { return 4; }; \
                  function run() { return new C().m(); } run();";
    returns_number(solved_from_script(source, "run"), "run", 4);
}

#[test]
fn an_array_literal_holds_its_elements() {
    let source = "function five() { return 5; } var fs = [five]; \
                  function run() { return fs[0](); } run();";
    let solved = solved_from_script(source, "five");
    assert!(!solved.returned.value.word.is_bottom(), "five is entered through the array");
}

#[test]
fn a_closure_handed_to_the_host_is_entered() {
    let source = "function cb() { return 2; } function run() { setTimeout(cb, 0); } run();";
    let solved = solved_from_script(source, "cb");
    assert!(!solved.returned.value.word.is_bottom(), "cb is entered with any arguments");
}
