//! `instanceof` of two operands: the frame's own proof of the constructor's chain, else the value's words walk a
//! Stable prototype, else the VM decides the pairs the words leave.

use super::*;
use crate::staged::object::instance_decision;

/// Whether `value instanceof constructor` holds. Subsumes the hand `instanceof` relations of the lane
/// (`lane_instanceof_value`, `lane_instanceof_value_walk`, and the jump forms `lane_instanceof_jump_true`,
/// `lane_jump_instanceof_false`, which are this comparison under a `JumpTrue` or `JumpFalse`). The frame's own proof of the constructor's chain
/// (`Frame::instance_of`: a published watch, or an ordinary walk that runs no guest code) decides it
/// first where it holds. Else, where the frame holds the constructor's `prototype` as a Stable fact
/// (`NumericFrame::stable_prototype`) the value's own words decide it by a walk of its prototype links
/// (`object::instance_decision`), and the VM the pairs they leave; with no such fact, or no object record table
/// to walk in, it is the VM's decision.
#[inline(always)]
pub(super) fn instanceof<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
) -> Option<S::Cond> {
    let [value, constructor] = operands;
    let left = frame.operand_word(stage, value);
    // The chain walk reads the prototype links in the object records (guest code is the VM's fallback, below).
    stage.heap_read();
    if let (Some(left), Some(right)) = (left, frame.operand_word(stage, constructor))
        && let Some(holds) = frame.instance_of(stage, left, right)
    {
        return Some(holds);
    }
    let target = constructor
        .register_index()
        .and_then(|register| frame.stable_prototype(stage, register));
    let Some(target) = target else {
        return decided_by_vm(stage, frame, operands, INSTANCEOF_OPERATOR);
    };
    // The object record table is the heap's; the walk below reads it.
    stage.heap_read();
    let Some(records) = frame.object_records(stage) else {
        return decided_by_vm(stage, frame, operands, INSTANCEOF_OPERATOR);
    };
    let call = register_decision(operands, INSTANCEOF_OPERATOR)?;
    stable_instanceof(stage, frame, call, left?, target, records)
}

/// `instanceof` by a Stable prototype: the value's `words` walk its prototype links (`object::instance_decision`),
/// and the VM decides the pairs they leave, by `call`.
#[inline(always)]
fn stable_instanceof<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    call: GeneralBinary,
    value: S::Word,
    target: S::Word,
    records: S::Word,
) -> Option<S::Cond> {
    let (decided, holds) = instance_decision(stage, records, value, target);
    let decision = stage.choose_leaving(
        decided,
        #[inline(always)] |stage| {
            let [yes, no] = [Value::TRUE, Value::FALSE].map(|each| stage.constant(each.to_bits()));
            Some(stage.select(holds, yes, no))
        },
        #[inline(always)]
        |stage| vm_word(stage, frame, call),
    )?;
    Some(stage.eq_imm(decision, Value::TRUE.to_bits()))
}
