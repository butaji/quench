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
