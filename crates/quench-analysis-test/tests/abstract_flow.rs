//! The abstract solve (`staged::abstract_program`) derives a program's facts from its staged rows
//! alone: constants fold through the operator rows, a branch whose condition the rows decide sends
//! control along one edge only, loops settle, and a call returns what its callee does.

use quench_runtime::bytecode::Constant;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_program;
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

/// The solve of `source`'s function `name`, entered with any word in every register, with the
/// program's immediate constants (Numbers, Booleans, `null`, `undefined`) typed by their values.
fn solved(source: &str, name: &str) -> Solved {
    let program =
        Engine::specialize(source, "abstract.js").unwrap_or_else(|errors| panic!("{errors:?}"));
    let index = named(&program, name);
    let function = program.function(index);
    let mut entry = AbstractFrame::new(usize::from(function.registers), Slot::ANY);
    entry.slots.fill(Slot::ANY);
    let constant_at = |index: usize| {
        let value = match program.constants.get(index)? {
            Constant::Number(number) => Value::number(*number),
            Constant::Boolean(boolean) => Value::boolean(*boolean),
            Constant::Null => Value::NULL,
            Constant::Undefined => Value::UNDEFINED,
            _ => return None,
        };
        Some(staged::Constant::untyped(value))
    };
    let context = DecodeContext {
        constant_at: Some(&constant_at),
        ..DecodeContext::of(&program)
    };
    let mut stage = Abstract::default();
    let mut functions =
        abstract_program::solve(&mut stage, &program, context, (index as u32, entry));
    functions[index].take().expect("the entry is solved")
}

/// `name` in `source` returns one word: an int32 or a binary64 as the number `expected`.
fn returns(source: &str, name: &str, expected: i32) {
    let returned = solved(source, name).returned;
    let word = returned.value.word.as_constant();
    let int = u64::from(expected as u32);
    let number = f64::from(expected).to_bits();
    assert!(
        word == Some(int) || word == Some(number),
        "{name} returns {returned:?}"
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
    let solved = solved(
        "function count(n) { let s = 0; for (let i = 0; i < n; i++) { s = (s + 1) | 0; } return s; } count(9);",
        "count",
    );
    assert!(
        !solved.returned.value.word.is_bottom(),
        "the return is reached"
    );
    // The tail the compiler leaves after the last return is the one block no path reaches.
    let reached = solved
        .entries
        .iter()
        .filter(|entry| entry.is_some())
        .count();
    assert_eq!(
        reached + 1,
        solved.entries.len(),
        "every block but the dead tail is reached"
    );
}

#[test]
fn a_call_of_a_declared_function_returns_what_it_returns() {
    returns(
        "function nine() { function square(x) { return (x * x) | 0; } return square(3); } nine();",
        "nine",
        9,
    );
}

#[test]
fn a_call_of_a_closure_enters_the_function_its_site_makes() {
    returns(
        "function five() { const next = function (a) { return (a + 1) | 0; }; return next(4); } five();",
        "five",
        5,
    );
}

#[test]
fn an_if_else_if_else_chain_takes_its_decided_arm() {
    returns(
        "function chain() { let x; if (1 > 2) { x = 1; } else if (2 > 3) { x = 2; } else { x = 3; } return x | 0; } chain();",
        "chain",
        3,
    );
}

#[test]
fn a_while_loop_with_break_and_continue_leaves_a_constant_after_it() {
    returns(
        "function after_while(n) { let x = 0; let i = 0; while (i < n) { i = i + 1; if (i === 2) continue; if (i === 3) break; } x = 4; return x | 0; } after_while(9);",
        "after_while",
        4,
    );
}

#[test]
fn a_do_while_loop_with_break_and_continue_leaves_a_constant_after_it() {
    returns(
        "function after_do(n) { let i = 0; do { i = i + 1; if (i === 2) continue; if (i === 3) break; } while (i < n); let x = 5; return x | 0; } after_do(9);",
        "after_do",
        5,
    );
}

#[test]
fn a_for_loop_with_break_and_continue_leaves_a_constant_after_it() {
    returns(
        "function after_for(n) { let y = 0; for (let i = 0; i < n; i++) { if (i === 1) continue; if (i === 4) break; y = y + 1; } let x = 6; return x | 0; } after_for(9);",
        "after_for",
        6,
    );
}

#[test]
fn a_variable_assigned_after_a_loop_is_known_after_it() {
    returns(
        "function known(n) { let x = 0; for (let i = 0; i < n; i++) { x = (x + 1) | 0; } x = 7; return x | 0; } known(3);",
        "known",
        7,
    );
}

#[test]
fn a_dense_switch_takes_only_the_case_its_selector_names() {
    returns(
        "function dense() { let k = 2; let x = 0; switch (k) { case 0: x = 10; break; case 1: x = 11; break; case 2: x = 12; break; case 3: x = 14; break; default: x = 13; } return x | 0; } dense();",
        "dense",
        12,
    );
}

#[test]
fn a_sparse_switch_takes_only_the_case_its_selector_names() {
    returns(
        "function sparse() { let k = 100; let x = 0; switch (k) { case 1: x = 1; break; case 100: x = 2; break; case 5000: x = 3; break; default: x = 4; } return x | 0; } sparse();",
        "sparse",
        2,
    );
}

#[test]
fn a_logical_and_with_a_decided_falsy_left_operand_yields_it() {
    returns(
        "function and_short() { let a = 0; let r = a && 5; return r | 0; } and_short();",
        "and_short",
        0,
    );
}

#[test]
fn a_logical_or_with_a_decided_truthy_left_operand_yields_it() {
    returns(
        "function or_short() { let a = 4; let r = a || 5; return r | 0; } or_short();",
        "or_short",
        4,
    );
}

#[test]
fn a_nullish_coalescing_with_a_decided_non_nullish_left_operand_yields_it() {
    returns(
        "function nullish() { let a = 0; let r = a ?? 9; return r | 0; } nullish();",
        "nullish",
        0,
    );
}

#[test]
fn a_conditional_expression_takes_its_decided_branch() {
    returns(
        "function ternary() { let a = 3; let r = a > 2 ? 4 : 5; return r | 0; } ternary();",
        "ternary",
        4,
    );
}

#[test]
fn a_caught_throw_reaches_its_handler() {
    returns(
        "function caught() { let x = 0; try { throw 1; } catch (e) { x = 5; } return x | 0; } caught();",
        "caught",
        5,
    );
}

#[test]
fn a_finally_block_runs_after_its_try_block() {
    returns(
        "function finally_runs() { let x = 0; try { x = 1; } finally { x = 2; } return x | 0; } finally_runs();",
        "finally_runs",
        2,
    );
}

#[test]
fn a_labeled_break_leaves_nested_loops_to_the_code_after_them() {
    returns(
        "function labeled(n) { let x = 0; outer: for (let i = 0; i < n; i++) { for (let j = 0; j < n; j++) { if (j === 2) break outer; } } x = 6; return x | 0; } labeled(9);",
        "labeled",
        6,
    );
}

#[test]
fn an_early_return_inside_a_loop_is_the_only_return_reached() {
    returns(
        "function early() { for (let i = 0; i < 10; i++) { return 7 | 0; } return 8 | 0; } early();",
        "early",
        7,
    );
}
