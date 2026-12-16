//! Inline property slots: packed narrow payload words, inline values, and the plain inline trace.

use super::*;

impl Object {

    /// The payload word of inline `values`, when each has a narrow form.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn pack_inline(values: [Value; INLINE_PROPERTY_COUNT]) -> Option<u64> {
        let mut word = 0;
        for (slot, value) in values.into_iter().enumerate() {
            word |= u64::from(value.to_narrow_reference()?) << (slot as u32 * u32::BITS);
        }
        Some(word)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn unpack_inline(word: u64) -> [Value; INLINE_PROPERTY_COUNT] {
        std::array::from_fn(|slot| Value::from_narrow((word >> (slot as u32 * u32::BITS)) as u32))
    }

    /// An object of `proto` and inline `shape` holding `values`, at most the inline slots and
    /// `undefined` past them; `None` when a value has no narrow form.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn with_inline_values(proto: Value, shape: ShapeId, values: &[Value]) -> Option<Self> {
        debug_assert!(values.len() <= INLINE_PROPERTY_COUNT);
        // A loop over the fixed bound unrolls to element moves, where one over `values`
        // becomes a `memcpy` call.
        let inline =
            std::array::from_fn(|slot| values.get(slot).copied().unwrap_or(Value::UNDEFINED));
        let payload = Self::pack_inline(inline)?;
        // `initialize_properties` of inline storage on a fresh object, which leaves the payload
        // word alone, written out: the object has no exotic access to keep.
        let (start, auxiliary) = ValueVec::inline_property_storage(shape).into_parts();
        let meta =
            Self::encode_proto(proto) | (start & VALUE_VEC_INTEGRITY_BITS) | OBJECT_INLINE_STORAGE;
        // Inline and no extras: its storage form (`storage_form`).
        let auxiliary = auxiliary | crate::value_vec::INLINE_FORM;
        Some(Self::from_header(meta, auxiliary, payload))
    }

    /// Whether inline `values` fit the payload word without moving into extras.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn inline_values_narrow(values: &[Value]) -> bool {
        values.iter().all(|value| value.to_narrow().is_some())
    }

    /// The inline property slots, wherever they live.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn inline_values(&self, extras: &impl ExtrasRead) -> [Value; INLINE_PROPERTY_COUNT] {
        match self.extras(extras) {
            Some(record) => record.inline_properties,
            None => Self::unpack_inline(self.payload),
        }
    }

    /// Stores `values` in the inline slots as one payload word, when the object keeps them
    /// there (inline storage, no extras) and each has a narrow form; `false` otherwise,
    /// changing nothing.
    pub(crate) fn store_packed_inline_values(
        &mut self,
        extras: &impl ExtrasRead,
        values: [Value; INLINE_PROPERTY_COUNT],
    ) -> bool {
        if !self.properties(extras).has_inline_property_storage() || self.has_extras() {
            return false;
        }
        match Self::pack_inline(values) {
            Some(word) => {
                self.payload = word;
                true
            }
            None => false,
        }
    }

    pub(in crate::heap::cell) fn store_inline_values(
        &mut self,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
        values: [Value; INLINE_PROPERTY_COUNT],
    ) {
        // An array keeps no inline storage (`Heap::initialize_object_properties`).
        debug_assert!(!self.is_array());
        if let Some(record) = self.extras_mut_existing(extras) {
            record.inline_properties = values;
        } else if let Some(word) = Self::pack_inline(values) {
            self.payload = word;
        } else {
            self.extras_mut(extras, elements).inline_properties = values;
        }
    }

    #[quench_macros::test_visible]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn inline_properties(
        &self,
        extras: &impl ExtrasRead,
    ) -> Option<[Value; INLINE_PROPERTY_COUNT]> {
        (self.meta() & (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) == OBJECT_INLINE_STORAGE)
            .then(|| self.inline_values(extras))
    }

    /// What a mark visit needs of an object that stores its properties inline and has no
    /// extras: its prototype link and its inline values' narrow forms, first slot first. Such
    /// an object holds no extras roots and was never used as a prototype (both live in
    /// extras), so its visit is its prototype, its shape's roots and these values. `None`
    /// for any other object.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn plain_inline_trace(&self) -> Option<(ProtoLink, [u32; INLINE_PROPERTY_COUNT])> {
        let meta = self.meta();
        if meta & (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) != OBJECT_INLINE_STORAGE
            || self.payload & EXTRAS_TAG_MASK == EXTRAS_TAG
        {
            return None;
        }
        Some((
            ProtoLink(meta & PROTO_INDEX_BITS),
            Self::unpack_narrow(self.payload),
        ))
    }

    /// The narrow inline values of a payload word that holds them (`unpack_inline`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn unpack_narrow(word: u64) -> [u32; INLINE_PROPERTY_COUNT] {
        std::array::from_fn(|slot| (word >> (slot as u32 * u32::BITS)) as u32)
    }

    /// The inline property at `slot`, when the object stores its properties inline.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn inline_property(&self, extras: &impl ExtrasRead, slot: usize) -> Option<Value> {
        if self.meta() & (OBJECT_INLINE_STORAGE | OBJECT_ARRAY) != OBJECT_INLINE_STORAGE {
            return None;
        }
        debug_assert!(slot < INLINE_PROPERTY_COUNT);
        Some(match self.extras(extras) {
            Some(record) => record.inline_properties[slot],
            None => Value::from_narrow(self.payload_narrow(slot)),
        })
    }

}
