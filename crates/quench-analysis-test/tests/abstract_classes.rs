//! Local closure metadata, prototype ownership and property definitions.
mod common;

use common::{returns_number, solved_from_script};
use quench_runtime::typed_ir::Type;

#[test]
fn class_methods_keep_their_own_prototype_and_captures() {
    let source = "function run() {
        let x = 3;
        class A { read() { return x; } }
        class B { read() { return 4; } }
        return A.prototype.read() + B.prototype.read();
    } run();";
    returns_number(solved_from_script(source, "run"), "run", 7);
}

#[test]
fn a_getter_is_not_an_ordinary_method_definition() {
    let source = "function run() {
        class C { get value() { return 7; } }
        return C.prototype.value;
    } run();";
    let solved = solved_from_script(source, "run");
    assert_eq!(solved.returned.ty, Type::ANY);
}

#[test]
fn a_constructed_instance_inherits_the_method_and_keeps_its_own_data() {
    let source = "function run() {
        class Box { constructor(x) { this.x = x; } read() { return this.x; } }
        return new Box(9).read();
    } run();";
    returns_number(solved_from_script(source, "run"), "run", 9);
}

#[test]
fn a_computed_key_cannot_install_an_unconditional_method() {
    let source = "function run(key) {
        class C { [key]() { return 7; } }
        return C.prototype.read;
    }";
    let solved = common::solved(source, "run");
    assert_eq!(solved.returned.ty, Type::ANY);
}

#[test]
fn a_read_of_the_inferred_name_stays_observable() {
    let source = "function run() { class C {} return C.name; } run();";
    assert_eq!(solved_from_script(source, "run").returned.ty, Type::ANY);
}

#[test]
fn a_join_cannot_borrow_the_address_of_another_path() {
    for other in ["null", "undefined", "{}", "new A()", "B.prototype"] {
        let source = format!(
            "function run(flag) {{ class A {{}} class B {{}} return flag ? A.prototype : {other}; }}"
        );
        let (stage, solved) = common::solve_with_stage(&source, Some("run"), "run");
        assert!(stage.may_lack_address(solved.returned), "{other}");
        assert!(!stage.prototype_object(solved.returned), "{other}");
    }
}

#[test]
fn a_fused_prototype_read_exposes_the_result_before_return() {
    let source = "function step(){
        function C(){} C.prototype.f = function(){return 42};
        return C.prototype.f;
    }";
    let body = common::solved(source, "step");
    let program = quench_runtime::Engine::specialize(source, "abstract.js").unwrap();
    let function = program.function(common::named(&program, "step"));
    let (pc, fused) = function.instructions().enumerate()
        .find(|(_, op)| op.split_return().1).unwrap();
    let row = fused.split_return().0;
    let value = body.normal_result(pc, row, row.result_register()).unwrap();
    assert_eq!(value, body.returned);
    assert_eq!(value.ty, Type::language(quench_runtime::ValueType::Function));
}

#[test]
fn static_and_instance_methods_with_the_same_key_have_distinct_cells() {
    let source = "function run() {
        let x = 3;
        class A { static read() { return x; } read() { return 4; } }
        class B { static read() { return 5; } }
        return A.read() + A.prototype.read() + B.read();
    } run();";
    returns_number(solved_from_script(source, "run"), "run", 12);
}

#[test]
fn static_method_proof_requires_a_known_ordinary_definition() {
    for definition in ["static get read() { return 7; }", "static [key]() { return 7; }"] {
        let source = format!("function run(key) {{ class C {{ {definition} }} return C.read; }}");
        assert_eq!(common::solved(&source, "run").returned.ty, Type::ANY);
    }
}

#[test]
fn a_write_through_an_alias_revokes_a_static_method_target() {
    let source = "function run(flag) {
        class C { static read() { return 7; } }
        let alias = C;
        if (flag) alias.read = undefined;
        return C.read;
    }";
    let ty = common::solved(source, "run").returned.ty;
    assert!(!ty.is_subtype(Type::language(quench_runtime::ValueType::Function)));
}
