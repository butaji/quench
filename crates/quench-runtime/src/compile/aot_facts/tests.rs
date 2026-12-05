//! Closed-world facts of small scripts: call targets, numbers, and the gate.

use super::analyze;
use crate::Engine;
use crate::bytecode::ResidualProgram;
use crate::typed_ir::Representation;

fn program(source: &str) -> ResidualProgram {
    Engine::specialize(source, "aot-facts.js").unwrap()
}

#[test]
fn a_global_function_called_by_name_is_its_call_target() {
    let program = program("function f() { return 1; } function g() { return f(); } g();");
    let facts = analyze(&program);
    let f = program.function_named("f").unwrap() as u32;
    assert!(facts.call_targets.values().any(|&target| target == f));
}

#[test]
fn a_binding_written_twice_names_no_call_target() {
    let program = program(
        "var f = function () { return 1; }; f = function () { return 2; }; \
         function g() { return f(); } g();",
    );
    let facts = analyze(&program);
    let g = program.function_named("g").unwrap() as u32;
    assert!(
        !facts
            .call_targets
            .keys()
            .any(|&(function, _)| function == g)
    );
}

#[test]
fn a_program_that_can_eval_has_no_facts() {
    let program = program("function f() { return 1; } f(); eval('1');");
    assert!(analyze(&program).is_empty());
}

#[test]
fn a_new_of_a_global_constructor_is_its_construct_target() {
    let program =
        program("function P(x) { this.x = x; } function make() { return new P(2); } make();");
    let facts = analyze(&program);
    let (p, make) = (
        program.function_named("P").unwrap() as u32,
        program.function_named("make").unwrap() as u32,
    );
    assert!(
        facts
            .construct_targets
            .iter()
            .any(|(&(function, _), &target)| function == make && target == p)
    );
    assert!(
        !facts.call_targets.values().any(|&target| target == p),
        "a construction is no plain call target"
    );
}

#[test]
fn an_int32_register_is_proven_int32() {
    let program = program("function n(a) { var i = 0; i = i | 3; return i; }");
    let facts = analyze(&program);
    let id = program.function_named("n").unwrap();
    let numbers = facts.function_facts(id as u32).numbers();
    assert!(numbers.is_some_and(|numbers| numbers.contains(&Some(Representation::Int32))));
}

#[test]
fn a_field_takes_the_join_of_its_stores_through_reads_and_returns() {
    let program = program("function T(n) { this.link = null; this.count = 0; this.next = n; }
        T.prototype.run = function () { this.count = this.count | 1; return this.next; };
        function S() { this.current = null; }
        S.prototype.go = function () { this.current = new T(null); while (this.current != null) { this.current = this.current.run(); } };
        new S().go();");
    let facts = analyze(&program);
    let atom = |name: &str| {
        program
            .atoms
            .iter()
            .position(|atom| atom == name)
            .unwrap() as u32
    };
    use crate::typed_ir::Type;
    let nullable_object = Type::DIRECT_OBJECT_FAMILY.join(Type::language(crate::ValueType::Null));
    assert_eq!(facts.field_type(atom("count")), Type::INT32);
    assert_eq!(
        facts.field_type(atom("link")),
        Type::language(crate::ValueType::Null)
    );
    assert_eq!(facts.field_type(atom("current")), nullable_object);
}

#[test]
fn a_field_takes_the_type_of_the_argument_its_constructor_is_called_with() {
    let program =
        program("function P(v) { this.v = v; } function mk() { return new P(3); } mk(); mk();");
    let facts = analyze(&program);
    let v = program
        .atoms
        .iter()
        .position(|atom| atom == "v")
        .expect("the field name") as u32;
    assert_eq!(facts.field_type(v), crate::typed_ir::Type::INT32);
}
