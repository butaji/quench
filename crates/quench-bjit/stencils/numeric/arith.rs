//! The Number arithmetic and relation rows: `+ - * /` and their exact int32 forms, the relations
//! (`< <= > >= == !=`) and the jumps that test a relation, nullishness or a boolean identity.

use super::*;
use crate::staged::numeric::ArithmeticOperation;

const fn arithmetic_of(kind: u8) -> NumberArithmetic {
    match kind {
        ADD | ADD_NO_OVERFLOW => NumberArithmetic::Add,
        SUB | SUB_NO_OVERFLOW => NumberArithmetic::Subtract,
        MUL => NumberArithmetic::Multiply,
        _ => NumberArithmetic::Divide,
    }
}

pub(crate) const fn relation_of(kind: u8) -> NumberRelation {
    match kind {
        LT => NumberRelation::LessThan,
        LE => NumberRelation::LessEqual,
        GT => NumberRelation::GreaterThan,
        GE => NumberRelation::GreaterEqual,
        EQ => NumberRelation::Equal,
        _ => NumberRelation::NotEqual,
    }
}

/// The staged arithmetic of kind `K` in `domain`; whether it produced its result.
#[inline(always)]
fn arithmetic<const K: u8>(frame: &mut Places, domain: Domain) -> bool {
    let (left, right) = (Operand::register(LEFT), Operand::register(RIGHT));
    let operation = NumberOperation::Arithmetic(ArithmeticOperation {
        destination: DEST,
        left,
        right,
        operation: arithmetic_of(K),
        domain,
        overflow: Overflow::Exit,
        zero: NegativeZero::Exit,
        mode: ArithmeticMode::Canonical,
    });
    number_step(frame, operation, Kind::<{ numeric::kind::ARITHMETIC }>).is_some()
}

/// An arithmetic row: doubles where a place holds one (and for a division), int32s where the
/// row speculates them, else ints while both operand words are ints and the result is exact,
/// any other Number through doubles.
#[inline(always)]
fn arith_row<const K: u8, const D: u8, const A: u8, const B: u8, const SPEC: bool>(
    mut frame: Places,
) -> Out {
    let done = if const { K == DIV || is_double_row::<K, D, A, B>() } {
        arithmetic::<K>(&mut frame, Domain::Float64)
    } else if SPEC {
        arithmetic::<K>(&mut frame, Domain::Int32)
    } else {
        let ints = frame.prove_ints();
        (ints && arithmetic::<K>(&mut frame, Domain::Int32))
            || arithmetic::<K>(&mut frame, Domain::Float64)
    };
    finish(frame, done)
}

/// An int32 `+` or `-` the planner proved exact (`Overflow::Impossible`): the staged int32 step with no overflow
/// test, over int32 operands only (any other leaves through exit 0 before any write).
#[inline(always)]
fn exact_arith_row<const K: u8>(mut frame: Places) -> Out {
    let (left, right) = (Operand::register(LEFT), Operand::register(RIGHT));
    let operation = NumberOperation::Arithmetic(ArithmeticOperation {
        destination: DEST,
        left,
        right,
        operation: arithmetic_of(K),
        domain: Domain::Int32,
        overflow: Overflow::Impossible,
        zero: NegativeZero::Exit,
        mode: ArithmeticMode::Canonical,
    });
    let done = number_step(&mut frame, operation, Kind::<{ numeric::kind::ARITHMETIC }>).is_some();
    finish(frame, done)
}

/// A comparison row, which branches to the taken successor where the relation fails: the
/// interpreter's `CompareJump` of a Number relation, over the domain the row's places prove.
#[inline(always)]
fn compare_row<const K: u8, const D: u8, const A: u8, const B: u8, const SPEC: bool>(
    mut frame: Places,
) -> Out {
    let domain = if const { is_double_row::<K, D, A, B>() } {
        Domain::Float64
    } else if SPEC {
        Domain::Int32
    } else if frame.prove_ints() {
        Domain::Int32
    } else {
        Domain::Float64
    };
    compare_jump(
        frame,
        Comparison::Relation {
            relation: relation_of(K),
            domain,
        },
    )
}

/// `if (a & b)`: the staged bitwise test of the two operands' ToInt32 (`Comparison::Bitwise`).
#[inline(always)]
pub(super) fn bit_test_row(frame: Places) -> Out {
    compare_jump(frame, Comparison::Bitwise(NumberBitwise::And))
}

/// `a == null` or `a == undefined` (`NEGATED`: `!=`), loosely: the tested operand's tag decides it, and the row reads
/// no second operand.
#[inline(always)]
pub(super) fn nullish_row<const NEGATED: bool>(frame: Places) -> Out {
    compare_jump(
        frame,
        Comparison::Nullish {
            expected: crate::ValueType::Null,
            strict: false,
            negated: NEGATED,
        },
    )
}

/// `a === true` (`EXPECTED`) or `a === false`: the identity of the tested word.
#[inline(always)]
pub(super) fn boolean_row<const EXPECTED: bool>(frame: Places) -> Out {
    compare_jump(
        frame,
        Comparison::Boolean {
            expected: EXPECTED,
            negated: false,
        },
    )
}

/// The value rows of the Number arithmetic, bitwise and relation kinds; the Math rows of `math::math_run`
/// take the rest.
#[inline(always)]
pub(super) fn value_run<const K: u8, const D: u8, const A: u8, const B: u8, const SPEC: bool>(
    frame: Places,
) -> Out {
    match K {
        ADD..=DIV => arith_row::<K, D, A, B, SPEC>(frame),
        ADD_NO_OVERFLOW | SUB_NO_OVERFLOW => exact_arith_row::<K>(frame),
        AND..=USHR => bitwise::bitwise_row::<K, D, A>(frame),
        LT..=NE => compare_row::<K, D, A, B, SPEC>(frame),
        _ => math::math_run::<K, D, A, B, SPEC>(frame),
    }
}
