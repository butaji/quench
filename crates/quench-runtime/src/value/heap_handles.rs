//! The heap references of a value: the handle constructors, the record reads by family and
//! the heap family tests.

use super::*;

impl Value {
    #[quench_macros::test_visible]
    #[inline]
    pub(crate) fn heap(index: u32) -> Self {
        Self(TAG_HEAP | u64::from(index))
    }

    #[inline(always)]
    pub fn direct_object(index: u32) -> Self {
        Self(TAG_HEAP | DIRECT_OBJECT_HANDLE_BIT | u64::from(index))
    }

    #[inline(always)]
    pub(crate) fn direct_array(index: u32) -> Self {
        Self(TAG_HEAP | DIRECT_ARRAY_HANDLE_BIT | u64::from(index))
    }

    #[inline(always)]
    pub(crate) fn direct_function(index: u32) -> Self {
        Self(TAG_HEAP | DIRECT_FUNCTION_HANDLE_BITS | u64::from(index))
    }

    #[inline(always)]
    pub(crate) fn direct_iterator(index: u32) -> Self {
        Self(TAG_HEAP | DIRECT_ITERATOR_HANDLE_BITS | u64::from(index))
    }

    #[inline(always)]
    pub(crate) fn direct_collection(index: u32) -> Self {
        Self(TAG_HEAP | DIRECT_COLLECTION_HANDLE_BITS | u64::from(index))
    }

    #[quench_macros::test_visible]
    #[inline(always)]
    pub(crate) fn direct_string(index: u32) -> Self {
        Self(TAG_HEAP | DIRECT_STRING_HANDLE_BITS | u64::from(index))
    }

    #[inline(always)]
    pub(crate) fn direct_await(index: u32) -> Self {
        Self(TAG_HEAP | DIRECT_AWAIT_HANDLE_BITS | u64::from(index))
    }

    #[inline(always)]
    pub(crate) fn direct_v128(index: u32) -> Self {
        Self(TAG_HEAP | DIRECT_V128_HANDLE_BIT | u64::from(index))
    }

    #[inline(always)]
    pub(crate) fn direct_wasm_gc(index: u32) -> Self {
        Self(TAG_HEAP | DIRECT_WASM_GC_HANDLE_BITS | u64::from(index))
    }

    #[inline(always)]
    pub(crate) fn direct_promise(index: u32) -> Self {
        Self(TAG_HEAP | DIRECT_PROMISE_HANDLE_BIT | u64::from(index))
    }

    #[inline(always)]
    pub fn heap_index(self) -> Option<u32> {
        ((self.0 & TAG_MASK) == TAG_HEAP).then_some((self.0 & PAYLOAD_MASK) as u32)
    }

    #[quench_macros::test_visible]
    #[inline(always)]
    pub(crate) fn heap_reference(self) -> Option<HeapReference> {
        if self.0 & TAG_MASK != TAG_HEAP {
            return None;
        }
        let index = self.0 as u32;
        let bits = self.0 & HEAP_REFERENCE_BITS;
        Self::core_heap_reference(bits, index)
            .or_else(|| Self::auxiliary_heap_reference(bits, index))
    }

    /// The reference of a legacy slot or of a handle to a core record (object, array, function,
    /// promise, await, iterator, string), selected by the handle bits `bits`.
    #[inline]
    fn core_heap_reference(bits: u64, index: u32) -> Option<HeapReference> {
        match bits {
            0 => Some(HeapReference::LegacySlot(index)),
            DIRECT_OBJECT_HANDLE_BIT => Some(HeapReference::ObjectRecord(index)),
            DIRECT_ARRAY_HANDLE_BIT => Some(HeapReference::ArrayRecord(index)),
            DIRECT_FUNCTION_HANDLE_BITS => Some(HeapReference::FunctionRecord(index)),
            DIRECT_PROMISE_HANDLE_BIT => Some(HeapReference::PromiseRecord(index)),
            DIRECT_AWAIT_HANDLE_BITS => Some(HeapReference::AwaitRecord(index)),
            DIRECT_ITERATOR_HANDLE_BITS => Some(HeapReference::IteratorRecord(index)),
            DIRECT_STRING_HANDLE_BITS => Some(HeapReference::StringRecord(index)),
            _ => None,
        }
    }

    /// The reference of a handle to a record outside the core families (vector bytes,
    /// environment, symbol, collection, Wasm GC), selected by the handle bits `bits`.
    #[inline]
    fn auxiliary_heap_reference(bits: u64, index: u32) -> Option<HeapReference> {
        match bits {
            DIRECT_V128_HANDLE_BIT => Some(HeapReference::V128Record(index)),
            DIRECT_ENVIRONMENT_HANDLE_BITS => Some(HeapReference::EnvironmentRecord(index)),
            DIRECT_SYMBOL_HANDLE_BITS => Some(HeapReference::SymbolRecord(index)),
            DIRECT_COLLECTION_HANDLE_BITS => Some(HeapReference::CollectionRecord(index)),
            DIRECT_WASM_GC_HANDLE_BITS => Some(HeapReference::WasmGcRecord(index)),
            _ => None,
        }
    }

    #[inline(always)]
    pub(crate) fn legacy_heap_index(self) -> Option<u32> {
        match self.heap_reference()? {
            HeapReference::LegacySlot(index) => Some(index),
            HeapReference::ObjectRecord(_)
            | HeapReference::ArrayRecord(_)
            | HeapReference::FunctionRecord(_)
            | HeapReference::PromiseRecord(_)
            | HeapReference::AwaitRecord(_)
            | HeapReference::IteratorRecord(_)
            | HeapReference::StringRecord(_)
            | HeapReference::V128Record(_)
            | HeapReference::EnvironmentRecord(_)
            | HeapReference::SymbolRecord(_)
            | HeapReference::WasmGcRecord(_)
            | HeapReference::CollectionRecord(_) => None,
        }
    }

    #[inline(always)]
    pub(crate) fn direct_environment(index: u32) -> Self {
        Self(TAG_HEAP | DIRECT_ENVIRONMENT_HANDLE_BITS | u64::from(index))
    }

    #[inline(always)]
    pub(crate) fn direct_environment_index(self) -> Option<u32> {
        (self.0 & HEAP_FAMILY_MASK == TAG_HEAP | DIRECT_ENVIRONMENT_HANDLE_BITS)
            .then_some(self.0 as u32)
    }

    #[inline(always)]
    pub(crate) fn direct_symbol(index: u32) -> Self {
        Self(TAG_HEAP | DIRECT_SYMBOL_HANDLE_BITS | u64::from(index))
    }

    #[inline(always)]
    pub(crate) fn direct_symbol_index(self) -> Option<u32> {
        (self.0 & HEAP_FAMILY_MASK == TAG_HEAP | DIRECT_SYMBOL_HANDLE_BITS).then_some(self.0 as u32)
    }

    #[inline(always)]
    pub(crate) fn direct_v128_index(self) -> Option<u32> {
        (self.0 & HEAP_FAMILY_MASK == TAG_HEAP | DIRECT_V128_HANDLE_BIT).then_some(self.0 as u32)
    }

    #[inline(always)]
    pub(crate) fn direct_wasm_gc_index(self) -> Option<u32> {
        (self.0 & HEAP_FAMILY_MASK == TAG_HEAP | DIRECT_WASM_GC_HANDLE_BITS)
            .then_some(self.0 as u32)
    }

    #[inline(always)]
    pub fn direct_object_index(self) -> Option<u32> {
        // `heap_reference` as one family test: hot reads ask for this family alone.
        crate::staged::value::is_direct_object(
            &mut crate::staged::Concrete::new(std::ptr::null()),
            self.0,
        )
        .then_some(self.0 as u32)
    }

    #[inline(always)]
    pub(crate) fn direct_array_index(self) -> Option<u32> {
        crate::staged::value::is_direct_array(
            &mut crate::staged::Concrete::new(std::ptr::null()),
            self.0,
        )
        .then_some(self.0 as u32)
    }

    #[inline(always)]
    pub(crate) fn direct_iterator_index(self) -> Option<u32> {
        (self.0 & HEAP_FAMILY_MASK == TAG_HEAP | DIRECT_ITERATOR_HANDLE_BITS)
            .then_some(self.0 as u32)
    }

    #[inline(always)]
    pub(crate) fn direct_collection_index(self) -> Option<u32> {
        (self.0 & HEAP_FAMILY_MASK == TAG_HEAP | DIRECT_COLLECTION_HANDLE_BITS)
            .then_some(self.0 as u32)
    }

    #[inline(always)]
    pub fn direct_string_index(self) -> Option<u32> {
        (self.0 & HEAP_FAMILY_MASK == TAG_HEAP | DIRECT_STRING_HANDLE_BITS).then_some(self.0 as u32)
    }

    #[inline(always)]
    pub(crate) fn direct_await_index(self) -> Option<u32> {
        (self.0 & HEAP_FAMILY_MASK == TAG_HEAP | DIRECT_AWAIT_HANDLE_BITS).then_some(self.0 as u32)
    }

    #[inline(always)]
    pub(crate) fn direct_promise_index(self) -> Option<u32> {
        (self.0 & HEAP_FAMILY_MASK == TAG_HEAP | DIRECT_PROMISE_HANDLE_BIT).then_some(self.0 as u32)
    }

    #[inline(always)]
    pub(crate) fn direct_function_index(self) -> Option<u32> {
        crate::staged::value::is_direct_function(
            &mut crate::staged::Concrete::new(std::ptr::null()),
            self.0,
        )
        .then_some(self.0 as u32)
    }

    /// Whether the value names a direct record of an object family: an ordinary object,
    /// array, function, promise, iterator or collection. Every such value is an object; strings
    /// and await states, the other direct families, are not.
    #[inline(always)]
    pub(crate) fn is_direct_object_family(self) -> bool {
        self.direct_object_index().is_some()
            || self.direct_array_index().is_some()
            || self.direct_function_index().is_some()
            || self.direct_promise_index().is_some()
            || self.direct_iterator_index().is_some()
            || self.direct_collection_index().is_some()
    }
}
