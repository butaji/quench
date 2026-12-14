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
        if let Some(mut array) = self.heap.array_store_mutation(object, value) {
            return array.replace_present_element::<true>(index, value);
        }
        self.heap
            .object_store_mutation(object, value)
            .is_some_and(|mut data| data.replace_present_element::<false>(index, value))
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
            || array.is_one_based(self.heap.extras_arena(), self.heap.element_arena())
            || !array.holds_ordinary_elements(self.heap.extras_arena())
            || !array
                .elements(self.heap.extras_arena())
                .get(self.heap.element_arena(), index)
                .is_some_and(|element| element.is_deleted())
        {
            return false;
        }
        let proto = array.proto();
        if !self.chain_holds_no_index(proto) {
            return false;
        }
        self.heap
            .unlogged_array_mut(object, value)
            .is_some_and(|(array, extras, arena)| array.replace_in_place(index, value, extras, arena))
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

    /// Overwrites a present dense array element after every guard has passed.
    #[inline(always)]
    pub(in crate::vm) fn replace_dense_element(
        &mut self,
        object: Value,
        index: usize,
        value: Value,
    ) {
        if let Some(mut array) = self.heap.array_store_mutation(object, value) {
            array.replace_dense_element::<true>(index, value);
            return;
        }
        // Only a mapped arguments object mirrors its elements into parameter bindings.
        let mapped = self
            .heap
            .object(object)
            .is_some_and(|_| self.heap.object_arguments_map(object).is_some());
        let Some(mut data) = self.heap.object_store_mutation(object, value) else {
            unreachable!("dense element replacement requires an object")
        };
        data.replace_dense_element::<false>(index, value);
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
