//! The facts of a comparison's two operands: the `PairFact` their representations decide, and the
//! equality those facts decide for a row's flags (`statically_equal_flags`).

#[cfg(not(stencil_build))]
use crate::bytecode::Operand;
#[cfg(not(stencil_build))]
use crate::vm::operations::NumberRelation;
#[cfg(not(stencil_build))]
use crate::staged::{ArithFrame, NumericStage};
use crate::staged::Domain;

#[cfg(not(stencil_build))]
const fn numeric_equality(negated: bool) -> NumberRelation {
    if negated { NumberRelation::NotEqual } else { NumberRelation::Equal }
}

#[cfg(not(stencil_build))]
impl super::Comparison {
    /// Project a comparison onto a pair of Numbers. The consuming row must
    /// prove both operands numeric or leave before deciding the branch.
    /// On this domain both equality families use the same relation as
    /// `statically_equal`, including unordered and signed-zero comparisons.
    pub const fn numeric_relation(self) -> Option<NumberRelation> {
        match self {
            Self::Relation { relation, .. } => Some(relation),
            Self::Equality { negated, .. } | Self::ValueEquality { negated } => {
                Some(numeric_equality(negated))
            }
            Self::Nullish { .. }
            | Self::Bitwise(_)
            | Self::Boolean { .. }
            | Self::Instanceof
            | Self::Membership
            | Self::Decided(_)
            | Self::Operator(_) => None,
        }
    }
}

/// What Static facts say of a comparison's two operands (`NumericFrame::static_operands`): two numbers of
/// one domain, which a relation or an equality compares in it (rule 1, fact elimination: no tag is read), or two
/// words of one type compared by identity (addresses and `null`, booleans). Operands of one such type compare
/// the same loosely as strictly, so the facts decide both equalities.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PairFact {
    Number(Domain),
    /// Boolean literals and computed predicates may use different encodings.
    Boolean,
    Identity,
    /// A pair of texts or a pointer and an absence sentinel. A comparison
    /// with a sentinel never needs the contents or an object equality hook.
    Pointer,
    /// Two numbers each of which may be `undefined` or `null` instead: an equality compares them as numbers, or as
    /// absent values, which no number equals (`NumericFrame::absent_equal`).
    Absent,
}

/// The representation of a compared operand's word, as a frame names it: a Number of either domain, an absent-capable
/// Number (an int32-or-absent word, `Optional`, or a Number-or-undefined binary64, `MaybeNumber`), a word, a byte, or
/// none the pair's facts can decide (`Other`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Held {
    Int32,
    Float64,
    Optional,
    MaybeNumber,
    Word,
    Byte,
    Other,
}

/// The `PairFact` the operands' representations decide: two Numbers of one domain (int32 where both are int32), or,
/// where `absent_equal` or both may be absent, two absent-capable Numbers (`Absent`); two words or two bytes by identity.
pub fn pair_fact(left: Held, right: Held, absent_equal: bool) -> Option<PairFact> {
    if keeps_absent_kinds(left, right, absent_equal) {
        return Some(PairFact::Absent);
    }
    match (left, right) {
        (Held::Int32, Held::Int32) => Some(PairFact::Number(Domain::Int32)),
        (Held::Word, Held::Word) => Some(PairFact::Identity),
        (Held::Byte, Held::Byte) => Some(PairFact::Boolean),
        _ if is_number(left) && is_number(right) => Some(PairFact::Number(Domain::Float64)),
        _ => None,
    }
}

/// Whether `held` is a Number word of either domain, absent-capable or not.
fn is_number(held: Held) -> bool {
    matches!(held, Held::Int32 | Held::Float64 | Held::Optional | Held::MaybeNumber)
}

/// Whether `held` may be absent: an `undefined` or `null` Number word.
fn is_absent_capable(held: Held) -> bool {
    matches!(held, Held::Optional | Held::MaybeNumber)
}

/// Whether two absent-capable Numbers, or two Numbers under `absent_equal`, keep their kinds.
/// Converting two absent-capable Numbers to binary64 would make two missing values compare as NaNs,
/// so equality must retain their kinds.
fn keeps_absent_kinds(left: Held, right: Held, absent_equal: bool) -> bool {
    (is_absent_capable(left) && is_absent_capable(right))
        || (absent_equal && is_number(left) && is_number(right))
}

/// The equality of `[left, right]` as their facts decide it (`PairFact`), for the flags of its row: the
/// instance those flags name (`statically_equal`).
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn statically_equal_flags<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    fact: PairFact,
    (strict, negated): (bool, bool),
) -> Option<S::Cond> {
    match (strict, negated) {
        (false, false) => statically_equal::<S, F, false, false>(stage, frame, operands, fact),
        (false, true) => statically_equal::<S, F, false, true>(stage, frame, operands, fact),
        (true, false) => statically_equal::<S, F, true, false>(stage, frame, operands, fact),
        (true, true) => statically_equal::<S, F, true, true>(stage, frame, operands, fact),
    }
}

/// The equality of `[left, right]` as their facts decide it (`PairFact`), not for `NEGATED`. A pair of numbers is
/// decided here; the other facts go out of line (`statically_equal_otherwise`).
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn statically_equal<S: NumericStage, F: ArithFrame<S>, const STRICT: bool, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    fact: PairFact,
) -> Option<S::Cond> {
    match fact {
        PairFact::Number(domain) => {
            let relation = numeric_equality(NEGATED);
            crate::staged::numeric::relation_holds(stage, frame, left, right, relation, domain)
        }
        _ => statically_equal_otherwise::<S, F, STRICT, NEGATED>(stage, frame, [left, right], fact),
    }
}

/// The equality of a pair whose facts are not a number pair: booleans, identities, pointers and absent values.
#[cfg(not(stencil_build))]
#[cold]
#[inline(never)]
fn statically_equal_otherwise<S: NumericStage, F: ArithFrame<S>, const STRICT: bool, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    [left, right]: [Operand; 2],
    fact: PairFact,
) -> Option<S::Cond> {
    let equal = match fact {
        PairFact::Number(_) => unreachable!("a number pair is decided inline"),
        PairFact::Boolean => {
            let a = super::equality::boolean_word(stage, frame, left)?;
            let b = super::equality::boolean_word(stage, frame, right)?;
            stage.eq(a, b)
        }
        PairFact::Identity => {
            let a = frame.operand_word(stage, left)?;
            let b = frame.operand_word(stage, right)?;
            stage.eq(a, b)
        }
        PairFact::Pointer => {
            // Equality of text values reads both strings' storage.
            stage.heap_read();
            super::absent::pointer_equal_of(stage, frame, [left, right], STRICT)?
        }
        PairFact::Absent => super::absent::absent_equal_of(stage, frame, [left, right], STRICT)?,
    };
    Some(if NEGATED { stage.not(equal) } else { equal })
}
