//! A writer reached after a reader must invalidate that reader and its callers.

mod common;
use quench_runtime::bytecode::Atom;
use quench_runtime::typed_ir::Lattice;

use common::solved_from_script;
use quench_runtime::typed_ir::Type;

fn sees_later_write(source: &str) {
    let returned = solved_from_script(source, "outer").returned;
    let range = returned
        .ty
        .int_range()
        .expect("only numbers reach the read");
    assert!(range.min <= 1 && range.max >= 9, "{returned:?}");
}

#[test]
fn a_later_writer_wakes_a_capture_reader_and_its_caller() {
    sees_later_write(
        "let x=1; function outer(){return read()} function read(){return x}
         function write(){x=9} outer(); write();",
    );
}

#[test]
fn a_later_writer_wakes_a_reader_through_an_alias() {
    sees_later_write(
        "const x={n:1}; function outer(){return read(x)} function read(o){return o.n}
         function write(o){o.n=9} outer(); write(x);",
    );
}

#[test]
fn a_missing_property_is_a_dependency_too() {
    let returned = solved_from_script(
        "const x={}; function outer(){return x.n} function write(){x.n=9}
         outer(); write();",
        "outer",
    )
    .returned;
    let undefined = Type::language(quench_runtime::ValueType::Undefined);
    assert!(undefined.is_subtype(returned.ty));
    assert!(!returned.ty.is_subtype(undefined));
    assert!(returned.ty.is_subtype(Type::NUMBER.join(undefined)));
}

#[test]
fn a_later_unknown_key_can_change_an_earlier_named_read() {
    sees_later_write(
        "const x={n:1}; function outer(){return x.n}
         function write(k){x[k]=9} outer(); write(unknown);",
    );
}

#[test]
fn later_writes_reschedule_a_reader_after_its_first_revisit() {
    sees_later_write(
        "let x=1; function outer(){return x}
         function first(){x=2} function last(){x=9} outer(); first(); last();",
    );
}

#[test]
fn readers_above_the_inline_bitset_capacity_are_revisited() {
    let mut source = String::from("let x = 1;");
    for i in 0..140 {
        source.push_str(&format!("function unused{i}(){{return {i}}}"));
    }
    source.push_str("function outer(){return x} function write(){x=9} outer(); write();");
    sees_later_write(&source);
}

#[test]
fn an_uncalled_function_keeps_its_released_record() {
    use quench_runtime::Engine;
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
    use quench_runtime::staged::abstract_stage::Abstract;
    use quench_runtime::staged::{self, DecodeContext, abstract_program};

    let source = "function unused(n){let x=n+1;return x+n+1}";
    let program = Engine::specialize(source, "deferred.js").unwrap();
    let entry = AbstractFrame::entry(program.function(0), Slot::ANY);
    assert!(program.functions[1].record().is_none());
    let constant_at = |index| staged::Constant::from_pool(&program, index);
    let context = DecodeContext {
        constant_at: Some(&constant_at),
        ..DecodeContext::of(&program)
    };
    let results = abstract_program::solve(&mut Abstract::default(), &program, context, (0, entry));
    assert!(results[1].is_none());
    assert!(program.functions[1].record().is_none());
}

#[test]
fn a_nested_entry_reads_its_ancestors_dead_zone() {
    let source = "function parent(){function inner(){return x} inner(); let x=1}";
    assert_eq!(common::solved(source, "inner").returned.ty, Type::NEVER);
}

#[test]
fn only_empty_literals_can_omit_initial_stores() {
    use quench_runtime::staged::abstract_frame::Effect;
    for (literal, empty) in [
        ("{}", true),
        ("[]", true),
        ("[1]", false),
        ("[,]", false),
        ("{a: void 0}", false),
        ("{a: void 0, b: void 0}", false),
    ] {
        let source = format!("function step(){{var x={literal}; x.n=42; return x.n}}");
        let solved = common::solved(&source, "step");
        let record = solved
            .before
            .iter()
            .flatten()
            .any(|row| matches!(row.effect, Some(Effect::EmptyRecord(_))));
        assert_eq!(record, empty, "{source}");
    }
}

#[test]
fn array_origin_only_affects_the_inline_template() {
    use quench_runtime::staged::Allocation;
    for one_based in [true, false] {
        let empty = Allocation::Array {
            length: 0,
            numbers: false,
            one_based,
        };
        assert!(empty.empty_kind().is_some());
        assert_eq!(empty.inline_empty().is_some(), !one_based);
    }
}

#[test]
fn a_returned_reference_keeps_its_own_writes() {
    let returned = solved_from_script(
        "function make(){const o={}; o.x=7; return o}
         function outer(){const a=make(); const b=make(); return b.x} outer();",
        "outer",
    )
    .returned;
    assert!(returned.ty.is_subtype(Type::NUMBER), "{returned:?}");
    assert_ne!(returned.ty, Type::NEVER);
}

#[test]
fn writing_another_instance_does_not_initialize_the_first() {
    let returned = solved_from_script(
        "function make(){return {}}
         function outer(){const a=make(), b=make(); b.x=7; return a.x} outer();",
        "outer",
    )
    .returned;
    assert!(
        Type::language(quench_runtime::ValueType::Undefined).is_subtype(returned.ty),
        "{returned:?}"
    );
}

#[test]
fn conditional_field_writes_are_not_guarantees() {
    let returned = solved_from_script(
        "function make(flag){const o={}; if(flag)o.x=7; return o}
         function outer(){return make(true).x} outer(); make(false);",
        "outer",
    )
    .returned;
    assert!(
        Type::language(quench_runtime::ValueType::Undefined).is_subtype(returned.ty),
        "{returned:?}"
    );
}

#[test]
fn a_store_through_a_copy_initializes_the_returned_reference() {
    let result = solved_from_script(
        "function make(){const a={}, b=a, c=b; c.x=3; return a}
         function outer(){return make().x} outer();",
        "outer",
    )
    .returned;
    assert_ne!(result.ty, Type::NEVER);
    assert!(result.ty.is_subtype(Type::NUMBER), "{result:?}");
}

#[test]
fn a_replaced_copy_cannot_initialize_an_earlier_instance() {
    let result = solved_from_script(
        "function make(){return {}}
         function outer(){const a=make(); let b=a; b=make(); b.x=3; return a.x} outer();",
        "outer",
    )
    .returned;
    assert!(
        Type::language(quench_runtime::ValueType::Undefined).is_subtype(result.ty),
        "{result:?}"
    );
}

#[test]
fn only_aliases_common_to_both_paths_survive() {
    let result = solved_from_script(
        "function make(){return {}}
         function outer(flag){const a=make(); let b=a; if(flag)b=make(); b.x=3; return a.x}
         outer(true); outer(false);",
        "outer",
    )
    .returned;
    let undefined = Type::language(quench_runtime::ValueType::Undefined);
    assert!(undefined.is_subtype(result.ty), "{result:?}");
    assert!(!result.ty.is_subtype(undefined), "{result:?}");
}

#[test]
fn a_surviving_copy_keeps_the_proof_when_an_intermediate_copy_changes() {
    let result = solved_from_script(
        "function make(){return {}}
         function outer(){const a=make(); let b=a; const c=b; b=make(); c.x=3; return a.x}
         outer();",
        "outer",
    )
    .returned;
    assert_ne!(result.ty, Type::NEVER);
    assert!(result.ty.is_subtype(Type::NUMBER), "{result:?}");
}

#[test]
fn a_mixed_field_can_expose_callbacks_without_proving_a_callee() {
    use quench_runtime::ValueType;
    use quench_runtime::staged::Allocation;
    use quench_runtime::staged::abstract_frame::Slot;
    use quench_runtime::staged::abstract_stage::Abstract;

    let mut stage = Abstract::default();
    let object = Slot {
        value: stage.allocate((0, 0), Allocation::Empty),
        ty: Type::language(ValueType::Object),
    };
    let mut callback = |function| Slot {
        value: stage.allocate((0, function), Allocation::Closure { function }),
        ty: Type::language(ValueType::Function),
    };
    let first = callback(1);
    let second = callback(2);
    let untouched = callback(3);
    let mixed = first.join(&mut stage, Slot::ANY);
    assert!(stage.sites(mixed.value).is_empty());
    stage.named_store(object, Atom::from_raw(9), mixed);
    stage.named_store(object, Atom::from_raw(9), second);
    stage.named_store(untouched, Atom::from_raw(9), first);
    assert!(stage.take_released().is_empty());
    stage.release([object]);
    let mut entries = stage.take_released();
    entries.sort_unstable();
    assert_eq!(entries, [1, 2]);
}

#[test]
fn releasing_an_alias_invalidates_a_previous_field_read() {
    let returned = solved_from_script(
        "const x={n:1}; function read(){return x.n}
         function give(o){unknown(o)} read(); give(x);",
        "read",
    )
    .returned;
    assert_eq!(returned.ty, Type::ANY);
}

#[test]
fn captured_parameters_are_bound_before_the_body_runs() {
    let source = "function outer(x){function read(){return x} return read()}
                  outer(7);";
    common::returns_number(solved_from_script(source, "read"), "read", 7);
    assert_eq!(common::solved(source, "outer").returned.ty, Type::ANY);
}

#[test]
fn an_omitted_captured_argument_still_contributes_undefined() {
    let returned = solved_from_script(
        "function outer(x){function read(){return x} return read()}
         outer(7); outer();",
        "read",
    )
    .returned;
    assert!(Type::language(quench_runtime::ValueType::Undefined).is_subtype(returned.ty));
    assert!(
        !returned
            .ty
            .is_subtype(Type::language(quench_runtime::ValueType::Undefined))
    );
}

#[test]
fn mapped_arguments_cannot_freeze_the_initial_parameter() {
    let returned = solved_from_script(
        "function outer(x){function read(){return x} arguments[0]='changed'; return read()}
         outer(7);",
        "read",
    )
    .returned;
    assert!(Type::language(quench_runtime::ValueType::String).is_subtype(returned.ty));
}

#[test]
fn a_callback_keeps_the_initialization_that_preceded_its_creation() {
    let source = "function start(){var x=7; unknown(function read(){return x})}";
    common::returns_number(common::solve(source, Some("start"), "read"), "read", 7);
}

#[test]
fn an_escaping_callback_still_reads_later_writes() {
    let source = "function start(){var x=7; unknown(function read(){return x}); x=9}";
    let ty = common::solve(source, Some("start"), "read").returned.ty;
    let range = ty
        .int_range()
        .expect("only the two writes reach the callback");
    assert!(range.min <= 7 && range.max >= 9);
}

#[test]
fn a_conditional_write_is_not_guaranteed_when_a_callback_escapes() {
    let source = "function start(flag){var x; if(flag)x=7; unknown(function read(){return x})}";
    let ty = common::solve(source, Some("start"), "read").returned.ty;
    assert!(Type::language(quench_runtime::ValueType::Undefined).is_subtype(ty));
}

#[test]
fn a_late_creation_path_can_remove_a_high_captured_slot() {
    let mut source = String::from("function start(flag){");
    for i in 0..140 {
        source.push_str(&format!("var x{i};"));
    }
    source.push_str(
        "function make(){unknown(function read(){return x139})}
         function delayed(){make()}
         if(flag){x139=7;make()}else{delayed()}}",
    );
    let ty = common::solve(&source, Some("start"), "read").returned.ty;
    let absent = Type::language(quench_runtime::ValueType::Undefined);
    assert!(absent.is_subtype(ty));
    assert!(!ty.is_subtype(absent));
}

#[test]
fn a_write_reaches_a_second_read_of_the_same_prototype() {
    use quench_runtime::ValueType;
    let method = Type::language(ValueType::Function);
    for (setup, definite) in [
        ("C.prototype.f = function(){};", true),
        ("var p=C.prototype; p.f = function(){};", true),
        ("C.prototype.f = function(){}; flag(C);", false),
        ("C.prototype.f = function(){}; flag(C.prototype);", false),
        ("if (flag) C.prototype.f = function(){};", false),
        ("C.prototype.f = function(){}; C.prototype = {};", false),
        ("C.prototype.f = function(){}; C.prototype.f=void 0;", false),
    ] {
        let source = format!("function entry(flag) {{function C(){{}} {setup} return C.prototype.f;}}");
        let read = common::solved(&source, "entry").returned;
        assert_eq!(read.ty == method, definite, "{setup} {read:?}");
    }
}

#[test]
fn two_closures_created_at_one_site_have_distinct_prototypes() {
    let source = "function entry() {
        function make() { return function C(){}; }
        var first = make(), second = make();
        first.prototype.f = function(){};
        return second.prototype.f;
    }";
    let read = common::solved(source, "entry").returned;
    assert!(Type::language(quench_runtime::ValueType::Undefined).is_subtype(read.ty), "{read:?}");
}

#[test]
fn only_one_entry_edge_can_prove_a_callees_allocations_unique() {
    let make = "function make(){
        function C(){} C.prototype.read=function(){return 42};
        return C.prototype.read;
    }";
    let function = Type::language(quench_runtime::ValueType::Function);
    for (calls, single) in [
        ("return make();", true),
        ("var f = make(); return f;", true),
        ("function nested(){return make()} return nested();", true),
        ("function nested(){return make()} nested(); return nested();", false),
        ("make(); return make();", false),
        ("while (flag) { make(); flag=false; } return make();", false),
        ("do { var f=make(); } while(flag); return f;", false),
        ("function again(){make()} var f=make(); again(); return f;", false),
        ("var f=make(); flag(make); return f;", false),
    ] {
        let source = format!("function entry(flag) {{ {make} {calls} }}");
        let read = common::solved(&source, "entry").returned;
        assert_eq!(read.ty == function, single, "{calls} {read:?}");
    }
}

#[test]
fn one_array_call_can_invoke_its_callback_repeatedly() {
    let source = "function make() {
        function C(){} C.prototype.read=function(){return 42};
        return C.prototype.read;
    }
    [1,2].map(make);";
    let read = solved_from_script(source, "make").returned;
    assert!(Type::language(quench_runtime::ValueType::Undefined).is_subtype(read.ty), "{read:?}");
}
