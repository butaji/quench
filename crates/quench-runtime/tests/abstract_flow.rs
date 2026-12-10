//! The abstract solve (`staged::abstract_flow`) derives a function's facts from its staged rows
//! alone: constants fold through the operator rows, and a branch whose condition the rows decide
//! sends control along one edge only.

use quench_runtime::bytecode::Constant;
use quench_runtime::staged::abstract_flow;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::{self, DecodeContext};
use quench_runtime::{Engine, ResidualProgram, Value};

/// The function of `program` named `name`.
fn named(program: &ResidualProgram, name: &str) -> usize {
    (0..program.functions.len())
        .find(|&index| {
            let atom = program.function(index).name;
            atom.and_then(|atom| program.atoms.get(atom as usize))
                .is_some_and(|text| text == name)
        })
        .unwrap_or_else(|| panic!("no function {name}"))
}

/// The word `name` in `source` returns, where the solve proves it one word: an int32 or a binary64
/// as the number `expected`.
fn returns(source: &str, name: &str, expected: i32) {
    let program =
        Engine::specialize(source, "abstract.js").unwrap_or_else(|errors| panic!("{errors:?}"));
    let function = program.function(named(&program, name));
    let mut entry = AbstractFrame::new(usize::from(function.registers), Slot::ANY);
    entry.slots.fill(Slot::ANY);
    let mut stage = Abstract::default();
    let constant_at = |index: usize| match program.constants.get(index) {
        Some(Constant::Number(number)) => Some(staged::Constant::untyped(Value::number(*number))),
        _ => None,
    };
    let context = DecodeContext {
        constant_at: Some(&constant_at),
        ..DecodeContext::of(&program)
    };
    let solved = abstract_flow::solve(&mut stage, function, context, entry);
    let word = solved.returned.word.as_constant();
    let int = u64::from(expected as u32);
    let number = f64::from(expected).to_bits();
    assert!(
        word == Some(int) || word == Some(number),
        "{name} returns {:?}",
        solved.returned
    );
}

#[test]
fn constants_fold_through_the_operator_rows() {
    returns(
        "function seven() { let x = 3; let y = x + 4; return y | 0; } seven();",
        "seven",
        7,
    );
}

#[test]
fn a_decided_branch_sends_one_edge() {
    returns(
        "function five(c) { let x; if (1 < 2) { x = 5; } else { x = 6; } return x | 0; } five(0);",
        "five",
        5,
    );
}

#[test]
fn an_int32_add_runs_as_the_binary64_row_decodes_it() {
    returns(
        "function add() { let x = 3; return x + 4; } add();",
        "add",
        7,
    );
}

#[test]
fn a_bitwise_operand_truncates_through_the_stage() {
    returns(
        "function or() { let x = 7.5; return x | 0; } or();",
        "or",
        7,
    );
}

#[test]
fn a_loop_widens_to_its_fixpoint() {
    let source = "function count(n) { let s = 0; for (let i = 0; i < n; i++) { s = (s + 1) | 0; } return s; } count(9);";
    let program =
        Engine::specialize(source, "abstract.js").unwrap_or_else(|errors| panic!("{errors:?}"));
    let function = program.function(named(&program, "count"));
    let mut entry = AbstractFrame::new(usize::from(function.registers), Slot::ANY);
    entry.slots.fill(Slot::ANY);
    let solved = abstract_flow::solve(
        &mut Abstract::default(),
        function,
        DecodeContext::of(&program),
        entry,
    );
    assert!(!solved.returned.word.is_bottom(), "the return is reached");
    // The tail the compiler leaves after the last return is the one block no path reaches.
    let reached = solved.entries.iter().filter(|entry| entry.is_some()).count();
    assert_eq!(reached + 1, solved.entries.len(), "every block but the dead tail is reached");
}
