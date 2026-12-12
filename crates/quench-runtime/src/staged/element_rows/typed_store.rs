//! The element rows' store into a typed array whose view the frame kept: the Number converted to
//! the element's kind (`typed_elements`).

use super::super::typed_elements::{TypedView, typed_write, typed_write_int};
use super::super::{ElementFrame, NumericStage};
use crate::bytecode::{Operand, Register};

/// `base[key] = value` for a typed array whose view the frame kept: the Number `value` converted
/// to the element's kind. Any other value, key or index leaves at the frame's miss edge.
#[inline(always)]
pub(super) fn write_typed<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    view: TypedView<S::Word>,
    (value, key): (Register, Register),
) -> Option<S::Word> {
    let miss = frame.miss();
    // A value the frame holds as an int32 (its facts prove it) stores its low bytes into a
    // wrapping integer kind as they are (`typed_write_int`), with no Number made and truncated.
    if let super::super::typed_elements::ViewKind::Static(native) = view.kind
        && native.wraps_int32()
        && let Some(int) = frame
            .held_int(stage, Operand::register(value))
            .map(super::super::Int32::word)
    {
        let index = frame.index_key(stage, Operand::register(key), miss)?;
        let index = stage.uextend32(index);
        typed_write_int(stage, view, index, int, miss)?;
        return Some(int);
    }
    let number = frame
        .number_operand(stage, Operand::register(value), miss)
        .map(super::super::Float64::word)?;
    let index = frame.index_key(stage, Operand::register(key), miss)?;
    let index = stage.uextend32(index);
    typed_write(stage, view, index, number, miss)?;
    Some(number)
}
