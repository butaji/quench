//! The relation rows: `<`, `<=`, `>`, `>=`, `==`, `!=`, `===` and `!==` of two Numbers, as a predicate word or as a
//! Boolean the row defines.

use super::*;
#[cfg(not(stencil_build))]
use crate::value::ValueLayout;

/// A relation of two operands in `domain`; its predicate word.
#[inline(always)]
pub(super) fn relation<S: NumericStage, F: NumericFrame<S>>(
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
#[inline(always)]
pub(super) fn relation_value<S: NumericStage, F: NumericFrame<S>>(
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
        strict,
    } = op;
    // An equality of two direct objects or `null`s by their types is their words' identity.
    #[cfg(not(stencil_build))]
    if relation.is_equality() && frame.identity_typed(stage, [left, right]) {
        return identical_value(stage, frame, destination, [left, right], relation);
    }
    #[cfg(not(stencil_build))]
    let holds = if relation.is_equality() && !numbers_proved(stage, frame, [left, right]) {
        identity_or_number(stage, frame, [left, right], relation, domain, strict)
    } else {
        relation_holds(stage, frame, left, right, relation, domain)
    };
    #[cfg(stencil_build)]
    let holds = relation_holds(stage, frame, left, right, relation, domain);
    let Some(holds) = holds else {
        return Step::Unresolved;
    };
    let (value, fact) = frame.boolean(stage, holds);
    frame.write(stage, destination, value, fact);
    Step::Value(value)
}

/// Whether the operands' Static facts prove both Numbers: their equality is the Number compare alone.
#[cfg(not(stencil_build))]
#[inline(always)]
fn numbers_proved<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
) -> bool {
    matches!(frame.static_operands(stage, operands), Some(super::super::compare::PairFact::Number(_)))
}

/// An equality whose operands' words decide it (`words_decide`): their identity; else the Number
/// compare (`relation_holds`).
#[cfg(not(stencil_build))]
#[inline(always)]
fn identity_or_number<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    relation: NumberRelation,
    domain: Domain,
    strict: bool,
) -> Option<S::Cond> {
    let (Some(left_word), Some(right_word)) =
        (frame.operand_word(stage, left), frame.operand_word(stage, right))
    else {
        return relation_holds(stage, frame, left, right, relation, domain);
    };
    let decided = words_decide(stage, [left_word, right_word], strict);
    let word = stage.choose_leaving(
        decided,
        #[inline(always)]
        |stage| Some(word_identity(stage, [left_word, right_word], relation)),
        |stage| number_relation_word(stage, frame, [left, right], relation, domain),
    )?;
    Some(stage.ne_imm(word, 0u64))
}

/// Whether two words decide their equality by identity: the same tagged word (no double, whose
/// NaN differs from itself), which equals itself under `==` and `===` alike; both direct objects,
/// arrays or functions (which `==` compares by identity too); or, under `===`, either a constant
/// word (`undefined`, `null`, a Boolean) or a direct object, array or function, which equal only
/// their own words.
#[cfg(not(stencil_build))]
#[inline(always)]
fn words_decide<S: NumericStage>(stage: &mut S, [left, right]: [S::Word; 2], strict: bool) -> S::Cond {
    let same = stage.eq(left, right);
    let double = crate::staged::value::is_double(stage, left);
    let tagged = stage.not(double);
    let itself = stage.all(same, tagged);
    let left_object = identity_reference(stage, left);
    let right_object = identity_reference(stage, right);
    let identities = if strict { stage.any(left_object, right_object) } else { stage.all(left_object, right_object) };
    let decided = stage.any(itself, identities);
    if !strict {
        return decided;
    }
    let left_constant = constant_word(stage, left);
    let right_constant = constant_word(stage, right);
    let constant = stage.any(left_constant, right_constant);
    stage.any(constant, decided)
}

/// The predicate word of an equality the words' identity decides.
#[cfg(not(stencil_build))]
#[inline(always)]
fn word_identity<S: NumericStage>(stage: &mut S, [left, right]: [S::Word; 2], relation: NumberRelation) -> S::Word {
    let same = stage.eq(left, right);
    let holds = if relation == NumberRelation::NotEqual { stage.not(same) } else { same };
    stage.cond_word(holds)
}

/// The predicate word of the Number compare an equality the words leave undecided falls back to.
#[cfg(not(stencil_build))]
#[cold]
#[inline(never)]
fn number_relation_word<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    relation: NumberRelation,
    domain: Domain,
) -> Option<S::Word> {
    let holds = relation_holds(stage, frame, left, right, relation, domain)?;
    Some(stage.cond_word(holds))
}

/// Whether `word` is `undefined`, `null` or a Boolean: the tags below the heap tag, which equal
/// only their own words under `===`.
#[cfg(not(stencil_build))]
#[inline(always)]
fn constant_word<S: NumericStage>(stage: &mut S, word: S::Word) -> S::Cond {
    let tag = stage.and_imm(word, ValueLayout::TAG_MASK);
    let undefined = stage.eq_imm(tag, ValueLayout::UNDEFINED_TAG);
    let null = stage.eq_imm(tag, ValueLayout::NULL_TAG);
    let boolean = stage.eq_imm(tag, ValueLayout::BOOL_TAG);
    let nil = stage.any(undefined, null);
    stage.any(nil, boolean)
}

/// Whether `word` is a direct object, array or function handle: a reference whose identity is
/// its equality.
#[cfg(not(stencil_build))]
#[inline(always)]
fn identity_reference<S: NumericStage>(stage: &mut S, word: S::Word) -> S::Cond {
    let family = stage.and_imm(word, ValueLayout::HEAP_FAMILY_MASK);
    let object = stage.eq_imm(family, ValueLayout::DIRECT_OBJECT_TAG);
    let array = stage.eq_imm(family, ValueLayout::DIRECT_ARRAY_TAG);
    let function = stage.eq_imm(family, ValueLayout::DIRECT_FUNCTION_TAG);
    let either = stage.any(object, array);
    stage.any(either, function)
}

/// The Boolean of an equality (`NotEqual` for `!=`, `!==`) of two operands the frame types as direct objects or
/// `null` (`NumericFrame::identity_typed`): their words compare exactly, so no word needs a Number or the VM.
#[cfg(not(stencil_build))]
fn identical_value<S: NumericStage, F: NumericFrame<S>>(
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
#[inline(always)]
pub(in crate::staged) fn relation_holds<S: NumericStage, F: NumericFrame<S>>(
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
#[inline(always)]
fn relation_number<S: NumericStage, F: NumericFrame<S>>(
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
        #[inline(always)]
        |stage| {
            let holds = stage.relation(relation, Domain::Int32, left_int, right_int);
            Some(stage.cond_word(holds))
        },
        #[inline(always)]
        |stage| {
            let holds = relation_float(stage, frame, (left, right), relation)?;
            Some(stage.cond_word(holds))
        },
    )?;
    Some(stage.ne_imm(word, 0u64))
}

/// `relation` of two Number operands as binary64 (`float_word`); `None` where an operand is no Number.
#[inline(always)]
fn relation_float<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (left, right): (Operand, Operand),
    relation: NumberRelation,
) -> Option<S::Cond> {
    let (left, right) = operands(stage, frame, left, right, Domain::Float64)?;
    Some(stage.relation(relation, Domain::Float64, left, right))
}
