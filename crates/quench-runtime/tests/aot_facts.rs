//! The restored solver's unit tests as an integration target: the engine-layer test harness
//! still sits in quench-runtime-engine, so the core crate runs the facts tests directly.

//! Closed-world facts of small scripts: call targets, numbers, and the gate.

use quench_runtime::compile::aot_facts::analyze;
use quench_runtime::Engine;
use quench_runtime::bytecode::ResidualProgram;
use quench_runtime::typed_ir::Representation;

fn atom_of(program: &ResidualProgram, text: &str) -> u32 {
    program.atoms.iter().position(|atom| &atom[..] == text).expect("an atom with that name") as u32
}

fn program(source: &str) -> ResidualProgram {
    Engine::specialize(source, "aot-facts.js").unwrap()
}

/// The id of the function named `name`.
fn function_named(program: &ResidualProgram, name: &str) -> usize {
    let named = |id: usize| {
        program.with_record(id, |function| {
            function.name.is_some_and(|atom| {
                let text: &str = program.atoms[atom as usize].as_ref();
                text == name
            })
        })
    };
    (0..program.function_count()).find(|&id| named(id)).expect("a function with that name")
}

#[test]
fn a_global_function_called_by_name_is_its_call_target() {
    let program = program("function f() { return 1; } function g() { return f(); } g();");
    let facts = analyze(&program);
    let f = function_named(&program, "f") as u32;
    assert!(facts.call_targets.values().any(|&target| target == f));
}

#[test]
fn a_binding_written_twice_names_no_call_target() {
    let program = program(
        "var f = function () { return 1; }; f = function () { return 2; }; \
         function g() { return f(); } g();",
    );
    let facts = analyze(&program);
    let g = function_named(&program, "g") as u32;
    assert!(!facts.call_targets.keys().any(|&(function, _)| function == g));
}

#[test]
fn a_program_that_can_eval_has_no_facts() {
    let program = program("function f() { return 1; } f(); eval('1');");
    assert!(analyze(&program).is_empty());
}

#[test]
fn a_new_of_a_global_constructor_is_its_construct_target() {
    let program = program("function P(x) { this.x = x; } function make() { return new P(2); } make();");
    let facts = analyze(&program);
    let (p, make) = (function_named(&program, "P") as u32, function_named(&program, "make") as u32);
    assert!(facts.construct_targets.iter().any(|(&(function, _), &target)| function == make && target == p));
    assert!(!facts.call_targets.values().any(|&target| target == p), "a construction is no plain call target");
}

#[test]
fn an_int32_register_is_proven_int32() {
    let program = program("function n(a) { var i = 0; i = i | 3; return i; }");
    let facts = analyze(&program);
    let id = function_named(&program, "n");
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
    let atom = |name: &str| program.atoms.iter().position(|atom| &atom[..] == name).unwrap() as u32;
    use quench_runtime::typed_ir::Type;
    let nullable_object = Type::DIRECT_OBJECT_FAMILY.join(Type::language(quench_runtime::ValueType::Null));
    assert_eq!(facts.field_type(atom("count")), Type::INT32);
    assert_eq!(facts.field_type(atom("link")), Type::language(quench_runtime::ValueType::Null));
    assert_eq!(facts.field_type(atom("current")), nullable_object);
}

#[test]
fn a_field_takes_the_type_of_the_argument_its_constructor_is_called_with() {
    let program = program("function P(v) { this.v = v; } function mk() { return new P(3); } mk(); mk();");
    let facts = analyze(&program);
    let v = program.atoms.iter().position(|atom| &atom[..] == "v").expect("the field name") as u32;
    assert_eq!(facts.field_type(v), quench_runtime::typed_ir::Type::INT32);
}

#[test]
fn a_prototype_method_is_a_constant_field_and_call_target() {
    let program = program("function F() {} F.prototype.m = function m() { return 1; }; var f = new F(); f.m();");
    let facts = analyze(&program);
    let (f, m) = (function_named(&program, "F") as u32, function_named(&program, "m") as u32);
    assert!(facts.prototype_fields(f).contains(&atom_of(&program, "m")));
    assert_eq!(facts.field_type(atom_of(&program, "m")), quench_runtime::typed_ir::Type::function_body(m));
}

#[test]
fn a_closed_class_layout_keeps_int32_and_nullable_fields() {
    let program = program("function T() { this.n = 0; this.next = null; } function mk(t) { var x = new T(); x.next = t; } mk(new T());");
    let facts = analyze(&program);
    let t = function_named(&program, "T") as u32;
    let layout = facts.layout(t);
    assert!(layout.iter().any(|(atom, ty)| *atom == atom_of(&program, "n") && *ty == quench_runtime::typed_ir::Type::INT32), "{layout:?}");
    assert!(layout.iter().any(|(atom, ty)| *atom == atom_of(&program, "next") && ty.is_subtype(quench_runtime::typed_ir::Type::DIRECT_OBJECT_FAMILY.join(quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Null)))), "{layout:?}");
}

#[test]
fn a_closed_receiver_set_resolves_each_own_method() {
    let program = program("function A() {} A.prototype.run = function ra() { return 1; };
        function B() {} B.prototype.run = function rb() { return 2; };
        function go(t) { return t.run(); } go(new A()); go(new B());");
    let facts = analyze(&program);
    let go = function_named(&program, "go") as u32;
    let (a, b) = (function_named(&program, "ra") as u32, function_named(&program, "rb") as u32);
    let sets = facts.closed_call_sets(go);
    assert!(sets.iter().any(|(_, bodies)| bodies.contains(&a) && bodies.contains(&b)), "{sets:?}");
}

#[test]
fn a_filled_literal_array_has_an_int32_element_type() {
    let program = program("function T() { this.a = [0, 0, 0, 0]; } function f() { var t = new T(); t.a[0] = 1; t.a[1] = 2; } f();");
    let facts = analyze(&program);
    assert_eq!(facts.element_type(atom_of(&program, "a")), quench_runtime::typed_ir::Type::INT32, "{:?}", facts.element_types);
}
