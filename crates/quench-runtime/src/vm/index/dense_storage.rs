//! array index access: dense storage.

use super::*;

impl Vm {
    /// `dense_array_element` of an array whose object is a record; `None` for any other base.
    #[inline(always)]
    pub fn direct_dense_element(&self, base: Value, key: Value) -> Option<Value> {
        // One unsigned compare of the word past the int tag is the tag, sign and range test.
        let index = key.int_key_offset();
        if index > i32::MAX as usize {
            return None;
        }
        crate::staged::elements::concrete_record_element(
            self.heap.array_record_base()?,
            base,
            index,
        )
    }

    /// An array's `"length"` read by a string key (`base["length"]`); `None` for any other
    /// key or base. Index-named string keys reach the integer-keyed reads instead
    /// (`canonical_index_key`).
    pub fn keyed_array_length(&self, base: Value, key: Value) -> Option<Value> {
        if self.lookup_string_atom(key)? != self.atom.length {
            return None;
        }
        self.own_array_length(base).map(Value::length)
    }

    /// Stores `value` at `key` of `object` when that replaces a present dense element of an
    /// object (no indexed descriptors, not frozen) with no mapped `arguments` to mirror: one
    /// lookup serves the guards and the write. `false` leaves the store, unobserved, to the
    /// general path.
    #[inline(always)]
    pub fn try_replace_dense_element(&mut self, object: Value, key: Value, value: Value) -> bool {
        let Some(index) = key.as_int().and_then(|index| usize::try_from(index).ok()) else {
            return false;
        };
        // An array record is its own family: its arm knows the store's home statically.
        if let Some(array) = self.heap.array_store_mut(object, value) {
            return replace_present_element::<true>(array, index, value);
        }
        self.heap
            .object_store_mut(object, value)
            .is_some_and(|data| replace_present_element::<false>(data, index, value))
    }

    /// `object[key] = value` that appends to a dense array at its length
    /// (`append_dense_element`); `false` leaves the store, unobserved, to the general path.
    pub fn try_append_dense_element(&mut self, object: Value, key: Value, value: Value) -> bool {
        key.as_int()
            .and_then(|index| usize::try_from(index).ok())
            .is_some_and(|index| self.append_dense_element(object, index, value))
    }

    /// `object[key] = value` that fills a hole of a dense array (`fill_dense_hole`); `false`
    /// leaves the store, unobserved, to the general path.
    #[inline(always)]
    pub fn try_fill_dense_hole(&mut self, object: Value, key: Value, value: Value) -> bool {
        key.as_int()
            .and_then(|index| usize::try_from(index).ok())
            .is_some_and(|index| self.fill_dense_hole(object, index, value))
    }

    /// `try_fill_dense_hole` of a record array with ordinary elements whose own backing holds
    /// a hole at a canonical int32 `key` below its length, while its chain holds no index
    /// (`chain_holds_no_index`, a held proof) and the write barrier passes `value` unlogged:
    /// OrdinarySet then defines a plain data element in the hole, one write in place. `false`
    /// changes nothing and leaves the store to the general steps.
    #[inline(always)]
    pub fn try_fill_record_hole(&mut self, object: Value, key: Value, value: Value) -> bool {
        let index = key.int_key_offset();
        if index > i32::MAX as usize {
            return false;
        }
        let Some(array) = self.heap.record_array(object) else {
            return false;
        };
        if array.is_inline_elements()
            || array.is_one_based()
            || !array.holds_ordinary_elements()
            || !array
                .elements()
                .get(index)
                .is_some_and(|element| element.is_deleted())
        {
            return false;
        }
        let proto = array.proto();
        if !self.chain_holds_no_index(proto) {
            return false;
        }
        self.heap
            .record_array_store_mut_unlogged(object, value)
            .is_some_and(|array| array.replace_in_place(index, value))
    }

    /// `try_replace_dense_element` of an array whose object is a record and whose elements no
    /// other array shares, for a value the write barrier passes without logging; `false` for
    /// any other write, so the write calls nothing. The replacement is the staged store's dense
    /// arm (`element_rows::concrete_record_replace`), whose ownership, integrity and extras
    /// proofs every tier shares.
    #[inline(always)]
    pub fn try_replace_record_element(&mut self, object: Value, key: Value, value: Value) -> bool {
        let Some(index) = key.as_int().and_then(|index| usize::try_from(index).ok()) else {
            return false;
        };
        if self
            .heap
            .record_array_store_mut_unlogged(object, value)
            .is_none()
        {
            return false;
        }
        self.heap.array_record_base().is_some_and(|records| {
            crate::staged::element_rows::concrete_record_replace(records, object, index, value)
        })
    }

    /// The lane's store of `value` at an index a record array does not hold, as [[Set]] adds
    /// it: a hole inside its dense elements, or the index just past them, where the array may
    /// gain the index (extensible, nothing indexed on its own or held by its chain,
    /// `inherited_index_unclaimed`, a writable length) and owns its elements, so the store
    /// runs no guest code; anything else changes nothing. Growing the elements charges the
    /// heap, whose collection waits for a safepoint.
    pub fn try_add_record_element(&mut self, object: Value, key: Value, value: Value) -> bool {
        let Some(index) = key.as_int().and_then(|index| usize::try_from(index).ok()) else {
            return false;
        };
        self.record_element_addable(object, index)
            && self.store_validated_array_element(object, index, value)
    }

    fn record_element_addable(&self, object: Value, index: usize) -> bool {
        self.heap.record_array(object).is_some_and(|array| {
            let Some(elements) = array.elements_if_backed() else {
                return false;
            };
            !elements.is_one_based()
                && !array.has_indexed_descriptors()
                && array.arguments_map().is_none()
                && elements.owner_count() == 1
                && (index == elements.len()
                    || elements.get(index).is_some_and(|element| element.is_deleted()))
        }) && self
            .object_data(object)
            .is_some_and(|data| data.is_extensible() && !data.is_frozen())
            && self
                .property_attributes(object, PropertyKey::string(self.atom.length))
                .is_none_or(|attributes| attributes.writable)
            && self.inherited_index_unclaimed(object, index)
    }

    /// Overwrites a present dense array element after every guard has passed.
    #[inline(always)]
    pub(in crate::vm) fn replace_dense_element(
        &mut self,
        object: Value,
        index: usize,
        value: Value,
    ) {
        if let Some(array) = self.heap.array_store_mut(object, value) {
            if !array.replace_element_in_place_where(true, index, value) {
                array.announce_shrinking();
                mutable_array_elements(array.elements_raw_mut_where(true)).set(index, value);
            }
            return;
        }
        let Some(data) = self.heap.object_store_mut(object, value) else {
            unreachable!("dense element replacement requires an object")
        };
        // Only a mapped arguments object mirrors its elements into parameter bindings.
        let mapped = data.arguments_map().is_some();
        if !data.replace_element_in_place_where(false, index, value) {
            data.announce_shrinking();
            mutable_array_elements(data.elements_raw_mut_where(false)).set(index, value);
        }
        if mapped {
            self.sync_mapped_argument(object, index, value);
        }
    }

    pub(super) fn array_index_uses_sparse_storage(
        &self,
        object: Value,
        index: usize,
        dense_length: usize,
    ) -> bool {
        self.heap.sparse_length(object).is_some()
            || index.saturating_sub(dense_length) > crate::heap::dense_write_gap_limit(index)
    }
}

/// Replaces the present dense element at `index` of `data`, an array's object when `ARRAY`
/// (`Object::elements_where`), where no indexed descriptor, freeze or mapped `arguments`
/// observes it; `false` changes nothing.
#[inline(always)]
fn replace_present_element<const ARRAY: bool>(
    data: &mut crate::heap::Object,
    index: usize,
    value: Value,
) -> bool {
    if data.has_indexed_descriptors() || data.is_frozen() || data.arguments_map().is_some() {
        return false;
    }
    let (slot, stored) = if ARRAY && data.is_one_based_array() {
        let Some(slot) = index.checked_sub(1) else {
            return false;
        };
        let stored = if value.is_undefined() {
            Value::DELETED
        } else {
            value
        };
        (slot, stored)
    } else {
        (index, value)
    };
    if !data
        .element_at_where(ARRAY, slot)
        .is_some_and(|present| !present.is_deleted())
    {
        return false;
    }
    // A backing the object owns alone is written in place, which changes no backing (so no
    // array storage proof retires); a shared one is copied first.
    if !data.replace_element_in_place_where(ARRAY, slot, stored) {
        data.announce_shrinking();
        mutable_array_elements(data.elements_raw_mut_where(ARRAY)).set(slot, stored);
    }
    true
}
