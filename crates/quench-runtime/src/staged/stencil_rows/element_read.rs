//! Dense and typed element read over the stencil places.

use super::super::element_rows::read_step;
use super::super::{NumericFrame, NumericStage, Step};
use crate::bytecode::{Operand, Register};
use crate::staged::op_kind::kind_types::ElementReadFields;

/// The dense element read `base[key]` into `destination` (`ElementRead`), run as its step: its word, `None` where it leaves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_element_read_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Register,
    key: Register,
    destination: Register,
) -> Option<S::Word> {
    let fields = ElementReadFields {
        base,
        key: Operand::register(key),
        destination,
    };
    match read_step(stage, frame, fields) {
        Step::Value(word) => Some(word),
        _ => None,
    }
}
