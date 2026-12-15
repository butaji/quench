//! The abstract VM's objects (`staged::abstract_objects`): a literal's fields, a prototype's
//! methods and a construction's receiver are cells of their allocation sites, so a method call
//! resolves to the closures its receiver's chain holds, and a closure handed to code the solve
//! does not see is entered with any arguments.

mod common;
use quench_runtime::bytecode::Register;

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
fn a_literal_key_passed_to_a_function_selects_one_closure() {
    let source = "function first() { return 3; } function second() { return 7; }
                  var table = {};
                  var a = 'one', b = 'two';
                  table[a] = first; table[b] = second;
                  function load(k) { return table[k](); } load('two');";
    returns_number(solved_from_script(source, "load"), "load", 7);
}

#[test]
fn a_literal_key_reads_its_named_field() {
    let source = "function pick(o, k) { return o[k]; } pick({a: 3, b: 4}, 'a');";
    returns_number(solved_from_script(source, "pick"), "pick", 3);
}

#[test]
fn a_numeric_string_store_reaches_an_element_read() {
    entered(
        "function f() { return 4; } var a = []; var k = '1'; a[k] = f; a[1]();",
        "f",
    );
}

#[test]
fn joining_distinct_literal_keys_keeps_both_possible_targets() {
    let source = "function f() { return 3; } function g() { return 4; }
                  var o = {a: f, b: g};
                  function call(k) { return o[k](); } call('a'); call('b');";
    entered(source, "f");
    entered(source, "g");
}

#[test]
fn joining_literal_keys_excludes_unrelated_properties() {
    let source = "function pick(k) { return table[k]; }
                  var table = {a: 7, b: 7, other: 99};
                  pick('a'); pick('b');";
    returns_number(solved_from_script(source, "pick"), "pick", 7);
}

#[test]
fn an_array_call_defers_its_result_until_the_arguments_are_read() {
    use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
    use quench_runtime::staged::abstract_stage::Abstract;
    use quench_runtime::staged::{self, Arguments, Operation, Passing, Step};
    let mut frame = AbstractFrame::new(3, Slot::ANY);
    let mut stage = Abstract::default();
    let list = Slot::of_type(quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Object));
    frame.slots[2] = list;
    let call = |passing| Operation::SpreadCall {
        destination: Register::from_raw(2),
        callee: Register::from_raw(0),
        receiver: Register::from_raw(1),
        arguments: Arguments::Window { first: Register::from_raw(2), count: 1 },
        passing,
    };
    let answer = staged::step(&mut stage, &mut frame, call(Passing::Array));
    assert!(matches!(answer, Step::Value(_)));
    let Some(quench_runtime::staged::abstract_frame::Effect::Call(site, array)) = frame.effect.take() else {
        panic!("expected deferred array call");
    };
    assert_eq!(array, Some(site.result));
    assert_eq!(frame.slots[2], list);
    let spread = staged::step(&mut stage, &mut frame, call(Passing::Iterable));
    assert!(matches!(spread, Step::Unresolved));
    assert!(frame.effect.is_none());
}

#[test]
fn a_console_alias_keeps_the_host_result() {
    let source = "function run() { const write = console.log; return write(5); } run();";
    let returned = solved_from_script(source, "run").returned;
    assert_eq!(
        returned.value.word.as_constant(),
        Some(quench_runtime::Value::UNDEFINED.to_bits())
    );
}

#[test]
fn a_local_console_uses_its_own_method() {
    let source = "function run(console) { return console.log(); }
                  run({ log: function () { return 7; } });";
    returns_number(solved_from_script(source, "run"), "run", 7);
}

#[test]
fn a_replaced_host_method_cannot_fold_to_the_original() {
    let source = "function replacement() { return 7; }
                  console.log = replacement; console.log();";
    entered(source, "replacement");
}

#[test]
fn named_effects_keep_the_receiver_only_on_the_accessing_row() {
    use quench_runtime::staged::abstract_frame::{Access, Effect};
    let solved = common::solved(
        "function step(){ var x = {}; x.answer = 42; return x.answer; }",
        "step",
    );
    let mut effects = solved.before.iter().flatten().filter_map(|frame| frame.effect);
    assert!(matches!(effects.next(), Some(Effect::EmptyRecord(_))));
    let Some(Effect::Field { base, atom, access: Access::Store(_) }) = effects.next() else {
        panic!("missing named store");
    };
    let Some(Effect::Field { base: read, atom: key, access: Access::Read(..) }) = effects.next() else {
        panic!("missing named read");
    };
    assert_eq!((base, atom), (read, key));
    assert!(effects.next().is_none());
    assert!(solved.entries.iter().flatten().all(|entry| entry.effect.is_none()));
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

#[test]
fn a_method_keeps_the_function_the_row_resolved() {
    let source = "function step(){ var x = { f: function answer(){ return 4; } }; return x.f(); }";
    let solved = common::solved(source, "step");
    assert_method_target(source, &solved);
    returns_number(solved, "step", 4);
}

#[test]
fn release_visits_each_reachable_closure_once_across_cycles_and_new_stores() {
    use quench_runtime::staged::Allocation;
    use quench_runtime::staged::abstract_frame::Slot;
    use quench_runtime::staged::abstract_stage::Abstract;
    use quench_runtime::{ValueType, typed_ir::Type};

    let mut stage = Abstract::default();
    let mut closure = |function| Slot {
        value: stage.allocate((0, function), Allocation::Closure { function }),
        ty: Type::language(ValueType::Function),
    };
    let first = closure(0);
    for i in 1..130 {
        closure(i);
    }
    let last = closure(130);
    let later = closure(131);
    stage.named_store(first, quench_runtime::bytecode::Atom::from_raw(0), last);
    stage.named_store(last, quench_runtime::bytecode::Atom::from_raw(0), first);
    stage.release([first]);
    assert_eq!(stage.take_released(), vec![0, 130]);
    stage.release([last]);
    assert!(stage.take_released().is_empty());
    stage.named_store(last, quench_runtime::bytecode::Atom::from_raw(1), later);
    assert_eq!(stage.take_released(), vec![131]);
}

#[test]
fn a_keyed_store_initializes_a_named_read_through_an_alias() {
    let source = "var table = {}, key = 'answer'; table[key] = 7;
                  function read(alias) { return alias.answer; } read(table);";
    returns_number(solved_from_script(source, "read"), "read", 7);
}

#[test]
fn a_named_store_initializes_a_keyed_read_in_the_callee() {
    let source = "var table = {}; table.answer = 7;
                  function read(k) { return table[k]; } read('answer');";
    returns_number(solved_from_script(source, "read"), "read", 7);
}

#[test]
fn a_read_before_initialization_keeps_the_missing_case() {
    let source = "var table = {}; function read() { return table.answer; }
                  read(); table.answer = 7; read();";
    let returned = solved_from_script(source, "read").returned;
    assert!(!returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER));
}

#[test]
fn a_multi_key_store_does_not_initialize_either_key() {
    let source = "var table = {}; function write(k) { table[k] = 7; return table.answer; }
                  write('other'); write('answer');";
    let returned = solved_from_script(source, "write").returned;
    assert!(!returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER));
}

#[test]
fn a_conditional_field_store_is_not_definite_at_the_join() {
    use quench_runtime::staged::abstract_frame::{Access, Effect};
    use quench_runtime::staged::closed_numbers::NumberHeld;
    let source = "function read(flag) { var table = {}; if (flag) table.answer = 7;
                  return table.answer; }";
    let solved = common::solved(source, "read");
    assert!(!solved.returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER));
    assert!(solved.before.iter().flatten().any(|row| matches!(
        row.effect,
        Some(Effect::Field { access: Access::Read(_, Some(NumberHeld::Optional)), .. })
    )));
}

#[test]
fn one_allocation_site_in_a_loop_can_make_distinct_records() {
    let source = "function read(n) { var first;
                  for (var i = 0; i < n; ++i) { var t = {}; if (!i) first = t; }
                  t.answer = 7; return first.answer; }";
    let returned = common::solved(source, "read").returned;
    assert!(!returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER));
}

#[test]
fn two_different_stores_can_initialize_the_same_field_on_every_path() {
    let source = "function read(flag) { var table = {}; var key = 'answer';
                  if (flag) table.answer = 7; else table[key] = 7;
                  return table.answer; }";
    common::returns(source, "read", 7);
}

#[test]
fn a_missing_key_among_several_reads_keeps_the_missing_case() {
    let source = "var table = {}; table.answer = 7;
                  function read(k) { return table[k]; } read('answer'); read('missing');";
    let returned = solved_from_script(source, "read").returned;
    let nil = quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Undefined);
    assert!(nil.is_subtype(returned.ty));
    assert!(!returned.ty.is_subtype(nil));
}

#[test]
fn a_method_stored_on_an_empty_record_is_a_definite_callee() {
    let source = "var table = {}; table.answer = function answer() { return 7; };
                  function read() { return table.answer(); } read();";
    let solved = solved_from_script(source, "read");
    assert_method_target(source, &solved);
    returns_number(solved, "read", 7);
}

#[test]
fn a_static_key_and_a_named_read_share_a_record_and_cell() {
    use quench_runtime::staged::abstract_frame::{Access, Effect};
    let solved = common::solved(
        "function read(){ var o = {}, k = 'value'; o[k] = 7; return o.value + o[k]; }",
        "read",
    );
    let fields: Vec<_> = solved.before.iter().flatten().filter_map(|row| match row.effect {
        Some(Effect::Field { base, atom, access }) => Some((base, atom, access)),
        _ => None,
    }).collect();
    let [(base, key, Access::Store(_)), (a, i, Access::Read(..)), (b, j, Access::Read(..))] =
        fields.as_slice() else { panic!("missing field effects: {fields:?}") };
    assert_eq!((base, key), (a, i));
    assert_eq!((base, key), (b, j));
}

#[test]
fn a_join_of_distinct_keys_cannot_select_one_field_plan() {
    use quench_runtime::staged::abstract_frame::Effect;
    let solved = solved_from_script(
        "function pick(o,k){o[k]=3;return o[k];} var t={};pick(t,'a');pick(t,'b');",
        "pick",
    );
    assert!(solved.before.iter().flatten().all(|row| !matches!(row.effect, Some(Effect::Field { .. }))));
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

#[test]
fn a_prototype_method_stored_before_the_read_is_its_own_function() {
    use quench_runtime::{ValueType, typed_ir::Type};
    let source = "function C() { this.v = 1; } C.prototype.get = function () { return this.v; }; \
                  function run() { var c = new C(); return c.get; } run();";
    let returned = solved_from_script(source, "run").returned;
    assert!(returned.ty.is_subtype(Type::language(ValueType::Function)), "run returns {returned:?}");
}

#[test]
fn a_prototype_method_call_returns_its_number() {
    let source = "function C() { this.v = 1; } C.prototype.get = function () { return this.v; }; \
                  function run() { var c = new C(); return c.get(); } run();";
    let returned = solved_from_script(source, "run").returned;
    assert!(returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER), "run returns {returned:?}");
}

#[test]
fn a_proto_store_redirects_the_chain_a_method_read_follows() {
    use quench_runtime::{ValueType, typed_ir::Type};
    let source = "function C() { } C.prototype.get = function () { return 1; }; \
                  function run() { var c = new C(); c.__proto__ = {}; return c.get; } run();";
    let returned = solved_from_script(source, "run").returned;
    assert!(!returned.ty.is_subtype(Type::language(ValueType::Function)), "run returns {returned:?}");
}

#[test]
fn a_prototype_replaced_after_its_method_store_keeps_the_missing_case() {
    use quench_runtime::{ValueType, typed_ir::Type};
    let source = "function C() { } C.prototype.get = function () { return 1; }; \
                  C.prototype = {}; function run() { return new C().get; } run();";
    let returned = solved_from_script(source, "run").returned;
    assert!(!returned.ty.is_subtype(Type::language(ValueType::Function)), "run returns {returned:?}");
}

#[test]
fn a_realm_array_of_a_length_holds_holes_of_that_length() {
    use quench_runtime::staged::abstract_frame::Slot;
    use quench_runtime::typed_ir::{IntRange, Type};
    let source = "function run() { var a = new Array(3); a[0] = 1; \
                  console.log(a[0] + a[1]); return a; } run();";
    let (mut stage, solved) = common::solve_with_stage(source, None, "run");
    let &[site] = stage.sites(solved.returned.value) else { panic!("one array site") };
    assert_eq!(stage.dense_at(site), Some(3));
    let read = stage.element_at(solved.returned, Slot::of_ints(IntRange { min: 1, max: 1 }));
    assert!(Type::UNDEFINED.is_subtype(read.ty), "a hole reads undefined: {read:?}");
    assert!(Type::NUMBER.is_subtype(read.ty), "a stored element reads a Number: {read:?}");
}
