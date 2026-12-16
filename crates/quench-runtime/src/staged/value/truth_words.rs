//! The truth states `tagged_truthiness` sorts a word into, and the selectors that build each from its tests.
use super::super::Stage;
use super::{FALSY, Kind, TRUTHY, is_kind};

/// The truth state `TRUTHY` where `cond` holds, else `otherwise` (`UNDECIDED` or `FALSY`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn truth_state<S: Stage>(stage: &mut S, cond: S::Cond, otherwise: u64) -> S::Word {
    let (truthy, other) = (stage.constant(TRUTHY), stage.constant(otherwise));
    stage.select(cond, truthy, other)
}

/// The truth state of an int32 word, which its payload alone decides: truthy where the payload is nonzero.
/// Its arm runs no immediate or Number test.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn int32_truth<S: Stage>(stage: &mut S, bits: S::Word) -> S::Word {
    let payload = stage.and_imm(bits, u64::from(u32::MAX));
    let integer_truthy = stage.ne_imm(payload, 0u32);
    truth_state(stage, integer_truthy, FALSY)
}

/// The truth of a word no record or int32 decides: its immediate test where it is `tagged` (no Number
/// tag), else its Number test.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn unheaped_truth<S: Stage>(
    stage: &mut S,
    bits: S::Word,
    tagged: S::Cond,
    falsy: S::Cond,
) -> S::Cond {
    let immediate_truthy = stage.not(falsy);
    let double_truthy = stage.number_truthy(bits);
    stage.pick(tagged, immediate_truthy, double_truthy)
}

/// The tests of the immediates a tag leaves to compare: `null`, `undefined`, the deleted marker and `false`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn immediate_absence<S: Stage>(
    stage: &mut S,
    bits: S::Word,
) -> (S::Cond, S::Cond, S::Cond, S::Cond) {
    let null = stage.eq_imm(bits, crate::Value::NULL.to_bits());
    let undefined = stage.eq_imm(bits, crate::Value::UNDEFINED.to_bits());
    let deleted = stage.eq_imm(bits, crate::Value::DELETED.to_bits());
    let false_word = stage.eq_imm(bits, crate::Value::FALSE.to_bits());
    (null, undefined, deleted, false_word)
}

/// The truth state of a word that is neither a record nor an int32: its immediate tests, and its
/// Number test where the word carries no tag.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn immediate_truth<S: Stage>(stage: &mut S, bits: S::Word) -> S::Word {
    let past = is_kind(stage, bits, Kind::Double);
    let tagged = stage.not(past);
    let (null, undefined, deleted, false_word) = immediate_absence(stage, bits);
    let nullish = stage.any(null, undefined);
    let absent = stage.any(deleted, false_word);
    let falsy = stage.any(nullish, absent);
    let unheaped_truthy = unheaped_truth(stage, bits, tagged, falsy);
    truth_state(stage, unheaped_truthy, FALSY)
}

/// Which truthiness rule a conditional branch or logical negation evaluates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum TruthRule {
    /// ECMAScript `ToBoolean`: falsy on `false`, `null`, `undefined`, `0`, `-0`, `NaN`, `""`, `0n`.
    #[default]
    Coercive = 0,
    /// Nullish/false-only truthiness: falsy strictly on `null`, `undefined`, deleted marker, or `false`.
    NullishOrFalse = 1,
}

impl TruthRule {
    /// Converts a bytecode `BooleanFlag` payload (`0` or `1`) to a `TruthRule`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn from_flag(flag: u16) -> Self {
        if flag != 0 {
            Self::NullishOrFalse
        } else {
            Self::Coercive
        }
    }
}

/// Truthiness under `TruthRule::NullishOrFalse`: true iff `bits` is none of `null`, `undefined`,
/// deleted marker, or `false`. Never reads the heap and never declines.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn nullish_or_false_truthy<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    let (null, undefined, deleted, false_word) = immediate_absence(stage, bits);
    let nullish = stage.any(null, undefined);
    let absent = stage.any(deleted, false_word);
    let falsy = stage.any(nullish, absent);
    stage.not(falsy)
}
