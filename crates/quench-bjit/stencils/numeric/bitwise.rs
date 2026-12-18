//! The bitwise row: `& | ^ << >> >>>` of two operands' ToInt32, with the zero-fill shift's Number fallback.

use std::marker::PhantomData;
use crate::places_number::number_step;
use super::*;
use crate::stage::bound_stage;
use crate::staged::numeric::{ArithmeticMode, BitwiseOperation};

const fn bitwise_of(kind: u8) -> NumberBitwise {
    match kind {
        AND | EXACT_AND => NumberBitwise::And,
        OR | EXACT_OR => NumberBitwise::Or,
        XOR | EXACT_XOR => NumberBitwise::Xor,
        SHL | EXACT_SHL => NumberBitwise::ShiftLeft,
        SHR => NumberBitwise::ShiftRight,
        _ => NumberBitwise::ShiftRightUnsigned,
    }
}

/// A bitwise row: the interpreter's `NumberBitwise` of two operands' ToInt32, defining an int32
/// (`NumberOperation::Bitwise`). The one result no int32 holds is a zero-fill shift of a negative
/// dividend by a zero count, which the staged step leaves: a destination that holds no int32 takes
/// that Number here, its operands proved once more on this leave path only.
#[inline(always)]
pub(super) fn bitwise_row<const K: u8, const D: u8>(mut frame: Places) -> Out {
    let (left, right, operation) = (
        Operand::register(LEFT),
        Operand::register(RIGHT),
        bitwise_of(K),
    );
    let done = number_step(
        &mut frame,
        NumberOperation::Bitwise(BitwiseOperation {
            destination: DEST,
            left,
            right,
            operation,
            mode: super::mode_of(K),
        }),
        PhantomData::<numeric::kind::Bitwise_>,
    )
    .is_some();
    if const { holds_int(D) || is_exact(K) || !matches!(bitwise_of(K), NumberBitwise::ShiftRightUnsigned) }
        || done
    {
        return finish(frame, done);
    }
    unsigned_shift_number(frame, left, right, operation)
}

/// The zero-fill shift `bitwise_row` leaves to the Number path: its operands proved once more on this leave path only,
/// and the Number written to the destination (`Rep::Tagged`) where no int32 holds it.
#[cold]
#[inline(always)]
fn unsigned_shift_number(
    mut frame: Places,
    left: Operand,
    right: Operand,
    operation: NumberBitwise,
) -> Out {
    let mut stage = bound_stage(&frame.s, 0);
    let (Some(x), Some(y)) = (
        frame.int32_operand(&mut stage, left, ()).map(Int32::word),
        frame.int32_operand(&mut stage, right, ()).map(Int32::word),
    ) else {
        return Out::Exit(frame.s);
    };
    let (x, y) = (x as u32 as i32, y as u32 as i32);
    let bits = operation.apply(&mut I32BitwiseStage, x, y);
    let result = if operation.keeps_int32(bits) {
        (u64::from(bits as u32), Rep::Int32)
    } else {
        // A Number past `i32::MAX` is no int word, so its bits are its tagged word.
        (
            number_bitwise_f64_result(operation, x, y).to_bits(),
            Rep::Tagged,
        )
    };
    frame.write(&mut stage, DEST, result.0, result.1);
    finish(frame, true)
}
