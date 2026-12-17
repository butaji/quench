//! Dense and typed element access over the stencil places.

use crate::staged::op_kind::kind_types::{ElementReadFields, ElementWriteFields};
use super::super::element_rows::{read_step, write_step};
use super::super::{NumericFrame, NumericStage, Step};
use crate::bytecode::{Operand, Register};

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

/// The dense element write `base[key] = value` (`ElementWrite`, not strict), run as its step: `None` where it leaves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_element_write_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    value: Register,
    base: Register,
    key: Register,
) -> Option<()> {
    let fields = ElementWriteFields {
        value,
        base,
        key,
        strict: false,
    };
    match write_step(stage, frame, fields) {
        Step::Value(_) => Some(()),
        _ => None,
    }
}
