//! A value's narrow form as staged words: the packed half a plain object keeps in its payload
//! word, or `NOT_NARROW` where the value has none. The interpreter runs it on `Concrete`; a
//! specializer emits it from the same rows.

use super::Stage;
use super::value::{Kind, is_kind, upper_is_int, upper_word};
use crate::typed_ir::Type;
use crate::value::{
    HEAP_FAMILY_BITS, HEAP_FAMILY_SHIFT, LOWER_WORD, NARROW_HEAP_FAMILIES, NarrowLayout, TAG_BOOL,
    TAG_DELETED, TAG_NULL, TAG_UNDEFINED,
};

/// The upper words of the narrow constants, their codes following the families' codes.
const CONSTANT_UPPER_WORDS: [u64; 4] = [TAG_UNDEFINED, TAG_NULL, TAG_BOOL, TAG_DELETED];
const FIRST_CONSTANT_CODE: u64 = NARROW_HEAP_FAMILIES as u64;
/// A bit mask's complement in the low word: the upper word of a value.
pub(super) const UPPER_WORD: u64 = !(u32::MAX as u64);
/// The word a value that has no narrow form (a Number, a wide reference) yields.
pub(super) const NOT_NARROW: u64 = u64::MAX;

/// Whether the int32 `value`'s biased low word is below the narrow integer span: it has a narrow form.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn integer_fits<S: Stage>(stage: &mut S, value: S::Word) -> S::Cond {
    let lower = stage.and_imm(value, LOWER_WORD);
    let span = 1_u64 << NarrowLayout::INTEGER_BITS;
    let biased = stage.add_imm(lower, span >> 1);
    let biased = stage.and_imm(biased, LOWER_WORD);
    let over = stage.ugt_imm(biased, span - 1);
    stage.not(over)
}

/// The narrow word of the int32 `value` that `integer_fits` holds for: its code under the integer flag.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn integer_code<S: Stage>(stage: &mut S, value: S::Word) -> S::Word {
    let lower = stage.and_imm(value, LOWER_WORD);
    let shifted = stage.mul_imm(lower, 1_u64 << NarrowLayout::CODE_SHIFT);
    let shifted = stage.and_imm(shifted, LOWER_WORD);
    stage.or_imm(shifted, u64::from(NarrowLayout::INTEGER_FLAG))
}

/// `narrow_form` of an int32 `value`: its code where `integer_fits`, else `NOT_NARROW`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn integer_form<S: Stage>(stage: &mut S, value: S::Word) -> S::Word {
    let fits = integer_fits(stage, value);
    let integer = integer_code(stage, value);
    let refused = stage.constant(NOT_NARROW);
    stage.select(fits, integer, refused)
}

#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The narrow form of `value` (`Value::to_narrow`) where it has one: an integer in range, a
/// reference whose index fits, or a constant; `NOT_NARROW` for any other value, which the
/// store leaves to the general path. A `fact` that proves an int32 selects the integer arm
/// alone: the tag test and the reference arm are not emitted. Each form computes only its own arm.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn narrow_form<S: Stage>(stage: &mut S, value: S::Word, fact: Type) -> S::Word {
    if fact.is_subtype(Type::INT32) {
        return integer_form(stage, value);
    }
    let upper = upper_word(stage, value);
    let is_int = upper_is_int(stage, upper);
    stage.choose(
        is_int,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| integer_form(stage, value),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| reference_form(stage, value, upper),
    )
}

/// `narrow` where it is a narrow form; `None` (leaving at `miss`) where it is `NOT_NARROW`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn storable_form<S: Stage>(
    stage: &mut S,
    narrow: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let storable = stage.ne_imm(narrow, NOT_NARROW);
    stage.guard(storable, miss)?;
    Some(narrow)
}

/// The word a store of `value` writes into a slot of a record whose values are packed
/// (`inline`): its narrow form, or `None` (leaving at `miss`) where it has none. A flat slot takes
/// the value whole, and its word here is zero.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn packed_form<S: Stage>(
    stage: &mut S,
    inline: S::Cond,
    value: S::Word,
    fact: Type,
    miss: S::Miss,
) -> Option<S::Word> {
    let narrow = stage.choose(
        inline,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| narrow_form(stage, value, fact),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(0),
    );
    storable_form(stage, narrow, miss)
}

/// `narrow_form` of a value that is no integer: a heap reference's code is its family bits, a
/// constant's follows them (`constant_form`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn reference_form<S: Stage>(stage: &mut S, value: S::Word, upper: S::Word) -> S::Word {
    let base = stage.and_imm(upper, !HEAP_FAMILY_BITS);
    let heap = is_kind(stage, base, Kind::LegacyTag);
    stage.choose(
        heap,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let family = stage.and_imm(upper, HEAP_FAMILY_BITS);
            let code = stage.shr_imm(family, HEAP_FAMILY_SHIFT);
            indexed_form(stage, value, code)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| constant_form(stage, value, upper),
    )
}

/// `narrow_form` of a value that is no integer and no heap reference: the code of the constant
/// whose upper word it has, or `NOT_NARROW` where it is none.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn constant_form<S: Stage>(stage: &mut S, value: S::Word, upper: S::Word) -> S::Word {
    let refused = stage.constant(NOT_NARROW);
    let mut code = refused;
    for (offset, word) in CONSTANT_UPPER_WORDS.into_iter().enumerate() {
        let is_constant = stage.eq_imm(upper, word);
        let constant_code = stage.constant(FIRST_CONSTANT_CODE + offset as u64);
        code = stage.select(is_constant, constant_code, code);
    }
    let named = stage.ne_imm(code, NOT_NARROW);
    let coded = indexed_form(stage, value, code);
    stage.select(named, coded, refused)
}

/// The narrow word of reference or constant `code` whose index is `value`'s lower word, or
/// `NOT_NARROW` where the index does not fit.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn indexed_form<S: Stage>(stage: &mut S, value: S::Word, code: S::Word) -> S::Word {
    let lower = stage.and_imm(value, LOWER_WORD);
    let index_high = stage.shr_imm(lower, NarrowLayout::INDEX_BITS);
    let index_fits = stage.eq_imm(index_high, 0u32);
    let index = stage.mul_imm(lower, 1_u64 << NarrowLayout::INDEX_SHIFT);
    let coded = stage.mul_imm(code, 1_u64 << NarrowLayout::CODE_SHIFT);
    let reference = stage.or(index, coded);
    let refused = stage.constant(NOT_NARROW);
    stage.select(index_fits, reference, refused)
}
