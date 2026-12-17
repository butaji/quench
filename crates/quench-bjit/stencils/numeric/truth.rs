//! Logical negation and conditional jumps share the operand's truth rule.

use super::*;
use crate::staged::{jump_if, logical_not};

#[inline(always)]
pub(super) fn truth_row<const K: u8>(mut frame: Places) -> Out {
    let truth = if const { matches!(K, JUMP_TRUE_NF | JUMP_FALSE_NF | NOT_NF) } {
        TruthRule::NullishOrFalse
    } else {
        TruthRule::Coercive
    };
    let mut stage = Concrete::from_hole(0);
    if const { matches!(K, NOT | NOT_NF) } {
        let negated = logical_not(&mut stage, &mut frame, DEST, LEFT, truth);
        finish(frame, matches!(negated, Step::Value(_)))
    } else {
        let taken = matches!(K, JUMP_TRUE | JUMP_TRUE_NF);
        let jumped = jump_if(&mut stage, &mut frame, LEFT, taken, truth);
        branched(jumped, frame)
    }
}
