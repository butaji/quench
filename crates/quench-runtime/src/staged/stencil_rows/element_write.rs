//! Dense and typed element write over the stencil places.

use super::super::element_rows::write_step;
use super::super::{NumericFrame, NumericStage, Step};
use crate::bytecode::Register;
use crate::staged::op_kind::kind_types::ElementWriteFields;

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
