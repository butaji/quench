//! The relation rows: `<`, `<=`, `>`, `>=`, `==`, `!=`, `===` and `!==` of two Numbers, as a predicate word or as a
//! Boolean the row defines.

use super::*;

/// A relation of two operands in `domain`; its predicate word.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn relation<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: RelationOperation,
) -> Step<S::Word, F::Control> {
    let RelationOperation {
        left,
        right,
        relation,
        domain,
    } = op;
    let Some(holds) = relation_holds(stage, frame, left, right, relation, domain) else {
        return Step::Unresolved;
    };
    Step::Value(stage.cond_word(holds))
}

/// A relation of two operands in `domain`, defining its Boolean in `destination`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn relation_value<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: RelationValueOperation,
) -> Step<S::Word, F::Control> {
    let RelationValueOperation {
        destination,
        left,
        right,
        relation,
        domain,
        ..
    } = op;
    // An equality of two direct objects or `null`s by their types is their words' identity.
    #[cfg(not(stencil_build))]
    if relation.is_equality() && frame.identity_typed(stage, [left, right]) {
        return identical_value(stage, frame, destination, [left, right], relation);
    }
    let holds = match relation_holds(stage, frame, left, right, relation, domain) {
        Some(holds) => holds,
        #[cfg(not(stencil_build))]
        None if relation.is_equality() => match operand_equality(stage, frame, op) {
            Some(holds) => holds,
            None => return Step::Unresolved,
        },
        None => return Step::Unresolved,
    };
    let (value, fact) = frame.boolean(stage, holds);
    frame.write(stage, destination, value, fact);
    Step::Value(value)
}

/// An equality `op` of a pair that is not two Numbers: the equality of any two operands, which the words decide
/// for the common pairs (a singleton such as `undefined`, two objects) and the VM for the rest. It is the row the
/// fused `JumpBinaryFalse` runs, so a `Binary` that keeps its Boolean stays in the row as well.
#[cfg(not(stencil_build))]
#[cold]
#[inline(never)]
fn operand_equality<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    op: RelationValueOperation,
) -> Option<S::Cond> {
    let negated = op.relation == NumberRelation::NotEqual;
    crate::staged::compare::equality(stage, frame, [op.left, op.right], (op.strict, negated))
}

/// The Boolean of an equality (`NotEqual` for `!=`, `!==`) of two operands the frame types as direct objects or
/// `null` (`NumericFrame::identity_typed`): their words compare exactly, so no word needs a Number or the VM.
#[cfg(not(stencil_build))]
fn identical_value<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    [left, right]: [Operand; 2],
    relation: NumberRelation,
) -> Step<S::Word, F::Control> {
    let (Some(left_word), Some(right_word)) = (
        frame.operand_word(stage, left),
        frame.operand_word(stage, right),
    ) else {
        return Step::Unresolved;
    };
    let same = stage.eq(left_word, right_word);
    let holds = if relation == NumberRelation::NotEqual {
        stage.not(same)
    } else {
        same
    };
    let (value, fact) = frame.boolean(stage, holds);
    frame.write(stage, destination, value, fact);
    Step::Value(value)
}

/// Whether `relation` holds of two operands in `domain`; `None` where the frame proves neither.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::staged) fn relation_holds<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    left: Operand,
    right: Operand,
    relation: NumberRelation,
    domain: Domain,
) -> Option<S::Cond> {
    // The operands' Static facts narrow the decoded domain (rule 1): two int32s compare in int32.
    #[cfg(not(stencil_build))]
    let domain = match frame.static_operands(stage, [left, right]) {
        Some(super::super::compare::PairFact::Number(fact)) => fact,
        _ => domain,
    };
    match domain {
        Domain::Int32 => {
            let (left, right) = operands(stage, frame, left, right, domain)?;
            Some(stage.relation(relation, domain, left, right))
        }
        Domain::Float64 => relation_number(stage, frame, (left, right), relation),
    }
}

/// `relation` of two Number operands: where both are int32 at run time it is one int32 compare, and every
/// other pair takes the binary64 compare (`relation_float`). A choice yields a predicate word, so the two
/// arms each keep their own compare, and the word is read back as the condition.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn relation_number<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (left, right): (Operand, Operand),
    relation: NumberRelation,
) -> Option<S::Cond> {
    // A pair match rather than `Option::zip`, whose instance stays out of line across crates.
    let (Some((left_int, left_test)), Some((right_int, right_test))) =
        (fast_int(stage, frame, left), fast_int(stage, frame, right))
    else {
        return relation_float(stage, frame, (left, right), relation);
    };
    let Some(tests) = both_tests(stage, [left_test, right_test]) else {
        return Some(stage.relation(relation, Domain::Int32, left_int, right_int));
    };
    let word = stage.choose_leaving(
        tests,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let holds = stage.relation(relation, Domain::Int32, left_int, right_int);
            Some(stage.cond_word(holds))
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let holds = relation_float(stage, frame, (left, right), relation)?;
            Some(stage.cond_word(holds))
        },
    )?;
    Some(stage.ne_imm(word, 0u64))
}

/// `relation` of two Number operands as binary64 (`float_word`); `None` where an operand is no Number.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn relation_float<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (left, right): (Operand, Operand),
    relation: NumberRelation,
) -> Option<S::Cond> {
    let (a, b) = operands(stage, frame, left, right, Domain::Float64)?;
    frame.observe_operands(stage, [left, right], OperandObservation::Widened);
    Some(stage.relation(relation, Domain::Float64, a, b))
}
