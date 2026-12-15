//! The guards that prove a place's representation, and the unboxing rows that take the proof from the caller.

use super::*;
use crate::stage::bound_stage;

/// Branches to the taken successor unless the first operand is what the destination holds: a
/// pinned int32 register takes the int word, a pinned double a Number, an int slot is tested
/// for an int word, any other destination for a Number.
#[inline(always)]
pub(super) fn guard_row<const D: u8>(mut frame: Places) -> Out {
    let (mut stage, operand) = (bound_stage(&frame.s, 0), Operand::register(LEFT));
    let proved = match D {
        PIN..=LAST_INT_PIN => frame
            .int_operand(&mut stage, operand, ())
            .map(|word| (word.word(), Representation::Int32)),
        MEMINT => frame
            .int_operand(&mut stage, operand, ())
            .map(|_| (0, Representation::Tagged)),
        PINF.. => frame
            .number_operand(&mut stage, operand, ())
            .map(|bits| (bits.word(), Representation::Float64)),
        _ => frame
            .prove_number(&mut stage, LEFT, ())
            .map(|number| (number.word(&mut stage), Representation::Float64)),
    };
    let Some((value, rep)) = proved else {
        return Out::Taken(frame.s);
    };
    if D != MEMINT && D != MEM {
        frame.write(&mut stage, DEST, value, rep);
    }
    Out::Next(frame.s)
}

/// `guard_row` with its tag test left out (`UNBOX`): a pinned double takes the frame slot's word as a binary64 (an int
/// word widened). Only where the caller's argument proof (`CallRecord::proven_args`) holds the slot a Number, which is
/// what makes the test redundant.
#[inline(always)]
pub(super) fn unbox_row(mut frame: Places) -> Out {
    let word = read_place::<MEM, { LEFT as u8 }>(&frame.s);
    let value = if is_int_bits(word) { widen(word) } else { word };
    frame.write(
        &mut bound_stage(&frame.s, 0),
        DEST,
        value,
        Representation::Float64,
    );
    Out::Next(frame.s)
}

/// `guard_row` with its tag test left out (`UNBOX_INT`): a pinned int32 takes the frame slot's low word. Only where the
/// caller's argument proof holds the slot an int32 (`CallRecord::proven_args`'s int32 bits).
#[inline(always)]
pub(super) fn unbox_int_row(mut frame: Places) -> Out {
    let word = read_place::<MEM, { LEFT as u8 }>(&frame.s);
    frame.write(
        &mut bound_stage(&frame.s, 0),
        DEST,
        word as u32 as u64,
        Representation::Int32,
    );
    Out::Next(frame.s)
}
