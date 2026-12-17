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

/// Two falsy immediates whose upper words are a power of two apart.
/// Only the offsets zero and that single bit can pass the masked test.
struct FalsyPair {
    base: u64,
    mask: u64,
}

impl FalsyPair {
    const fn new(first: crate::Value, second: crate::Value) -> Self {
        let (a, b) = (first.to_bits(), second.to_bits());
        assert!(a as u32 == 0 && b as u32 == 0);
        let base = a >> u32::BITS;
        let distance = (b >> u32::BITS) - base;
        assert!(distance.is_power_of_two());
        Self {
            base,
            mask: !distance,
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn contains<S: Stage>(&self, stage: &mut S, upper: S::Word) -> S::Cond {
        let offset = stage.add_imm(upper, self.base.wrapping_neg());
        let rest = stage.and_imm(offset, self.mask);
        stage.eq_imm(rest, 0u32)
    }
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
            use crate::Value;
            const NIL_OR_FALSE: FalsyPair = FalsyPair::new(Value::UNDEFINED, Value::FALSE);
            const NULL_OR_DELETED: FalsyPair = FalsyPair::new(Value::NULL, Value::DELETED);

            let upper = stage.shr_imm(bits, u64::from(u32::BITS));
            let nil_or_false = NIL_OR_FALSE.contains(stage, upper);
            stage.choose(
                nil_or_false,
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| stage.constant(FALSY),
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| {
                    let other = NULL_OR_DELETED.contains(stage, upper);
                    let truthy = stage.not(other);
                    truth_state(stage, truthy, FALSY)
                },
            )
        },
    );
    stage.eq_imm(state, TRUTHY)
}
