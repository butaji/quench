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
/// program's Number constants typed.
fn solved(source: &str, name: &str) -> Solved {
    let program =
        Engine::specialize(source, "abstract.js").unwrap_or_else(|errors| panic!("{errors:?}"));
    let index = named(&program, name);
    let function = program.function(index);
    let mut entry = AbstractFrame::new(usize::from(function.registers), Slot::ANY);
    entry.slots.fill(Slot::ANY);
    let constant_at = |index: usize| match program.constants.get(index) {
        Some(Constant::Number(number)) => Some(staged::Constant::untyped(Value::number(*number))),
        _ => None,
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
fn an_int32_subtraction_folds() {
    returns(
        "function sub() { let x = 3; let y = 10; return (x - y) | 0; } sub();",
        "sub",
        -7,
    );
}

#[test]
fn an_int32_multiplication_folds() {
    returns(
        "function mul() { let x = 3; let y = 4; return (x * y) | 0; } mul();",
        "mul",
        12,
    );
}

#[test]
fn an_int32_division_folds_to_a_binary64() {
    returns(
        "function div() { let x = 9; let y = 2; return ((x / y) * 2) | 0; } div();",
        "div",
        9,
    );
}

#[test]
fn a_binary64_division_folds() {
    returns(
        "function div() { let x = 7.5; let y = 2.5; return (x / y) | 0; } div();",
        "div",
        3,
    );
}

#[test]
fn an_int32_remainder_folds() {
    returns(
        "function rem() { let x = 17; let y = 5; return x % y; } rem();",
        "rem",
        2,
    );
}

#[test]
fn a_binary64_remainder_folds() {
    returns(
        "function rem() { let x = 7.5; let y = 2; return (x % y) | 0; } rem();",
        "rem",
        1,
    );
}

#[test]
fn a_binary64_addition_folds() {
    returns(
        "function add() { let x = 7.5; return (x + 0.5) | 0; } add();",
        "add",
        8,
    );
}

#[test]
fn a_binary64_subtraction_folds() {
    returns(
        "function sub() { let x = 7.5; return (x - 0.5) | 0; } sub();",
        "sub",
        7,
    );
}

#[test]
fn a_binary64_multiplication_folds() {
    returns(
        "function mul() { let x = 7.5; return (x * 2) | 0; } mul();",
        "mul",
        15,
    );
}

#[test]
fn exponentiation_folds() {
    returns(
        "function pow() { let x = 2; let y = 10; return (x ** y) | 0; } pow();",
        "pow",
        1024,
    );
}

#[test]
fn bitwise_and_folds() {
    returns(
        "function and() { let x = 12; let y = 10; return (x & y) | 0; } and();",
        "and",
        8,
    );
}

#[test]
fn bitwise_or_folds() {
    returns(
        "function or() { let x = 12; let y = 3; return (x | y) | 0; } or();",
        "or",
        15,
    );
}

#[test]
fn bitwise_xor_folds() {
    returns(
        "function xor() { let x = 12; let y = 10; return (x ^ y) | 0; } xor();",
        "xor",
        6,
    );
}

#[test]
fn left_shift_folds() {
    returns(
        "function shl() { let x = 3; let y = 4; return x << y; } shl();",
        "shl",
        48,
    );
}

#[test]
fn arithmetic_right_shift_folds() {
    returns(
        "function sar() { let x = -16; let y = 2; return x >> y; } sar();",
        "sar",
        -4,
    );
}

#[test]
fn unsigned_right_shift_folds() {
    returns(
        "function shr() { let x = -1; let y = 28; return x >>> y; } shr();",
        "shr",
        15,
    );
}

#[test]
fn unary_minus_folds() {
    returns(
        "function neg() { let x = 5; return (-x) | 0; } neg();",
        "neg",
        -5,
    );
}

#[test]
fn unary_minus_of_a_binary64_folds() {
    returns(
        "function neg() { let x = 7.5; return (-x) | 0; } neg();",
        "neg",
        -7,
    );
}

#[test]
fn unary_plus_folds() {
    returns(
        "function plus() { let x = 7.5; return (+x) | 0; } plus();",
        "plus",
        7,
    );
}

#[test]
fn bitwise_not_folds() {
    returns("function not() { let x = 5; return ~x; } not();", "not", -6);
}

#[test]
fn logical_not_decides_a_branch() {
    returns(
        "function not() { let x = 0; return !x ? 1 : 2; } not();",
        "not",
        1,
    );
}

#[test]
fn prefix_increment_folds() {
    returns(
        "function inc() { let x = 4; let y = ++x; return (x * 10 + y) | 0; } inc();",
        "inc",
        55,
    );
}

#[test]
fn postfix_increment_folds() {
    returns(
        "function inc() { let x = 4; let y = x++; return (x * 10 + y) | 0; } inc();",
        "inc",
        54,
    );
}

#[test]
fn prefix_decrement_folds() {
    returns(
        "function dec() { let x = 4; let y = --x; return (x * 10 + y) | 0; } dec();",
        "dec",
        33,
    );
}

#[test]
fn postfix_decrement_folds() {
    returns(
        "function dec() { let x = 4; let y = x--; return (x * 10 + y) | 0; } dec();",
        "dec",
        34,
    );
}

#[test]
fn addition_assignment_folds() {
    returns(
        "function add() { let x = 3; x += 4; return x | 0; } add();",
        "add",
        7,
    );
}

#[test]
fn multiplication_assignment_folds() {
    returns(
        "function mul() { let x = 3; x *= 4; return x | 0; } mul();",
        "mul",
        12,
    );
}

#[test]
fn bitwise_or_assignment_folds() {
    returns(
        "function or() { let x = 1; x |= 6; return x | 0; } or();",
        "or",
        7,
    );
}

#[test]
fn bitwise_xor_assignment_folds() {
    returns(
        "function xor() { let x = 12; x ^= 10; return x | 0; } xor();",
        "xor",
        6,
    );
}

#[test]
fn less_than_decides_a_branch() {
    returns(
        "function lt() { let a = 1; let b = 2; let x; if (a < b) x = 1; else x = 2; return x | 0; } lt();",
        "lt",
        1,
    );
}

#[test]
fn less_than_of_binary64_decides_a_branch() {
    returns(
        "function lt() { let a = 1.5; let b = 2.5; let x; if (a < b) x = 1; else x = 2; return x | 0; } lt();",
        "lt",
        1,
    );
}

#[test]
fn less_equal_decides_a_branch() {
    returns(
        "function le() { let a = 2; let b = 2; let x; if (a <= b) x = 1; else x = 2; return x | 0; } le();",
        "le",
        1,
    );
}

#[test]
fn greater_than_decides_a_branch() {
    returns(
        "function gt() { let a = 1; let b = 2; let x; if (a > b) x = 1; else x = 2; return x | 0; } gt();",
        "gt",
        2,
    );
}

#[test]
fn greater_equal_decides_a_branch() {
    returns(
        "function ge() { let a = 2; let b = 2; let x; if (a >= b) x = 1; else x = 2; return x | 0; } ge();",
        "ge",
        1,
    );
}

#[test]
fn loose_equal_decides_a_branch() {
    returns(
        "function eq() { let a = 3; let b = 3; let x; if (a == b) x = 1; else x = 2; return x | 0; } eq();",
        "eq",
        1,
    );
}

#[test]
fn loose_not_equal_decides_a_branch() {
    returns(
        "function ne() { let a = 3; let b = 4; let x; if (a != b) x = 1; else x = 2; return x | 0; } ne();",
        "ne",
        1,
    );
}

#[test]
fn strict_equal_decides_a_branch() {
    returns(
        "function seq() { let a = 3; let b = 3; let x; if (a === b) x = 1; else x = 2; return x | 0; } seq();",
        "seq",
        1,
    );
}

#[test]
fn strict_not_equal_decides_a_branch() {
    returns(
        "function sne() { let a = 3; let b = 4; let x; if (a !== b) x = 1; else x = 2; return x | 0; } sne();",
        "sne",
        1,
    );
}

#[test]
fn a_ternary_with_a_decided_condition_folds() {
    returns(
        "function tern() { let c = 1; return c ? 1 : 2; } tern();",
        "tern",
        1,
    );
}
