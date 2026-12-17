//! The nullish tests (`== null`, `=== undefined`, ...): a tested operand is decided by its type where the frame
//! holds one, else by its tag, and the equal edge refines the register.

use super::*;
use crate::bytecode::Register;
use crate::staged::value::{Kind, is_kind};
use crate::staged::{Edge, generic};
use crate::typed_ir::{Type, language_bit};

/// The nullish `value` (`null` or `undefined`) a nullish test compares with, where it is one.
pub fn nullish_of(value: Value) -> Option<ValueType> {
    if value == Value::NULL {
        Some(ValueType::Null)
    } else if value == Value::UNDEFINED {
        Some(ValueType::Undefined)
    } else {
        None
    }
}

/// The possible tests after binding one equality operand. Loose equality
/// has one instance for both constants. Strict identity must retain the tag.
#[cfg(not(stencil_build))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NullishTest {
    Loose,
    Null,
    Undefined,
}

#[cfg(not(stencil_build))]
impl NullishTest {
    /// Bind a constant without converting the remaining operand. Non-coercing
    /// value equality uses the undefined word for nil.
    pub fn bind(comparison: Comparison, constant: Value) -> Option<(Self, bool)> {
        let expected = nullish_of(constant)?;
        let (strict, negated) = match comparison {
            Comparison::Equality { strict, negated } => (strict, negated),
            Comparison::ValueEquality { negated } if expected == ValueType::Undefined => (true, negated),
            _ => return None,
        };
        let test = if !strict {
            Self::Loose
        } else if expected == ValueType::Null {
            Self::Null
        } else {
            Self::Undefined
        };
        Some((test, negated))
    }
}

/// The value of the nullish language type `kind`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn nullish_value(kind: ValueType) -> Value {
    match kind {
        ValueType::Null => Value::NULL,
        ValueType::Undefined => Value::UNDEFINED,
        _ => unreachable!("nullish_value of a type that is not nullish"),
    }
}

/// The nullish comparison `(expected, strict, negated)` of the tested operand, as a comparison jump that
/// `negate`s its outcome sees it: the equal edge is the one the jump's taken edge names.
// Stencils bind STRICT and NEGATED at the edge. Defer this four-way dispatch
// so a dynamic Number relation can discard it before expanding its instances.
#[cfg_attr(not(any(stencil_build, quench_unoptimized)), inline(always))]
#[cfg_attr(stencil_build, inline)]
pub(super) fn nullish_outcome<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    tested: Operand,
    (expected, strict, negated): (ValueType, bool, bool),
    negate: bool,
) -> Option<S::Cond> {
    match (strict, negated) {
        (false, false) => nullish_outcome_instance::<S, F, false, false>(stage, frame, tested, expected, negate),
        (false, true) => nullish_outcome_instance::<S, F, false, true>(stage, frame, tested, expected, negate),
        (true, false) => nullish_outcome_instance::<S, F, true, false>(stage, frame, tested, expected, negate),
        (true, true) => nullish_outcome_instance::<S, F, true, true>(stage, frame, tested, expected, negate),
    }
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn nullish_outcome_instance<S: NumericStage, F: ArithFrame<S>, const STRICT: bool, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    tested: Operand,
    expected: ValueType,
    negate: bool,
) -> Option<S::Cond> {
    let register = tested.register_index()?;
    let known = frame.register_type(register);
    decide::<S, F, STRICT, NEGATED>(stage, frame, register, known, expected, negate)
}

/// Both a decoded nullish test and an equality whose constant becomes known during
/// specialization take this path. The same decision supplies the edge facts and
/// the branch condition, including when the tested register still varies.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decide<S: NumericStage, F: ArithFrame<S>, const STRICT: bool, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
    known: Option<Type>,
    expected: ValueType,
    negate: bool,
) -> Option<S::Cond> {
    if let Some(ty) = known
        && let Some(equal) = known_equal::<STRICT>(ty, expected)
    {
        let word = stage.constant(u64::from(equal != NEGATED));
        return Some(stage.ne_imm(word, 0u64));
    }
    // A direct object or `null` is nullish exactly where it is `null`: no direct object is an
    // IsHTMLDDA cell (`loosely_nullish` tests the record families for that), and `undefined` is not
    // among its values, so `== null`, `=== null` and `== undefined` are one compare with `null`.
    let nullable_object = match known {
        Some(ty) => ty.is_subtype(Type::NULLABLE_DIRECT_OBJECT),
        None => false,
    };
    // An identity word holds an address or a sentinel, not a tagged
    // value. With just one absent kind, its presence decides the test.
    #[cfg(not(stencil_build))]
    let presence = if expected == ValueType::Undefined
        && known == Some(super::OPTIONAL_RECORD)
        && matches!(frame.static_operands(stage, [Operand::register(register); 2]), Some(PairFact::Identity))
    {
        Some(frame.truthiness(stage, register)?)
    } else {
        None
    };
    #[cfg(stencil_build)]
    let presence: Option<S::Cond> = None;
    let equal = match presence {
        Some(present) => stage.not(present),
        None => {
            let word = frame.tagged(stage, register);
            nullish_test::<S, F, STRICT>(stage, frame, word, expected, nullable_object)?
        }
    };
    let equal_edge = if NEGATED == negate {
        Edge::Target
    } else {
        Edge::Following
    };
    refine_nullish::<S, F, STRICT>(frame, register, (expected, nullable_object), equal_edge);
    Some(if NEGATED { stage.not(equal) } else { equal })
}

/// Refines the register an equality (`p != null`, `x === undefined`) compares with a nullish constant, as a nullish
/// test refines it, on the edges of a comparison jump that `negate`s its outcome. Only a frame that keeps types
/// (`register_type`) reads the operands: in one that keeps none this folds away.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn refine_equality<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    (strict, negated): (bool, bool),
    negate: bool,
) -> Option<S::Cond> {
    match (strict, negated) {
        (false, false) => refine_equality_instance::<S, F, false, false>(stage, frame, operands, negate),
        (false, true) => refine_equality_instance::<S, F, false, true>(stage, frame, operands, negate),
        (true, false) => refine_equality_instance::<S, F, true, false>(stage, frame, operands, negate),
        (true, true) => refine_equality_instance::<S, F, true, true>(stage, frame, operands, negate),
    }
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn refine_equality_instance<S: NumericStage, F: ArithFrame<S>, const STRICT: bool, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    negate: bool,
) -> Option<S::Cond> {
    for (tested, constant) in [(left, right), (right, left)] {
        let Some(register) = tested.register_index() else {
            continue;
        };
        let known = frame.register_type(register)?;
        let Some(expected) = frame.constant_operand(constant).and_then(nullish_of) else {
            continue;
        };
        // A frame can prove an ordinary object distinct from absence even
        // when its abstract word has no tag. A tagged test would lose that
        // distinction. Leave nullable operands to the edge refinement below.
        #[cfg(not(stencil_build))]
        if !STRICT && known.is_subtype(Type::language(ValueType::Object))
            && let Some(PairFact::Absent) = frame.static_operands(stage, [left, right])
        {
            return statically_equal::<S, F, STRICT, NEGATED>(stage, frame, [left, right], PairFact::Absent);
        }
        return decide::<S, F, STRICT, NEGATED>(stage, frame, register, Some(known), expected, negate);
    }
    None
}

/// Refines the tested `register` on its equal edge to the nullish type the test makes it, and where it is a direct
/// object (`nullable_object`) on the other edge to the direct object family: that edge's reads of it test no tag.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn refine_nullish<S: NumericStage, F: ArithFrame<S>, const STRICT: bool>(
    frame: &mut F,
    register: Register,
    (expected, nullable_object): (ValueType, bool),
    equal_edge: Edge,
) {
    let refined = if nullable_object {
        Type::language(ValueType::Null)
    } else if STRICT {
        Type::language(expected)
    } else {
        Type::NULLISH
    };
    frame.refine(register, refined, equal_edge);
    let other = if matches!(equal_edge, Edge::Target) {
        Edge::Following
    } else {
        Edge::Target
    };
    if nullable_object {
        frame.refine(register, Type::DIRECT_OBJECT_FAMILY, other);
    } else {
        // The other edge's value is none of the types the test matched.
        frame.refine(register, refined.complement_languages(), other);
    }
}

/// Whether the tagged `word` is nullish: one compare where it is strictly `expected` (or `null`, where it is a
/// direct object, which no IsHTMLDDA cell is), else loosely, which may leave at the miss edge.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn nullish_test<S: NumericStage, F: ArithFrame<S>, const STRICT: bool>(
    stage: &mut S,
    frame: &mut F,
    word: S::Word,
    expected: ValueType,
    nullable_object: bool,
) -> Option<S::Cond> {
    if STRICT || nullable_object {
        let compared = if nullable_object {
            ValueType::Null
        } else {
            expected
        };
        Some(stage.eq_imm(word, nullish_value(compared).to_bits()))
    } else {
        loosely_nullish(stage, frame, word)
    }
}

/// Whether a value of type `ty` is `expected` (loosely, either nullish value) by its type
/// alone: the nullish types are, and objects, Numbers and Booleans are not.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn known_equal<const STRICT: bool>(ty: Type, expected: ValueType) -> Option<bool> {
    let matched = if STRICT { Type::language(expected) } else { Type::NULLISH };
    if ty.is_subtype(matched) {
        Some(true)
    } else if STRICT && ty.is_subtype(matched.complement_languages()) {
        // Strict equality cannot cross language kinds, including a function versus nil.
        Some(false)
    } else {
        // Number or Boolean, as `Type::NUMBER.join(Type::language(ValueType::Boolean))`, as a constant a
        // stencil row folds (the join is not inlined there).
        const NUMBER_OR_BOOLEAN: Type =
            Type::languages(language_bit(ValueType::Number) | language_bit(ValueType::Boolean));
        (ty.is_direct_object_family() || ty.is_subtype(NUMBER_OR_BOOLEAN)).then_some(false)
    }
}

/// Whether `word` is `null` or `undefined`, as `==` with either holds. Where an IsHTMLDDA object
/// can exist, a legacy heap cell outside the object and array records may be it (equal to both),
/// which no word decides: it leaves at the miss edge.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn loosely_nullish<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    word: S::Word,
) -> Option<S::Cond> {
    if frame.html_dda_possible() {
        // Only a heap word can be such a cell, so the record families are tested inside the heap branch alone:
        // a word that is no heap value runs none of those tests, and its `cell` is 0 (no cell).
        let heap = is_kind(stage, word, Kind::Heap);
        let cell_word = stage.choose(
            heap,
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| {
                let (object, array) = (is_kind(stage, word, Kind::DirectObject), is_kind(stage, word, Kind::DirectArray));
                let record = stage.either(object, array);
                let (one, zero) = (stage.constant(1), stage.constant(0));
                stage.select(record, zero, one)
            },
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| stage.constant(0),
        );
        let cell = stage.ne_imm(cell_word, 0u64);
        let miss = frame.miss();
        stage.guard_false(cell, miss)?;
    }
    Some(generic::nullish(stage, word))
}
