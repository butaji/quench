//! Number arithmetic and exact int32 rows.

use std::marker::PhantomData;
use crate::places_number::number_step;
use super::*;
use crate::staged::numeric::ArithmeticOperation;

const fn arithmetic_of(kind: u8) -> NumberArithmetic {
    match arithmetic_base(kind) {
        ADD | ADD_NO_OVERFLOW => NumberArithmetic::Add,
        SUB | SUB_NO_OVERFLOW => NumberArithmetic::Subtract,
        MUL => NumberArithmetic::Multiply,
        _ => NumberArithmetic::Divide,
    }
}

/// The staged arithmetic of kind `K` in `domain`; whether it produced its result.
#[inline(always)]
fn arithmetic<const K: u8, V: crate::places::StepView>(
    frame: &mut Places<V>,
    domain: Domain,
) -> bool {
    let (left, right) = (Operand::register(LEFT), Operand::register(RIGHT));
    let operation = NumberOperation::Arithmetic(ArithmeticOperation {
        destination: DEST,
        left,
        right,
        operation: arithmetic_of(K),
        domain,
        overflow: const {
            match K {
                ADD_NO_OVERFLOW | SUB_NO_OVERFLOW => Overflow::Impossible,
                _ => Overflow::Exit,
            }
        },
        zero: NegativeZero::Exit,
        mode: mode_of(K),
    });
    number_step(frame, operation, PhantomData::<numeric::kind::Arithmetic_>).is_some()
}

/// An arithmetic row: doubles where a place holds one (and for a division), int32s where the
/// row speculates them, else ints while both operand words are ints and the result is exact,
/// any other Number through doubles. Exact division and non-speculating exact ops keep float subtypes tagged.
#[inline(always)]
pub(super) fn arith_row<const K: u8, const DOUBLE: bool, const SPEC: bool>(
    mut frame: Places,
) -> Out {
    if const { K == EXACT_DIV || (is_exact(K) && !SPEC) } {
        let mut exact = frame.with_view(crate::places::TaggedNumbers);
        let done = arithmetic::<K, _>(&mut exact, Domain::Float64);
        return finish(exact, done);
    }
    let done = if DOUBLE {
        arithmetic::<K, _>(&mut frame, Domain::Float64)
    } else if SPEC {
        arithmetic::<K, _>(&mut frame, Domain::Int32)
    } else {
        let ints = frame.prove_ints();
        (ints && arithmetic::<K, _>(&mut frame, Domain::Int32))
            || arithmetic::<K, _>(&mut frame, Domain::Float64)
    };
    finish(frame, done)
}
