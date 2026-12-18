//! Bind the inline cache store to the value in a register.

use super::super::{NumericFrame, NumericStage, Step, property};
use crate::bytecode::{Atom, Register};
use crate::staged::op_kind::kind_types::SetFieldFields;

/// `SetField` of `value` into `base` (`this` for `None`) through the site's store plan, run as its property step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_field_set_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    value: Register,
    base: Option<Register>,
) -> Step<S::Word, F::Control> {
    property::set_step(
        stage,
        frame,
        SetFieldFields {
            value,
            base,
            atom: Atom::from_raw(0),
            site: 0,
            strict: false,
        },
        frame.miss(),
    )
    .map_or(Step::Unresolved, Step::Value)
}
