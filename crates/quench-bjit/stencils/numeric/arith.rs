//! Number arithmetic and exact int32 rows.

use std::marker::PhantomData;
use super::*;
use crate::staged::numeric::ArithmeticOperation;

const fn arithmetic_of(kind: u8) -> NumberArithmetic {
    match kind {
        ADD | ADD_NO_OVERFLOW | EXACT_ADD => NumberArithmetic::Add,
        SUB | SUB_NO_OVERFLOW | EXACT_SUB => NumberArithmetic::Subtract,
        MUL | EXACT_MUL => NumberArithmetic::Multiply,
        _ => NumberArithmetic::Divide,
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
        mode: mode_of(K),
    });
    number_step(frame, operation, PhantomData::<numeric::kind::Arithmetic_>).is_some()
}

/// An arithmetic row: doubles where a place holds one (and for a division), int32s where the
/// row speculates them, else ints while both operand words are ints and the result is exact,
/// any other Number through doubles.
#[inline(always)]
pub(super) fn arith_row<const K: u8, const DOUBLE: bool, const SPEC: bool>(
    mut frame: Places,
) -> Out {
    let done = if DOUBLE {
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
pub(super) fn exact_arith_row<const K: u8>(mut frame: Places) -> Out {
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
    let done = number_step(&mut frame, operation, PhantomData::<numeric::kind::Arithmetic_>).is_some();
    finish(frame, done)
}
