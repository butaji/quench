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
            self.core.heap.array_record_base()?,
            base,
            index,
        )
    }

    /// An array's `"length"` read by a string key (`base["length"]`); `None` for any other
    /// key or base. Index-named string keys reach the integer-keyed reads instead
    /// (`canonical_index_key`).
    pub fn keyed_array_length(&self, base: Value, key: Value) -> Option<Value> {
        if self.lookup_string_atom(key)? != self.atom_state.length_atom {
            return None;
        }
        self.own_array_length(base).map(Value::length)
    }

    /// Stores `value` at `key` of `object` when that replaces a present dense element of a
    /// plain array (no indexed descriptors, not frozen) with no mapped `arguments` to mirror:
    /// one array lookup serves the guards and the write. `false` leaves the store, unobserved,
    /// to the general path.
    #[inline(always)]
    pub fn try_replace_dense_element(&mut self, object: Value, key: Value, value: Value) -> bool {
        let Some(index) = key.as_int().and_then(|index| usize::try_from(index).ok()) else {
            return false;
        };
        let Some(array) = self.core.heap.array_store_mut(object, value) else {
            return false;
        };
        if array.has_indexed_descriptors() || array.is_frozen() || array.arguments_map().is_some() {
            return false;
        }
        if !array
            .elements()
            .get(index)
            .is_some_and(|value| !value.is_deleted())
        {
            return false;
        }
        #[cfg(feature = "profile-aggregate")]
        self.core
            .profile
            .array_write_ownership(array.elements().owner_count() != 1);
        // A backing the array owns alone is written in place, which changes no backing (so
        // no array storage proof retires); a shared one is copied first.
        if !array.replace_in_place(index, value) {
            mutable_array_elements(array.elements_mut()).set(index, value);
        }
        #[cfg(feature = "profile-aggregate")]
        self.core.profile.index_set(0);
        true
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
        let Some(array) = self.core.heap.record_array(object) else {
            return false;
        };
        if !array.holds_ordinary_elements()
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
        self.core
            .heap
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
        let replaced = self.core.heap.array_record_base().is_some_and(|records| {
            crate::staged::element_rows::concrete_record_replace(records, object, index, value)
        });
        #[cfg(feature = "profile-aggregate")]
        if replaced {
            self.core.profile.index_set(0);
        }
        replaced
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
        let adds = self.core.heap.record_array(object).is_some_and(|array| {
            let elements = array.elements();
            !array.has_indexed_descriptors()
                && array.arguments_map().is_none()
                && elements.owner_count() == 1
                && (index == elements.len()
                    || elements
                        .get(index)
                        .is_some_and(|element| element.is_deleted()))
        }) && self
            .object_data(object)
            .is_some_and(|data| data.is_extensible() && !data.is_frozen())
            && self
                .property_attributes(object, PropertyKey::string(self.atom_state.length_atom))
                .is_none_or(|attributes| attributes.writable)
            && self.inherited_index_unclaimed(object, index);
        adds && self.store_validated_array_element(object, index, value)
    }

    /// Overwrites a present dense array element after every guard has passed.
    #[inline(always)]
    pub(in crate::vm) fn replace_dense_element(
        &mut self,
        object: Value,
        index: usize,
        value: Value,
    ) {
        let Some(array_object) = self.core.heap.array_store_mut(object, value) else {
            unreachable!("dense element replacement requires an array")
        };
        // Only a mapped arguments object mirrors its elements into parameter bindings.
        let mapped = array_object.arguments_map().is_some();
        let elements = array_object.elements_mut();
        #[cfg(feature = "profile-aggregate")]
        self.core
            .profile
            .array_write_ownership(elements.owner_count() != 1);
        set_dense_element(elements, index, value);
        if mapped {
            self.sync_mapped_argument(object, index, value);
        }
        #[cfg(feature = "profile-aggregate")]
        self.core.profile.index_set(0);
    }

    pub(super) fn array_index_uses_sparse_storage(
        &self,
        object: Value,
        index: usize,
        dense_length: usize,
    ) -> bool {
        self.core.heap.sparse_length(object).is_some()
            || index.saturating_sub(dense_length) > crate::heap::dense_write_gap_limit(index)
    }
}
