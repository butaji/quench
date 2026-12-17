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
    let integer_truthy = nonzero_low_word(stage, bits);
    truth_state(stage, integer_truthy, FALSY)
}

/// The low word is the int32 payload and the index of a direct reference.
/// A nonzero value rules out every falsy immediate, even without knowing its tag.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn nonzero_low_word<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    let payload = stage.and_imm(bits, u64::from(u32::MAX));
    stage.ne_imm(payload, 0u32)
}

/// The truth state of a word that is neither a record nor an int32: its immediate tests, and its
/// Number test where the word carries no tag.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn immediate_truth<S: Stage>(stage: &mut S, bits: S::Word) -> S::Word {
    let past = is_kind(stage, bits, Kind::Double);
    let tagged = stage.not(past);
    let immediate = nullish_or_false_truthy(stage, bits);
    let number = stage.number_truthy(bits);
    let unheaped_truthy = stage.pick(tagged, immediate, number);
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

/// A falsy immediate can enter the comparison set only with a zero low word.
const fn falsy_upper(value: crate::Value) -> u64 {
    let bits = value.to_bits();
    assert!(bits as u32 == 0);
    bits >> u32::BITS
}

/// Truthiness under `TruthRule::NullishOrFalse`: true iff `bits` is none of `null`, `undefined`,
/// deleted marker, or `false`. Never reads the heap and never declines.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn nullish_or_false_truthy<S: Stage>(stage: &mut S, bits: S::Word) -> S::Cond {
    let nonzero = nonzero_low_word(stage, bits);
    if stage.known(nonzero) == Some(true) {
        return nonzero;
    }
    // A dynamic reference index can settle the test before inspecting
    // the upper word. Index zero still needs every upper bit, including
    // the family and closure payload below the tag.
    let state = stage.choose(
        nonzero,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(TRUTHY),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let upper = stage.shr_imm(bits, u64::from(u32::BITS));
            let null = stage.eq_imm(upper, const { falsy_upper(crate::Value::NULL) });
            let undefined = stage.eq_imm(upper, const { falsy_upper(crate::Value::UNDEFINED) });
            let deleted = stage.eq_imm(upper, const { falsy_upper(crate::Value::DELETED) });
            let false_word = stage.eq_imm(upper, const { falsy_upper(crate::Value::FALSE) });
            let nullish = stage.any(null, undefined);
            let absent = stage.any(deleted, false_word);
            let falsy = stage.any(nullish, absent);
            let truthy = stage.not(falsy);
            truth_state(stage, truthy, FALSY)
        },
    );
    stage.eq_imm(state, TRUTHY)
}
