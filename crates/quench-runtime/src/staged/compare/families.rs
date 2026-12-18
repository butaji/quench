//! Family-specific staged comparison jump entry points so fixed-operator rows compile only their
//! own comparison family rather than matching all `Comparison` variants.

use super::*;

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn finish_branch<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    holds: S::Cond,
    negate: bool,
) -> Step<S::Word, F::Control> {
    let taken = if negate { stage.not(holds) } else { holds };
    Step::Control(frame.branch(stage, taken))
}

#[cfg(stencil_build)]
#[inline]
fn vm_general_decision<S: NumericStage, F: ArithFrame<S>>(
    _stage: &mut S,
    _frame: &mut F,
    _operands: [Operand; 2],
    _operator: u32,
) -> Option<S::Cond> {
    None
}

/// The VM's decision where the staged instance gave none. In line, as `vm_word` is: only the frame's
/// decision over the operands' values runs out of line (`ArithFrame::general_decision`). A call that
/// took the frame made every comparison row build its whole frame on the stack at entry, hit or not.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn vm_general_decision<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    operator: u32,
) -> Option<S::Cond> {
    if !frame.general_operators() {
        return None;
    }
    vm_decision(stage, frame, GeneralBinary { operator, left, right })
}

/// The row's answer, or the VM's (`vm_general_decision`), observed and branched on: in line in
/// every comparison row, as `finish_observed` is.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn resolve_observed<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    answer: Option<S::Cond>,
    operator: u32,
    negate: bool,
) -> Step<S::Word, F::Control> {
    let answer = match answer {
        Some(holds) => Some(holds),
        None => vm_general_decision(stage, frame, operands, operator),
    };
    finish_observed(stage, frame, operands, answer, negate)
}

/// Nullish and boolean tests have no general operator. Keep their decision in the row
/// so a settled frame can discard observation and branch on the condition directly.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn finish_observed<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    answer: Option<S::Cond>,
    negate: bool,
) -> Step<S::Word, F::Control> {
    let Some(holds) = answer else {
        return Step::Unresolved;
    };
    frame.observe_operands(stage, operands, OperandObservation::GeneralComparison);
    finish_branch(stage, frame, holds, negate)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_compare_nullish_of<
    const STRICT: bool,
    const NEGATED: bool,
    S: NumericStage,
    F: ArithFrame<S>,
>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    expected: ValueType,
    negate: bool,
) -> Step<S::Word, F::Control> {
    let answer = nullish::nullish_outcome_instance::<S, F, STRICT, NEGATED>(
        stage, frame, left, expected, negate,
    );
    finish_observed(stage, frame, [left, right], answer, negate)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_compare_boolean_of<const NEGATED: bool, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    expected: bool,
    negate: bool,
) -> Step<S::Word, F::Control> {
    let answer = identity::<S, F, NEGATED>(stage, frame, left, Value::boolean(expected));
    finish_observed(stage, frame, [left, right], answer, negate)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_compare_relation_of<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    relation: NumberRelation,
    domain: Domain,
    negate: bool,
) -> Step<S::Word, F::Control> {
    match super::super::numeric::relation_holds(stage, frame, left, right, relation, domain) {
        Some(holds) => finish_branch(stage, frame, holds, negate),
        None => resolve_observed(stage, frame, [left, right], None, relation.code(), negate),
    }
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_compare_equality_of<
    const STRICT: bool,
    const NEGATED: bool,
    S: NumericStage,
    F: ArithFrame<S>,
>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    negate: bool,
) -> Step<S::Word, F::Control> {
    let answer =
        match nullish::refine_equality_instance::<S, F, STRICT, NEGATED>(stage, frame, operands, negate) {
            Some(holds) => Some(holds),
            None => equality::equality_instance::<S, F, STRICT, NEGATED>(stage, frame, operands),
        };
    let operator = equality_binary_operator(STRICT, NEGATED);
    resolve_observed(stage, frame, operands, answer, operator, negate)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_compare_value_equality_of<const NEGATED: bool, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    negate: bool,
) -> Step<S::Word, F::Control> {
    let answer =
        match nullish::refine_equality_instance::<S, F, true, NEGATED>(stage, frame, operands, negate) {
            Some(holds) => Some(holds),
            None => equality::value_equality_instance::<S, F, NEGATED>(stage, frame, operands),
        };
    let operator = super::value_equality_operator(NEGATED);
    resolve_observed(stage, frame, operands, answer, operator, negate)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_compare_bitwise_of<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    operation: NumberBitwise,
    negate: bool,
) -> Step<S::Word, F::Control> {
    let answer = bitwise(stage, frame, operands, operation);
    resolve_observed(stage, frame, operands, answer, operation.code(), negate)
}
