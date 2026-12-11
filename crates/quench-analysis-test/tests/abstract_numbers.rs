//! Every JavaScript Number operator folds through its staged row on constant operands.

mod common;

use common::returns;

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
