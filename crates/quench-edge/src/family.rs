//! The direct record families of a heap word: which family a direct reference names, and the record
//! index it carries. The one table of handle bits the edge reads; the runtime's `Value` accessors delegate here.

use crate::encoding::{
    DIRECT_ARRAY_HANDLE_BIT, DIRECT_AWAIT_HANDLE_BITS, DIRECT_COLLECTION_HANDLE_BITS,
    DIRECT_ENVIRONMENT_HANDLE_BITS, DIRECT_FUNCTION_HANDLE_BITS, DIRECT_ITERATOR_HANDLE_BITS,
    DIRECT_OBJECT_HANDLE_BIT, DIRECT_PROMISE_HANDLE_BIT, DIRECT_STRING_HANDLE_BITS,
    DIRECT_SYMBOL_HANDLE_BITS, DIRECT_V128_HANDLE_BIT, DIRECT_WASM_GC_HANDLE_BITS, HEAP_FAMILY_MASK,
    TAG_HEAP,
};

/// A direct heap family, named by the handle bits its references carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Object,
    Array,
    Function,
    Promise,
    Iterator,
    Collection,
    String,
    Await,
    Symbol,
    Environment,
    V128,
    WasmGc,
}

impl Family {
    /// The handle bits of this family's direct references.
    const fn handle_bits(self) -> u64 {
        match self {
            Family::Object => DIRECT_OBJECT_HANDLE_BIT,
            Family::Array => DIRECT_ARRAY_HANDLE_BIT,
            Family::Function => DIRECT_FUNCTION_HANDLE_BITS,
            Family::Promise => DIRECT_PROMISE_HANDLE_BIT,
            Family::Iterator => DIRECT_ITERATOR_HANDLE_BITS,
            Family::Collection => DIRECT_COLLECTION_HANDLE_BITS,
            Family::String => DIRECT_STRING_HANDLE_BITS,
            Family::Await => DIRECT_AWAIT_HANDLE_BITS,
            Family::Symbol => DIRECT_SYMBOL_HANDLE_BITS,
            Family::Environment => DIRECT_ENVIRONMENT_HANDLE_BITS,
            Family::V128 => DIRECT_V128_HANDLE_BIT,
            Family::WasmGc => DIRECT_WASM_GC_HANDLE_BITS,
        }
    }
}

/// The record index a direct reference names: its low word. Every family reads its index this way.
#[inline(always)]
pub(crate) const fn record_index(raw: u64) -> u32 {
    raw as u32
}

/// The record index a direct reference of `family` names (its low word), `None` for any other word.
#[inline(always)]
pub fn direct_index(raw: u64, family: Family) -> Option<u32> {
    (raw & HEAP_FAMILY_MASK == (TAG_HEAP | family.handle_bits())).then_some(record_index(raw))
}

/// Whether `raw` names a direct record of an object family: an object, array, function, promise,
/// iterator or collection. Strings and await states, the other direct families, are not.
#[inline(always)]
pub fn is_object_family(raw: u64) -> bool {
    direct_index(raw, Family::Object).is_some()
        || direct_index(raw, Family::Array).is_some()
        || direct_index(raw, Family::Function).is_some()
        || direct_index(raw, Family::Promise).is_some()
        || direct_index(raw, Family::Iterator).is_some()
        || direct_index(raw, Family::Collection).is_some()
}
