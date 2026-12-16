//! Bindings solve from the rows' own capture, local and name steps: a script's functions and
//! globals, and a function's environment slots its closures read and write.

mod common;
use quench_runtime::bytecode::Atom;
use quench_runtime::typed_ir::Lattice;

use common::{returns_number, solved_from_script};
use quench_runtime::ValueType;
use quench_runtime::typed_ir::Type;

/// `name`, run from `source`'s script, returns `expected`.
fn returns(source: &str, name: &str, expected: i32) {
    returns_number(solved_from_script(source, name), name, expected);
}

#[test]
fn a_script_function_calls_a_script_function() {
    returns(
        "function square(x) { return (x * x) | 0; } function nine() { return square(3); } nine();",
        "nine",
        9,
    );
}

#[test]
fn a_script_lexical_reaches_the_functions_that_read_it() {
    returns(
        "const k = 4; function five() { return (k + 1) | 0; } five();",
        "five",
        5,
    );
}

#[test]
fn a_script_var_read_holds_undefined_until_stored() {
    let returned =
        solved_from_script("function read() { return k; } read(); var k = 2; read();", "read").returned;
    assert!(
        !returned.ty.is_subtype(Type::NUMBER)
            && returned
                .ty
                .is_subtype(Type::NUMBER.widen(Type::language(ValueType::Undefined))),
        "read returns {returned:?}"
    );
}

#[test]
fn a_script_var_stored_before_every_call_of_its_reader_holds_what_was_stored() {
    let returned =
        solved_from_script("var k = 2; function read() { return k; } read();", "read").returned;
    assert!(returned.ty.is_subtype(Type::NUMBER), "read returns {returned:?}");
}

#[test]
fn a_function_constant_reaches_its_closure() {
    returns(
        "function outer() { const q = 7; function inner() { return q; } return inner(); } outer();",
        "outer",
        7,
    );
}

/// A function expression is created where its statement stands. A declaration would be created
/// at the body's entry, before any store the body makes.
#[test]
fn a_closure_created_after_its_capture_is_stored_reads_it_initialized() {
    let source = "function outer() { var n = 1; var inner = function inner() { return n; }; return inner(); } outer();";
    let returned = solved_from_script(source, "inner").returned;
    assert!(returned.ty.is_subtype(Type::NUMBER), "inner returns {returned:?}");
}

#[test]
fn a_closure_created_before_its_capture_is_stored_may_read_undefined() {
    let source = "function outer() { var inner = function inner() { return n; }; var early = inner(); var n = 1; return early; } outer();";
    let returned = solved_from_script(source, "inner").returned;
    assert!(
        !returned.ty.is_subtype(Type::NUMBER)
            && returned
                .ty
                .is_subtype(Type::NUMBER.widen(Type::language(ValueType::Undefined))),
        "inner returns {returned:?}"
    );
}

/// A declaration is created at the body's entry, before the store. Its calls after the store run
/// the activation's own closure, which reads the stored value.
#[test]
fn a_hoisted_function_called_after_its_capture_is_stored_reads_it_initialized() {
    let source = "function outer() { function inner() { return n; } var n = 1; return inner(); } outer();";
    let returned = solved_from_script(source, "inner").returned;
    assert!(returned.ty.is_subtype(Type::NUMBER), "inner returns {returned:?}");
}

/// The same hoisted function is returned, so its closure leaves the activation that made it: a
/// call from another function may run it before any store of that activation.
#[test]
fn a_hoisted_function_passed_out_of_its_activation_may_read_undefined() {
    let source = "function outer() { function inner() { return n; } var n = 1; inner(); return inner; }
         function call() { var f = outer(); return f(); } call();";
    let returned = solved_from_script(source, "inner").returned;
    assert!(
        !returned.ty.is_subtype(Type::NUMBER)
            && returned
                .ty
                .is_subtype(Type::NUMBER.widen(Type::language(ValueType::Undefined))),
        "inner returns {returned:?}"
    );
}

#[test]
fn a_closure_store_joins_into_the_owner_read() {
    let source = "function owner() { let n = 1; const set = () => { n = 8; }; set(); return n | 0; } owner();";
    let returned = solved_from_script(source, "owner").returned;
    let range = returned.ty.int_range().expect("an int32");
    assert!(
        range.min <= 1 && range.max >= 8,
        "owner returns {returned:?}"
    );
}

#[test]
fn a_called_script_function_is_entered_with_its_arguments() {
    returns(
        "function add(a, b) { return (a + b) | 0; } function ten() { return add(4, 6); } ten();",
        "add",
        10,
    );
}

#[test]
fn only_the_single_activation_has_a_program_wide_cell() {
    use quench_runtime::staged::abstract_frame::Effect;
    let source = "function owner(n) { var x = 7; function get() { return x; } return get(); } owner(1);";
    let store = |effect| matches!(effect, Some(Effect::Environment { write: true, .. }));
    let once = common::solved(source, "owner");
    assert!(once.before.iter().flatten().any(|frame| store(frame.effect)));
    let direct = solved_from_script(source, "owner");
    assert!(direct.before.iter().flatten().any(|frame| store(frame.effect)));
    // A second call retires the single direct edge and its cell proof.
    let nested = solved_from_script(&format!("{source} owner(1);"), "owner");
    assert!(!nested.before.iter().flatten().any(|frame| store(frame.effect)));
}

#[test]
fn opening_a_dead_zone_needs_the_plain_local_proof_to_disappear() {
    use quench_runtime::staged::abstract_frame::Effect;
    for (body, safe) in [("let x = 7; return x;", true), ("return x; let x = 7;", false)] {
        let source = format!("(function step(a,b,c,d,e) {{ {body} }});");
        let solved = common::solved(&source, "step");
        let slot = solved.before.iter().flatten().find_map(|frame| match frame.effect {
            Some(Effect::Open(slot)) => Some(slot),
            _ => None,
        }).expect("opening the dead zone must be recorded");
        let program = quench_runtime::Engine::specialize(&source, "abstract.js").unwrap();
        let function = program.function(common::named(&program, "step"));
        assert_eq!(function.plain_local(&program, usize::from(slot)), safe);
        assert_eq!(function.written_frame_slots(&program).slot(slot).is_some(), safe);
    }
}

#[test]
fn a_script_var_a_function_adds_a_fraction_to_settles() {
    let returned =
        solved_from_script("var x = 0; function step() { x = x + 0.5; return x; } step();", "step").returned;
    assert!(returned.ty.is_subtype(Type::NUMBER), "step returns {returned:?}");
}

#[test]
fn a_sum_of_a_number_and_undefined_is_a_number() {
    let returned = solved_from_script("function f(k) { var u = k > 0 ? 1.5 : undefined; return u + 1; } f(3); f(-1);", "f").returned;
    assert!(returned.ty.is_subtype(Type::NUMBER), "f returns {returned:?}");
}


#[test]
fn an_int32_beside_undefined_keeps_its_int32s() {
    let returned = solved_from_script("function f(k) { var u = k > 0 ? 3 : undefined; return u; } f(3); f(-1);", "f").returned;
    let optional = Type::NUMBER.join(Type::language(ValueType::Undefined));
    assert_eq!(returned.ty, optional, "f returns {returned:?}");
    assert!(returned.value.reals().int32().is_some(), "f returns {returned:?}");
}

#[test]
fn undefined_plus_one_beside_an_int32_may_be_nan() {
    let returned = solved_from_script("function f(k) { var u = k > 0 ? 3 : undefined; return u + 1; } f(3); f(-1);", "f").returned;
    assert!(returned.value.reals().nan, "f returns {returned:?}");
}

#[test]
fn an_undefined_variable_plus_one_is_a_number_not_a_bigint() {
    let returned = solved_from_script("function f() { var x; x = x + 1; return x; } f();", "f").returned;
    assert!(returned.ty.is_subtype(Type::NUMBER), "f returns {returned:?}");
}

#[test]
fn an_undefined_variable_incremented_is_a_number_not_a_bigint() {
    let returned = solved_from_script("function f() { var x; x++; return x; } f();", "f").returned;
    assert!(returned.ty.is_subtype(Type::NUMBER), "f returns {returned:?}");
}

#[test]
fn a_bigint_operand_keeps_the_bigint_answer() {
    let returned = solved_from_script("function f() { var b = 3n; return b + 1n; } f();", "f").returned;
    assert!(Type::language(ValueType::BigInt).is_subtype(returned.ty), "f returns {returned:?}");
}

#[test]
fn a_normal_return_carries_the_callees_definite_stores() {
    returns(
        "var x; function init() { x = 42; } function setup() { init(); }
         function read() { return x; } setup(); read();",
        "read",
        42,
    );
}

#[test]
fn a_conditional_store_is_not_guaranteed_by_return() {
    let result = solved_from_script(
        "var x; function init(flag) { if (flag) return; x = 42; }
         function read() { return x; } init(true); read(); init(false); read();",
        "read",
    ).returned;
    assert!(Type::language(ValueType::Undefined).is_subtype(result.ty));
}

#[test]
fn a_store_must_hold_for_every_returning_target() {
    let result = solved_from_script(
        "var x; function init() { x = 42; } function skip() {}
         function apply(f) { f(); return x; } apply(init); apply(skip);",
        "apply",
    ).returned;
    assert!(Type::language(ValueType::Undefined).is_subtype(result.ty));
    assert!(!result.ty.is_subtype(Type::language(ValueType::Undefined)));
}

#[test]
fn a_throwing_initializer_does_not_reach_the_next_statement() {
    returns(
        "var x; function init(flag) { if (flag) throw 1; x = 7; }
         function run(flag) { init(flag); return x; }
         run(false); run(true);",
        "run",
        7,
    );
}

#[test]
fn a_recursive_initializer_propagates_its_base_case() {
    returns(
        "var x; function init(n) { if (n) return init(n - 1); x = 13; }
         function run() { init(3); return x; } run();",
        "run",
        13,
    );
}

#[test]
fn two_paths_store_the_same_bindings_in_opposite_orders() {
    returns(
        "var x, y; function init(flag) {
             if (flag) { x = 19; y = 23; } else { y = 23; x = 19; }
         }
         function read() { return (x + y) | 0; }
         init(true); read(); init(false); read();",
        "read",
        42,
    );
}

#[test]
fn a_normal_return_initializes_a_shared_field_through_an_alias() {
    returns(
        "var target = {}; function install(o) { o.answer = 42; }
         function setup() { install(target); }
         function read() { return target.answer; } setup(); read();",
        "read",
        42,
    );
}

#[test]
fn a_returning_path_can_leave_the_shared_field_absent() {
    let result = solved_from_script(
        "var target = {}; function install(o, flag) { if (flag) o.answer = 42; }
         function read() { return target.answer; }
         install(target, false); read(); install(target, true); read();",
        "read",
    ).returned;
    assert!(Type::language(ValueType::Undefined).is_subtype(result.ty));
    assert!(!result.ty.is_subtype(Type::language(ValueType::Undefined)));
}

#[test]
fn returning_from_a_store_cannot_initialize_another_instance() {
    let result = solved_from_script(
        "function make() { return {}; } function install(o) { o.answer = 42; }
         var a = make(), b = make(); function read() { return b.answer; }
         install(a); read();",
        "read",
    ).returned;
    assert!(Type::language(ValueType::Undefined).is_subtype(result.ty));
}

#[test]
fn captured_constant_overwrites_the_marker_before_the_first_observer() {
    use quench_runtime::staged::abstract_frame::Effect;
    let source = "function step() {
        let x = 7;
        class C { static read() { return x; } }
        return C.read();
    }";
    let solve = common::solved(source, "step");
    let open = solve.before[0].as_ref().unwrap();
    assert!(matches!(open.effect, Some(Effect::Virtual)), "{:?}", open.effect);
    assert!(solve.before.iter().flatten().any(|row| {
        matches!(row.effect, Some(Effect::Environment { write: true, .. }))
    }));
    common::returns_number(solve, "step", 7);
}

#[test]
fn an_early_capture_read_keeps_the_marker_even_on_one_branch() {
    use quench_runtime::staged::abstract_frame::Effect;
    for init in ["read()", "flag ? read() : 7", "flag ? 7 : read()"] {
        let source = format!(
            "function step(flag) {{ let x = {init}; function read() {{return x}} return read(); }}"
        );
        let solve = common::solved(&source, "step");
        assert!(matches!(solve.before[0].as_ref().unwrap().effect, Some(Effect::Open(_))), "{init}");
    }
}

#[test]
fn stored_facts_intersect_by_identity_across_different_initialization_orders() {
    use quench_runtime::staged::abstract_bindings::{Binding, Stored};
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
    use quench_runtime::staged::abstract_stage::Abstract;
    let cells = [
        Stored::Local(1),
        Stored::Binding(Binding::Name(Atom::from_raw(1))),
        Stored::Field(1, Atom::from_raw(1)),
        Stored::Captured(Binding::Name(Atom::from_raw(1))),
    ];
    let mut stage = Abstract::default();
    for mask in 0..(1 << cells.len()) {
        let mut other = AbstractFrame::new(1, Slot::ANY);
        let mut incoming: Vec<_> = cells.iter().enumerate()
            .filter_map(|(i, &cell)| (mask & (1 << i) != 0).then_some(cell))
            .collect();
        for _ in 0..cells.len() {
            let mut frame = AbstractFrame::new(1, Slot::ANY);
            other.stored = incoming.iter().copied().collect();
            frame.stored = cells.into_iter().collect();
            let original = frame.stored.clone();
            let mut expected = cells.to_vec();
            expected.retain(|cell| incoming.contains(cell));
            let changed = frame.join(&mut stage, &other);
            assert_eq!(&*frame.stored, expected);
            assert_eq!(&*original, &cells);
            assert_eq!(changed, expected.len() != cells.len());
            if !changed {
                assert!(std::ptr::eq(&*original, &*frame.stored));
            }
            if !incoming.is_empty() {
                incoming.rotate_left(1);
            }
        }
    }
}

#[test]
fn successor_facts_share_until_a_write_or_a_lost_guarantee() {
    use quench_runtime::staged::abstract_bindings::Stored;
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
    use quench_runtime::staged::abstract_stage::Abstract;

    let mut entry = AbstractFrame::new(1, Slot::ANY);
    entry.stored.extend([Stored::Local(1)]);
    let mut branch = entry.clone();
    branch.stored.extend([]);
    assert!(std::ptr::eq(&*entry.stored, &*branch.stored));
    branch.stored.extend([Stored::Local(2)]);
    assert_eq!(&*entry.stored, &[Stored::Local(1)]);
    assert_eq!(&*branch.stored, &[Stored::Local(1), Stored::Local(2)]);
    let mut stage = Abstract::default();
    assert!(!entry.join(&mut stage, &branch));
    assert!(branch.join(&mut stage, &entry));
    assert_eq!(entry.stored, branch.stored);
    let empty = AbstractFrame::new(1, Slot::ANY);
    assert!(branch.join(&mut stage, &empty));
    assert_eq!(branch.stored, empty.stored);
    assert_eq!(&*entry.stored, &[Stored::Local(1)]);
}
