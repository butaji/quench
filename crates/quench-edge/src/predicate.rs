//! Bit tests over a raw value word. Private to this crate: a core crate cannot call them.

use crate::encoding::{
    DIRECT_ARRAY_TAG, DIRECT_FUNCTION_TAG, DIRECT_ITERATOR_TAG, DIRECT_OBJECT_TAG,
    DIRECT_PROMISE_TAG, DIRECT_STRING_TAG, ValueLayout, is_double_bits, is_int_bits,
};

/// The family field is the word's top bits (`ValueLayout::HEAP_FAMILY_MASK`), so a family test is one
/// shift and a compare, as in `staged/value.rs`.
const FAMILY_SHIFT: u32 = ValueLayout::HEAP_FAMILY_MASK.trailing_zeros();
const _: () = assert!(ValueLayout::HEAP_FAMILY_MASK == u64::MAX << FAMILY_SHIFT);

#[inline(always)]
fn family_is(raw: u64, tag: u64) -> bool {
    raw >> FAMILY_SHIFT == tag >> FAMILY_SHIFT
}

#[inline(always)]
pub(crate) fn int32(raw: u64) -> bool {
    is_int_bits(raw)
}

/// An int32 or a binary64 (`staged::value::tag_languages`' NUMBER bit).
#[inline(always)]
pub(crate) fn number(raw: u64) -> bool {
    is_int_bits(raw) || is_double_bits(raw)
}

#[inline(always)]
pub(crate) fn string(raw: u64) -> bool {
    family_is(raw, DIRECT_STRING_TAG)
}

#[inline(always)]
pub(crate) fn function(raw: u64) -> bool {
    family_is(raw, DIRECT_FUNCTION_TAG)
}

/// The object families that are not callable: `value_type` tests functions first, so `Object` excludes them.
#[inline(always)]
pub(crate) fn object(raw: u64) -> bool {
    [
        DIRECT_OBJECT_TAG,
        DIRECT_ARRAY_TAG,
        DIRECT_PROMISE_TAG,
        DIRECT_ITERATOR_TAG,
    ]
    .into_iter()
    .any(|tag| family_is(raw, tag))
}
