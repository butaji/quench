//! Comparison jumps over the operand domain proved by the row or its frame.

use super::*;
use crate::staged::compare::{self, Comparison};

const fn relation_of(kind: u8) -> NumberRelation {
    match kind {
        LT => NumberRelation::LessThan,
        LE => NumberRelation::LessEqual,
        GT => NumberRelation::GreaterThan,
        GE => NumberRelation::GreaterEqual,
        EQ => NumberRelation::Equal,
        _ => NumberRelation::NotEqual,
    }
}

/// Dynamic domains and value tests use the interpreter's decoded fields directly.
#[inline(always)]
fn compare_jump(mut frame: Places, comparison: Comparison) -> Out {
    let jump = comparison.when_false(Operand::register(LEFT), Operand::register(RIGHT));
    branched(jump.step(&mut Concrete::from_hole(0), &mut frame), frame)
}

/// A comparison row, which branches to the taken successor where the relation fails: the
/// interpreter's `CompareJump` of a Number relation, over the domain the row's places prove.
#[inline(always)]
pub(super) fn compare_row<const K: u8, const DOUBLE: bool, const SPEC: bool>(
    mut frame: Places,
) -> Out {
    let relation = relation_of(K);
    if const { DOUBLE || SPEC } {
        let domain = if DOUBLE { Domain::Float64 } else { Domain::Int32 };
        let operands = [Operand::register(LEFT), Operand::register(RIGHT)];
        let step = compare::step_compare_relation_of(
            &mut Concrete::from_hole(0), &mut frame, operands, relation, domain, true,
        );
        return branched(step, frame);
    }
    let domain = if frame.prove_ints() { Domain::Int32 } else { Domain::Float64 };
    compare_jump(frame, Comparison::Relation { relation, domain })
}

/// `if (a & b)`: the staged bitwise test of the two operands' ToInt32 (`Comparison::Bitwise`).
#[inline(always)]
pub(super) fn bit_test_row(frame: Places) -> Out {
    compare_jump(frame, Comparison::Bitwise(NumberBitwise::And))
}

/// The interpreter's constant-bound equality, with one live operand.
#[inline(always)]
pub(super) fn nullish_row<const STRICT: bool, const NULL: bool, const NEGATED: bool>(frame: Places) -> Out {
    compare_jump(
        frame,
        Comparison::Nullish {
            expected: if NULL { crate::ValueType::Null } else { crate::ValueType::Undefined },
            strict: STRICT,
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
