//! Logical negation and conditional jumps share the operand's truth rule.

use super::*;
use crate::staged::stencil_rows::{step_jump_if_of, step_logical_not_of};

#[inline(always)]
pub(super) fn truth_row<const K: u8>(mut frame: Places) -> Out {
    let truth = if const { matches!(K, JUMP_TRUE_NF | JUMP_FALSE_NF | NOT_NF) } {
        TruthRule::NullishOrFalse
    } else {
        TruthRule::Coercive
    };
    let mut stage = Concrete::from_hole(0);
    if const { matches!(K, NOT | NOT_NF) } {
        let negated = step_logical_not_of::<op_kind::kind_types::LogicalNot_, _, _>(
            &mut stage, &mut frame, DEST, LEFT, truth,
        );
        finish(frame, matches!(negated, Step::Value(_)))
    } else {
        let jumped = step_jump_if_of::<op_kind::kind_types::JumpIf_, _, _>(
            &mut stage, &mut frame, LEFT, matches!(K, JUMP_TRUE | JUMP_TRUE_NF), truth,
        );
        branched(jumped, frame)
    }
}
