//! The direct record families of a heap word: which family a direct reference names, and the record
//! index it carries. The one table of handle bits the edge reads; the runtime's `Value` accessors delegate here.

use crate::encoding::{
    DIRECT_ARRAY_HANDLE_BIT, DIRECT_AWAIT_HANDLE_BITS, DIRECT_COLLECTION_HANDLE_BITS,
    DIRECT_ENVIRONMENT_HANDLE_BITS, DIRECT_FUNCTION_HANDLE_BITS, DIRECT_ITERATOR_HANDLE_BITS,
    DIRECT_OBJECT_HANDLE_BIT, DIRECT_PROMISE_HANDLE_BIT, DIRECT_STRING_HANDLE_BITS,
    DIRECT_SYMBOL_HANDLE_BITS, DIRECT_V128_HANDLE_BIT, DIRECT_WASM_GC_HANDLE_BITS,
    HEAP_FAMILY_MASK, HEAP_REFERENCE_BITS, TAG_HEAP, TAG_MASK,
};

const FAMILY_BIT_SHIFT: u32 = DIRECT_V128_HANDLE_BIT.trailing_zeros();

const _: () = assert!((HEAP_REFERENCE_BITS >> FAMILY_BIT_SHIFT) < u16::BITS as u64);

/// A direct heap family, encoded directly by the handle bits its references carry.
#[repr(u64)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Object = DIRECT_OBJECT_HANDLE_BIT,
    Array = DIRECT_ARRAY_HANDLE_BIT,
    Function = DIRECT_FUNCTION_HANDLE_BITS,
    Promise = DIRECT_PROMISE_HANDLE_BIT,
    Iterator = DIRECT_ITERATOR_HANDLE_BITS,
    Collection = DIRECT_COLLECTION_HANDLE_BITS,
    String = DIRECT_STRING_HANDLE_BITS,
    Await = DIRECT_AWAIT_HANDLE_BITS,
    Symbol = DIRECT_SYMBOL_HANDLE_BITS,
    Environment = DIRECT_ENVIRONMENT_HANDLE_BITS,
    V128 = DIRECT_V128_HANDLE_BIT,
    WasmGc = DIRECT_WASM_GC_HANDLE_BITS,
}

impl Family {
    /// The handle bits of this family's direct references.
    #[inline]
    pub const fn handle_bits(self) -> u64 {
        self as u64
    }
}

/// The record index a direct reference names: its low word. Every family reads its index this way.
#[inline(always)]
pub(crate) const fn record_index(raw: u64) -> u32 {
    raw as u32
}

const fn family_mask(family: Family) -> u16 {
    1_u16 << ((family.handle_bits() >> FAMILY_BIT_SHIFT) as u32)
}

const OBJECT_FAMILY_MASK: u16 = family_mask(Family::Object)
    | family_mask(Family::Array)
    | family_mask(Family::Function)
    | family_mask(Family::Promise)
    | family_mask(Family::Iterator)
    | family_mask(Family::Collection);

/// The record index a direct reference of `family` names (its low word), `None` for any other word.
#[inline(always)]
pub fn direct_index(raw: u64, family: Family) -> Option<u32> {
    (raw & HEAP_FAMILY_MASK == (TAG_HEAP | family.handle_bits())).then_some(record_index(raw))
}

/// Whether `raw` names a direct record of an object family: an object, array, function, promise,
/// iterator or collection. Strings and await states, the other direct families, are not.
#[inline(always)]
pub fn is_object_family(raw: u64) -> bool {
    if raw & TAG_MASK != TAG_HEAP {
        return false;
    }
    let code = ((raw & HEAP_REFERENCE_BITS) >> FAMILY_BIT_SHIFT) as u32;
    (OBJECT_FAMILY_MASK & (1_u16 << code)) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RECORD_INDEX: u32 = 42;
    const UNUSED_FAMILY_CODES: [u64; 4] = [0, 7, 13, 15];
    const NON_OBJECT_FAMILIES: [Family; 6] = [
        Family::String,
        Family::Await,
        Family::Symbol,
        Family::Environment,
        Family::V128,
        Family::WasmGc,
    ];
    const OBJECT_FAMILIES: [Family; 6] = [
        Family::Object,
        Family::Array,
        Family::Function,
        Family::Promise,
        Family::Iterator,
        Family::Collection,
    ];

    #[test]
    fn family_handle_bits_and_object_mask_classify_all_families() {
        for family in OBJECT_FAMILIES {
            let word = TAG_HEAP | family.handle_bits() | u64::from(SAMPLE_RECORD_INDEX);
            assert_eq!(direct_index(word, family), Some(SAMPLE_RECORD_INDEX));
            assert!(is_object_family(word), "{family:?} should be object family");
        }
        for family in NON_OBJECT_FAMILIES {
            let word = TAG_HEAP | family.handle_bits() | u64::from(SAMPLE_RECORD_INDEX);
            assert_eq!(direct_index(word, family), Some(SAMPLE_RECORD_INDEX));
            assert!(
                !is_object_family(word),
                "{family:?} should not be object family"
            );
        }
        assert!(!is_object_family(0));
        assert!(!is_object_family(u64::MAX));
        for code in UNUSED_FAMILY_CODES {
            let word = TAG_HEAP | (code << FAMILY_BIT_SHIFT) | u64::from(SAMPLE_RECORD_INDEX);
            assert!(!is_object_family(word));
        }
    }
}
