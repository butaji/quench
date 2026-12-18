//! The equality of two operands (`==`, `===`, negated for `!=`, `!==`): a pair the frame's static facts
//! decide, else the words, else the VM's (`NumericFrame::general_decision`).

use super::*;
use crate::staged::generic;

/// The equality of `[left, right]` for the flags of its row: the instance `STRICT` and `NEGATED` name.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::staged) fn equality<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    (strict, negated): (bool, bool),
) -> Option<S::Cond> {
    match (strict, negated) {
        (false, false) => equality_instance::<S, F, false, false>(stage, frame, operands),
        (false, true) => equality_instance::<S, F, false, true>(stage, frame, operands),
        (true, false) => equality_instance::<S, F, true, false>(stage, frame, operands),
        (true, true) => equality_instance::<S, F, true, true>(stage, frame, operands),
    }
}

/// Whether the pair is equal (unequal for `NEGATED`): the words decide it where they can
/// (`generic::decide`), the VM's (`NumericFrame::general_decision`) otherwise; an operand that is no register
/// leaves a pair the words do not decide at the frame's miss edge.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn equality_instance<S: NumericStage, F: ArithFrame<S>, const STRICT: bool, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
) -> Option<S::Cond> {
    #[cfg(not(stencil_build))]
    if let Some(fact) = frame.static_operands(stage, [left, right]) {
        return statically_equal::<S, F, STRICT, NEGATED>(stage, frame, [left, right], fact);
    }
    let words = [
        frame.operand_word(stage, left)?,
        frame.operand_word(stage, right)?,
    ];
    let pair = generic::decide::<S, STRICT>(stage, words);
    let operator = equality_binary_operator(STRICT, NEGATED);
    resolve_equality::<S, F, NEGATED>(stage, frame, [left, right], operator, pair)
}

/// Whether the pair is value-equal (unequal for `negated`): inline Numbers, identical words and
/// non-matching primitive/single-heap pairs settle in registers; two heap cells or a legacy slot
/// paired with an inline Number defer to the VM.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::staged) fn value_equality<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    negated: bool,
) -> Option<S::Cond> {
    if negated {
        value_equality_instance::<S, F, true>(stage, frame, operands)
    } else {
        value_equality_instance::<S, F, false>(stage, frame, operands)
    }
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn value_equality_instance<S: NumericStage, F: ArithFrame<S>, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
) -> Option<S::Cond> {
    #[cfg(not(stencil_build))]
    if let Some(fact) = primitive_pair(stage, frame, [left, right]) {
        return statically_equal::<S, F, true, NEGATED>(stage, frame, [left, right], fact);
    }
    let words = [
        frame.operand_word(stage, left)?,
        frame.operand_word(stage, right)?,
    ];
    let pair = generic::decide_value_equal(stage, words);
    let operator = super::value_equality_operator(NEGATED);
    resolve_equality::<S, F, NEGATED>(stage, frame, [left, right], operator, pair)
}

/// Normalize a proven Boolean to the stage's predicate representation.
/// An abstract register can hold a tagged literal or a computed condition.
#[cfg(not(stencil_build))]
pub(super) fn boolean_word<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operand: Operand,
) -> Option<S::Word> {
    let condition = match operand.register_index() {
        Some(register) => {
            // ToBoolean of a heap value reads its cell (`Vm::truthy`, no guest code).
            stage.heap_read();
            frame.truthiness(stage, register)?
        }
        None => {
            let value = frame.constant_operand(operand)?.as_bool()?;
            let word = stage.constant(u64::from(value));
            stage.eq_imm(word, 1u64)
        }
    };
    Some(stage.cond_word(condition))
}

/// Distinct objects may compare equal through a language hook.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn primitive_pair<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
) -> Option<PairFact> {
    frame
        .static_operands(stage, operands)
        .filter(|fact| !matches!(fact, PairFact::Identity))
}

/// A stored comparison consumes the same proof as a fused branch. Once
/// the pair is unboxed, a failed proof must never retry on tagged words. In line: out of line, its
/// `&mut` frame made every row that reaches it build the whole frame on the stack at entry.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::staged) fn stored_equality<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: crate::bytecode::Register,
    operands: [Operand; 2],
    comparison: Comparison,
) -> Option<Step<S::Word, F::Control>> {
    let (fact, flags) = match comparison {
        Comparison::ValueEquality { negated } => {
            (primitive_pair(stage, frame, operands)?, (true, negated))
        }
        Comparison::Equality { strict, negated } => {
            (frame.static_operands(stage, operands)?, (strict, negated))
        }
        _ => return None,
    };
    let Some(condition) = statically_equal_flags(stage, frame, operands, fact, flags) else {
        return Some(Step::Unresolved);
    };
    let (word, ty) = frame.boolean(stage, condition);
    frame.write(stage, destination, word, ty);
    Some(Step::Value(word))
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn resolve_equality<S: NumericStage, F: ArithFrame<S>, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    operator: u32,
    (decided, equal): (S::Cond, S::Cond),
) -> Option<S::Cond> {
    let holds = if NEGATED { stage.not(equal) } else { equal };
    let truth = stage.constant(Value::TRUE.to_bits());
    let falsity = stage.constant(Value::FALSE.to_bits());
    let decision = stage.select(holds, truth, falsity);
    let value = equality_word(stage, frame, [left, right], operator, decided, decision)?;
    Some(stage.eq_imm(value, Value::TRUE.to_bits()))
}

/// The word of an equality the words left `decided` (`decision` is their boolean): the VM's call where the
/// words leave it, the frame's miss edge where no call carries the pair (an operand that is no register).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn equality_word<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    operator: u32,
    decided: S::Cond,
    decision: S::Word,
) -> Option<S::Word> {
    let both_registers = left.register_index().is_some() && right.register_index().is_some();
    // A constant operand the words do not decide is the VM's where the frame takes the general operators.
    let call = (both_registers || frame.general_operators()).then_some(GeneralBinary {
        operator,
        left,
        right,
    });
    match call {
        Some(call) => stage.choose_leaving(
            decided,
            |_| Some(decision),
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| vm_word(stage, frame, call),
        ),
        None => {
            let miss = frame.miss();
            stage.guard(decided, miss)?;
            Some(decision)
        }
    }
}
