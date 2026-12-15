//! The word form of a closed projection's nullish and text operands (`Held::Word`): an object's address, or an absence
//! sentinel (`null`, `undefined`). Their loose and strict identity and their truthiness are written once over `Stage`,
//! so the closed frame answers the shared compare and truthiness rows by the same rules every stage's rows use.

use super::optic::{FieldLens, Lens};
use super::sealed::{Held, Place};
use super::value_encoding::ValueLayout;
use super::Stage;

/// Whether `word` is an absent value, `null` or `undefined`: the one word `absent_as_null` names 0. An address is word
/// aligned, so clearing `undefined`'s low bit keeps an address and makes `undefined` `null`.
pub fn is_absent<S: Stage>(stage: &mut S, word: S::Word) -> S::Cond {
    let normalized = stage.and_imm(word, (!ValueLayout::UNDEFINED_WORD) as u64);
    stage.eq_imm(normalized, 0u64)
}

/// The equality of two word operands: by identity, and loosely also any two absent values (`undefined == null`).
/// Where neither is nullish (`nullish`), the contents of the two texts also compare equal (`contents`, which the caller
/// emits, `None` where it has none). An absent operand has no contents and compares false there.
pub fn pointer_equal<S: Stage>(
    stage: &mut S,
    words: [S::Word; 2],
    (nullish, strict): (bool, bool),
    contents: impl FnOnce(&mut S, [S::Word; 2]) -> Option<S::Cond>,
) -> Option<S::Cond> {
    let mut equal = stage.eq(words[0], words[1]);
    if !strict {
        let [left, right] = words.map(|word| is_absent(stage, word));
        let both = stage.all(left, right);
        equal = stage.any(equal, both);
    }
    if nullish {
        return Some(equal);
    }
    let texts = contents(stage, words)?;
    Some(stage.any(equal, texts))
}

/// The truthiness of a text-or-nullish word: an absent word is false, an address is true, and where `check_length`
/// (a coercive test) the length word decides it, read only where the word is an address (neither absent word may be
/// dereferenced).
pub fn truth<S: Stage>(stage: &mut S, word: S::Word, check_length: bool) -> S::Cond {
    let missing = is_absent(stage, word);
    if !check_length {
        return stage.not(missing);
    }
    let length = stage.choose(
        missing,
        |s| s.constant(0),
        |s| FieldLens(Place::word(0, Held::Word)).get(s, word),
    );
    stage.ne_imm(length, 0u64)
}

/// The absent-capable Number tests and conversions a Number-or-absent word needs beyond `Stage`'s own rules. A stage
/// whose words hold binary64 Numbers answers them from its scalar machine (`staged::closed_numbers`); only such a
/// stage is handed `number_is_absent`.
pub trait AbsentNumbers: Stage {
    /// Whether an int32-or-absent word holds an int32 (`closed_numbers::optional_present`).
    fn optional_present(&mut self, word: Self::Word) -> Self::Cond;
    /// Whether a Number-or-undefined binary64 holds a Number (`closed_numbers::maybe_present`).
    fn maybe_present(&mut self, number: Self::Word) -> Self::Cond;
    /// An absent value's word as the int32-or-absent word (`closed_numbers::optional_of_absent`).
    fn optional_of_absent(&mut self, word: Self::Word) -> Self::Word;
    /// An absent value's word as the Number-or-undefined binary64 (`closed_numbers::maybe_of_absent`).
    fn maybe_of_absent(&mut self, word: Self::Word) -> Self::Word;
    /// The IEEE bits of a binary64 (`closed_numbers::number_bits`).
    fn number_bits(&mut self, number: Self::Word) -> Self::Word;
    /// The equality of two Number-or-absent binary64s, each as the binary64 that keeps `null` apart, strictly or
    /// loosely (`closed_code::absent_equal`).
    fn absent_equal(&mut self, numbers: [Self::Word; 2], strict: bool) -> Self::Cond;
    /// The equality of two binary64s where either is a Number-or-undefined, whose Numbers may be NaN
    /// (`closed_code::maybe_equal`).
    fn maybe_equal(&mut self, numbers: [Self::Word; 2], strict: bool) -> Self::Cond;
}

/// The equality of two absent-capable Numbers, each read by the caller as a binary64: where either is a
/// Number-or-undefined (`maybe`), the `maybe` rule, else the absent-capable rule. Every stage whose words hold binary64
/// Numbers answers its absent-capable equalities by this one rule.
pub fn absent_equal<S: AbsentNumbers>(
    stage: &mut S,
    numbers: [S::Word; 2],
    maybe: bool,
    strict: bool,
) -> S::Cond {
    if maybe {
        stage.maybe_equal(numbers, strict)
    } else {
        stage.absent_equal(numbers, strict)
    }
}

/// Whether a Number that may be absent is the absent value whose word is `missing`: `maybe` names a
/// Number-or-undefined binary64, else an int32-or-absent word. Strictly, the same encoding of the absent value;
/// loosely, any absent value (no Number).
pub fn number_is_absent<S: AbsentNumbers>(
    stage: &mut S,
    (number, maybe): (S::Word, bool),
    missing: S::Word,
    strict: bool,
) -> S::Cond {
    if !strict {
        let present = if maybe {
            stage.maybe_present(number)
        } else {
            stage.optional_present(number)
        };
        return stage.not(present);
    }
    if !maybe {
        let expected = stage.optional_of_absent(missing);
        return stage.eq(number, expected);
    }
    let expected = stage.maybe_of_absent(missing);
    let bits = [number, expected].map(|word| stage.number_bits(word));
    stage.eq(bits[0], bits[1])
}
