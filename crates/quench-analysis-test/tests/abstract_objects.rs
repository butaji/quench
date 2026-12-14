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

/// `name` is entered by the solve of `source` from its script.
fn entered(source: &str, name: &str) {
    let solved = solved_from_script(source, name);
    assert!(!solved.returned.value.word.is_bottom(), "{name} is entered");
}

#[test]
fn a_construction_links_its_prototype_where_the_program_never_names_one() {
    entered(
        "function B(r) { this.run = r; } function work() { return 1; } \
         var x = new B(work); x.run();",
        "work",
    );
}

#[test]
fn call_forwards_to_its_receiver() {
    entered(
        "function P(x) { this.x = x; } function C(x) { P.call(this, x); } \
         function run() { return new C(6); } run();",
        "P",
    );
}

#[test]
fn apply_forwards_its_list_elements() {
    entered(
        "function I(f) { return f(); } function three() { return 3; } \
         function run() { return I.apply(null, [three]); } run();",
        "three",
    );
}

#[test]
fn a_realm_array_holds_what_push_adds() {
    entered(
        "var a = new Array(); function five() { return 5; } a.push(five); \
         function run() { return a[0](); } run();",
        "five",
    );
}

#[test]
fn a_method_entered_from_two_receivers_stores_to_both() {
    entered(
        "function A() {} function B() {} function s1() { return 1; } \
         function s2() { return 2; } \
         Object.prototype.inh = function (s) { this.sup = s; }; \
         A.inh(s1); B.inh(s2); function run() { return B.sup(); } run();",
        "s2",
    );
}

#[test]
fn a_store_of_an_unknown_key_reaches_every_named_read() {
    entered(
        "var o = {}; function f() { return 3; } var k = 'm' + ''; o[k] = f; \
         function run() { return o.m(); } run();",
        "f",
    );
}

#[test]
fn an_arguments_object_holds_what_its_call_passed() {
    entered(
        "function f() { return arguments[0](); } function g() { return 4; } \
         function run() { return f(g); } run();",
        "g",
    );
}

#[test]
fn a_field_a_constructor_stores_on_every_path_is_its_own() {
    let source = "function C(x) { if (x > 0) this.v = x; else this.v = 7; this.w = 1; }\n\
                  function run(k) { var c = new C(k); return c.v; } run(3); run(-3);";
    let returned = solved_from_script(source, "run").returned;
    assert!(returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER), "run returns {returned:?}");
}

#[test]
fn an_element_below_a_dense_literal_length_is_present() {
    let returned = solved_from_script("function f(x, y) { var a = [x, y, x]; return a[1]; } f(2, 3);", "f").returned;
    assert!(returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER), "f returns {returned:?}");
}

#[test]
fn a_store_past_the_elements_may_leave_a_hole() {
    let returned = solved_from_script("function g(x, y) { var a = [x, y, x]; a[7] = 4; return a[1]; } g(2, 3);", "g").returned;
    assert!(!returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER), "g returns {returned:?}");
}
