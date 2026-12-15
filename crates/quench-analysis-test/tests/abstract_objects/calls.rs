//! Tests the calls a frame defers, the host and console methods, and the named effects a method call keeps.

use quench_runtime::bytecode::Register;
use super::common;
use super::common::{returns_number, solved_from_script};
use super::{entered, assert_method_target};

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
