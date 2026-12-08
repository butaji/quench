//! The equality of two operands (`==`, `===`, negated for `!=`, `!==`): a pair the frame's static facts
//! decide, else the words, else the VM's `CallOut::Decide` or `CallOut::Equality`.

use super::*;
use crate::staged::generic;

/// Whether the pair is equal (unequal for `negated`): the words decide it where they can
/// (`generic::decide`), the VM's `CallOut::Decide` otherwise; an operand that is no register
/// leaves a pair the words do not decide at the frame's miss edge.
#[inline(always)]
pub(in crate::staged) fn equality<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    (strict, negated): (bool, bool),
) -> Option<S::Cond> {
    #[cfg(not(stencil_build))]
    if let Some(fact) = frame.static_operands(stage, [left, right]) {
        return statically_equal(stage, frame, [left, right], fact, (strict, negated));
    }
    let words = [
        frame.operand_word(stage, left)?,
        frame.operand_word(stage, right)?,
    ];
    let (decided, equal) = generic::decide(stage, words, strict);
    let holds = if negated { stage.not(equal) } else { equal };
    let (decision, _) = frame.boolean(stage, holds);
    let value = equality_word(
        stage,
        frame,
        [left, right],
        (strict, negated),
        decided,
        decision,
    )?;
    Some(stage.eq_imm(value, Value::TRUE.to_bits()))
}

/// The word of an equality the words left `decided` (`decision` is their boolean): the VM's call where the
/// words leave it, the frame's miss edge where no call carries the pair (an operand that is no register).
#[inline(always)]
fn equality_word<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    (strict, negated): (bool, bool),
    decided: S::Cond,
    decision: S::Word,
) -> Option<S::Word> {
    let call = match [left.register_index(), right.register_index()] {
        [Some(left), Some(right)] => Some(CallOut::Decide {
            left,
            right,
            operator: equality_binary_operator(strict, negated),
        }),
        // A constant operand the words do not decide: the VM's equality, which takes constants (`CallOut::Equality`).
        _ if frame.general_operators() => Some(CallOut::Equality {
            left,
            right,
            strict,
            negated,
        }),
        _ => None,
    };
    match call {
        Some(call) => stage.choose_leaving(
            decided,
            #[inline(always)] |_| Some(decision),
            #[inline(always)] |stage| vm_word(stage, frame, call),
        ),
        None => {
            let miss = frame.miss();
            stage.guard(decided, miss)?;
            Some(decision)
        }
    }
}
