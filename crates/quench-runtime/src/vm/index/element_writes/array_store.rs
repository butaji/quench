//! array index access: dense and sparse array and object element backing store helpers.

use super::*;
use crate::staged::Strictness;

impl Vm {
    /// The refusals of a store at `index` by a frozen or non-extensible object, and by an
    /// array's non-writable length. `Ok(false)` leaves the store to the element write.
    pub(super) fn settle_refused_array_store<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        index: usize,
        value: Value,
    ) -> Result<bool, JsError> {
        let Some(data) = self.heap.object(object) else {
            return Ok(false);
        };
        let existing = self.element_present(object, data, index);
        if self.integrity_refuses_store(object, existing) {
            let atom = self.index_key_atom(index);
            return self
                .set_property_with_program_mode::<S>(p, object, atom, value)
                .map(|()| true);
        }
        // An array cannot gain an index at or past a non-writable length
        // (ArrayDefineOwnProperty step 3.f), so the store fails.
        if !existing && self.index_past_read_only_length(object, index) {
            return if S::STRICT {
                Err(self.type_error(p, "array length is not writable".into()))
            } else {
                Ok(true)
            };
        }
        Ok(false)
    }

    /// The element store of an object past its refusals: a new own index that no prototype
    /// claims, or the replacement of a present dense element.
    pub(super) fn store_plain_array_element(
        &mut self,
        object: Value,
        index: usize,
        value: Value,
    ) -> bool {
        if !self.has_own_array_index(object, index)
            && self.store_validated_array_element(object, index, value)
        {
            return true;
        }
        let Some(data) = self.heap.object(object) else {
            return false;
        };
        let is_array = data.is_array();
        let one_based = is_array && data.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena);
        let Some(slot) = index.checked_sub(usize::from(one_based)) else {
            return false;
        };
        let stored = if one_based && value.is_undefined() {
            Value::DELETED
        } else {
            value
        };
        if self.dense_element_present(data, is_array, slot) {
            self.replace_dense_element(object, slot, stored);
            return true;
        }
        false
    }

    /// Whether `data` holds a present, not deleted, dense element at `slot`.
    fn dense_element_present(&self, data: &Object, is_array: bool, slot: usize) -> bool {
        data.element_at_where(is_array, slot, &self.heap.extras_arena, &self.heap.element_arena)
            .is_some_and(|present| !present.is_deleted())
    }

    /// Whether `object` holds an element at `index`: a present dense one, or a sparse entry.
    pub(super) fn element_present(&self, object: Value, data: &Object, index: usize) -> bool {
        let is_array = data.is_array();
        let dense_present = index
            .checked_sub(usize::from(is_array && data.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena)))
            .filter(|&slot| slot < data.element_len_where(is_array, &self.heap.extras_arena, &self.heap.element_arena))
            .and_then(|slot| data.element_at_where(is_array, slot, &self.heap.extras_arena, &self.heap.element_arena))
            .is_some_and(|value| !value.is_deleted());
        dense_present
            || self
                .heap
                .sparse_get(object, index)
                .is_some_and(|value| !value.is_deleted())
    }

    /// Whether a frozen object, or a non-extensible one that lacks the index, refuses a store.
    fn integrity_refuses_store(&self, object: Value, existing: bool) -> bool {
        let integrity = self.object_data(object);
        integrity.is_some_and(|object| object.is_frozen(&self.heap.extras_arena))
            || integrity.is_some_and(|object| !object.is_extensible(&self.heap.extras_arena)) && !existing
    }

    /// The stores of index `index` needing no [[Set]] step past an object's own elements:
    /// replacing a present one, appending at the dense length, or filling a hole no prototype
    /// claims (`set_index_mode`, `general_elements`); `false` before any effect.
    pub(in crate::vm) fn store_plain_element(
        &mut self,
        object: Value,
        index: usize,
        value: Value,
    ) -> bool {
        if self.store_present_element(object, index, value) {
            return true;
        }
        let Some(data) = self.heap.object(object) else {
            return false;
        };
        if data.has_indexed_descriptors(&self.heap.extras_arena) || data.is_frozen(&self.heap.extras_arena) {
            return false;
        }
        let is_array = data.is_array();
        let one_based = is_array && data.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena);
        let Some(slot) = index.checked_sub(usize::from(one_based)) else {
            return false;
        };
        if one_based && value.is_undefined() {
            return self.inherited_index_unclaimed(object, index);
        }
        if slot < data.element_len_where(is_array, &self.heap.extras_arena, &self.heap.element_arena) {
            !data.is_arguments_object(&self.heap.extras_arena)
                && self.inherited_index_unclaimed(object, index)
                && self.set_array_element(object, index, value)
        } else {
            self.append_dense_element(object, index, value)
        }
    }

    /// Replaces the present dense element `index` of plain `object` with `value`: no guest code
    /// and no allocation, so the direct helper runs it too (`family_helpers`). `false`, before any effect,
    /// where the element is absent or descriptors/integrity govern the store.
    #[inline]
    pub fn store_present_element(&mut self, object: Value, index: usize, value: Value) -> bool {
        let Some(data) = self.heap.object(object) else {
            return false;
        };
        if data.has_indexed_descriptors(&self.heap.extras_arena) || data.is_frozen(&self.heap.extras_arena) {
            return false;
        }
        let is_array = data.is_array();
        let one_based = is_array && data.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena);
        let Some(slot) = index.checked_sub(usize::from(one_based)) else {
            return false;
        };
        if !data
            .element_at_where(is_array, slot, &self.heap.extras_arena, &self.heap.element_arena)
            .is_some_and(|present| !present.is_deleted())
        {
            return false;
        }
        let stored = if one_based && value.is_undefined() {
            Value::DELETED
        } else {
            value
        };
        self.replace_dense_element(object, slot, stored);
        true
    }

    pub(in crate::vm) fn set_array_element(
        &mut self,
        object: Value,
        index: usize,
        value: Value,
    ) -> bool {
        if self.check_array_element_write(object, index).is_err() {
            return false;
        }
        self.store_validated_array_element(object, index, value)
    }

    /// Storage after either assignment checks or ValidateAndApplyPropertyDescriptor.
    /// A compatible definition can replace an accessor hole on a non-extensible
    /// object, or preserve the same value on a frozen object.
    pub(in crate::vm) fn store_validated_array_element(
        &mut self,
        object: Value,
        index: usize,
        value: Value,
    ) -> bool {
        let Some(data) = self.heap.object(object) else {
            return false;
        };
        let is_array = data.is_array();
        let one_based = is_array && data.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena);
        let Some(slot) = index.checked_sub(usize::from(one_based)) else {
            return false;
        };
        let stored = if one_based && value.is_undefined() {
            Value::DELETED
        } else {
            value
        };
        let dense_len = data.element_len_where(is_array, &self.heap.extras_arena, &self.heap.element_arena);
        if slot < dense_len {
            self.store_in_dense_range(object, index, slot, stored);
            return true;
        }
        if stored.is_deleted() {
            if self.heap.sparse_get(object, index).is_some() {
                self.heap.sparse_set(object, index, Value::DELETED);
            }
            return true;
        }
        self.store_past_dense_length(object, index, slot, stored, dense_len);
        self.sync_mapped_argument(object, index, stored);
        true
    }

    fn store_in_dense_range(&mut self, object: Value, index: usize, slot: usize, stored: Value) {
        if self
            .heap
            .array_store_mutation(object, stored)
            .is_some_and(|mut edge| edge.store_inline(slot, stored))
        {
            return;
        }
        let Some(mut edge) = self.heap.object_store_mutation(object, stored) else {
            unreachable!()
        };
        edge.write_element(slot, stored);
        self.sync_mapped_argument(object, index, stored);
    }

    /// The store at `index` at or past the dense length: a sparse entry where the object keeps
    /// its indices sparse, otherwise the dense backing grows to hold it.
    fn store_past_dense_length(
        &mut self,
        object: Value,
        index: usize,
        slot: usize,
        value: Value,
        dense_len: usize,
    ) {
        let sparse = self.array_index_uses_sparse_storage(object, slot, dense_len);
        if sparse {
            self.heap.sparse_set(object, index, value);
        } else {
            if let Some(array_object) = self.heap.array(object)
                && array_object.is_inline_elements()
                && slot < crate::staged::object_encoding::INLINE_PROPERTY_COUNT
                && self
                    .heap
                    .array_store_mutation(object, value)
                    .is_some_and(|mut edge| edge.store_inline(slot, value))
            {
                return;
            }
            let grown = self.heap.object_mutation(object).map_or(0, |mut edge| {
                let grown = edge.resize_elements(slot + 1, Value::DELETED);
                edge.write_element(slot, value);
                grown
            });
            self.heap.charge_grown_elements(grown);
        }
    }

    pub(in crate::vm) fn check_array_element_write(
        &self,
        object: Value,
        index: usize,
    ) -> Result<(), JsError> {
        let Some(data) = self.heap.object(object) else {
            return Err(JsError("element receiver is not an object".into()));
        };
        let existing = self.element_present(object, data, index);
        if self.integrity_refuses_store(object, existing) {
            return Err(JsError("cannot write sealed or frozen array".into()));
        }
        if !existing && self.index_past_read_only_length(object, index) {
            return Err(JsError("array length is not writable".into()));
        }
        Ok(())
    }
}
