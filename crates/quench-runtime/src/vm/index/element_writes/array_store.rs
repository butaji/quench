//! array index access: dense and sparse array backing store helpers.

use super::*;

impl Vm {
    /// The refusals of a store at `index` by a frozen or non-extensible array, and by a
    /// non-writable length. `Ok(false)` leaves the store to the element write.
    pub(super) fn settle_refused_array_store(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        index: usize,
        value: Value,
        strict: bool,
    ) -> Result<bool, JsError> {
        let Some(array_object) = self.heap.array(object) else {
            return Ok(false);
        };
        let existing = self.element_present(object, array_object, index);
        if self.integrity_refuses_store(object, existing) {
            let atom = self.index_key_atom(index);
            return self
                .set_property_with_program_mode(p, object, atom, value, strict)
                .map(|()| true);
        }
        // An array cannot gain an index at or past a non-writable length
        // (ArrayDefineOwnProperty step 3.f), so the store fails.
        if !existing
            && self
                .own_array_length(object)
                .is_some_and(|length| index >= length + array_object.origin())
            && self
                .property_attributes(object, PropertyKey::string(self.atom.length))
                .is_some_and(|attributes| !attributes.writable)
        {
            return if strict {
                Err(self.type_error(p, "array length is not writable".into()))
            } else {
                Ok(true)
            };
        }
        Ok(false)
    }

    /// The element store of an array past its refusals: a new own index that no prototype
    /// claims, or the replacement of a present dense element.
    pub(super) fn store_plain_array_element(&mut self, object: Value, index: usize, value: Value) -> bool {
        let Some(array) = self.heap.array(object) else {
            return false;
        };
        let Some(slot) = index.checked_sub(array.origin()) else {
            return false;
        };
        if !self.has_own_array_index(object, index) && self.set_array_element(object, index, value)
        {
            return true;
        }
        let Some(array) = self.heap.array(object) else {
            return false;
        };
        let stored = if array.is_one_based() && value.is_undefined() {
            Value::DELETED
        } else {
            value
        };
        let replaces = array
            .element_at(slot)
            .is_some_and(|present| !present.is_deleted());
        if replaces {
            self.replace_dense_element(object, slot, stored);
            return true;
        }
        false
    }

    /// Whether `object` holds an element at `index`: a present dense one, or a sparse entry.
    pub(super) fn element_present(
        &self,
        object: Value,
        array_object: &crate::heap::ArrayObject,
        index: usize,
    ) -> bool {
        let dense_present = index
            .checked_sub(array_object.origin())
            .filter(|&slot| slot < array_object.element_len())
            .and_then(|slot| array_object.element_at(slot))
            .is_some_and(|value| !value.is_deleted());
        dense_present
            || self
                .heap
                .sparse_get(object, index)
                .is_some_and(|value| !value.is_deleted())
    }

    /// Whether a frozen array, or a non-extensible one that lacks the index, refuses a store.
    fn integrity_refuses_store(&self, object: Value, existing: bool) -> bool {
        let integrity = self.object_data(object);
        integrity.is_some_and(Object::is_frozen)
            || integrity.is_some_and(|object| !object.is_extensible()) && !existing
    }

    /// The stores of index `index` needing no [[Set]] step past a plain array's own elements:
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
        let Some(data) = self.heap.array(object) else {
            return false;
        };
        if data.has_indexed_descriptors() || data.is_frozen() {
            return false;
        }
        let one_based = data.is_one_based();
        let Some(slot) = index.checked_sub(usize::from(one_based)) else {
            return false;
        };
        if one_based && value.is_undefined() {
            return self.inherited_index_unclaimed(object, index);
        }
        let in_dense = if data.is_inline_elements() {
            slot < data.element_len()
        } else {
            slot < data.elements().len()
        };
        if in_dense {
            !data.is_arguments_object()
                && self.inherited_index_unclaimed(object, index)
                && self.set_array_element(object, index, value)
        } else {
            self.append_dense_element(object, index, value)
        }
    }

    /// Replaces the present dense element `index` of the plain array `object` with `value`: no guest code
    /// and no allocation, so the direct helper runs it too (`family_helpers`). `false`, before any effect,
    /// where the element is absent or the array's descriptors or integrity govern the store.
    #[inline]
    pub fn store_present_element(&mut self, object: Value, index: usize, value: Value) -> bool {
        let Some(data) = self.heap.array(object) else {
            return false;
        };
        if data.has_indexed_descriptors() || data.is_frozen() {
            return false;
        }
        let one_based = data.is_one_based();
        let Some(slot) = index.checked_sub(usize::from(one_based)) else {
            return false;
        };
        if !data
            .element_at(slot)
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
    /// array, or preserve the same value on a frozen array.
    pub(in crate::vm) fn store_validated_array_element(
        &mut self,
        object: Value,
        index: usize,
        value: Value,
    ) -> bool {
        let Some(array_object) = self.heap.array(object) else {
            return false;
        };
        let one_based = array_object.is_one_based();
        let Some(slot) = index.checked_sub(usize::from(one_based)) else {
            return false;
        };
        let stored = if one_based && value.is_undefined() {
            Value::DELETED
        } else {
            value
        };
        let dense_len = array_object.element_len();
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
        if let Some(array_object) = self.heap.array_store_mut(object, stored)
            && array_object.try_store_inline(slot, stored)
        {
            return;
        }
        let Some(array_object) = self.heap.array_store_mut(object, stored) else {
            unreachable!()
        };
        let elements = array_object.elements_mut();
        #[cfg(feature = "profile-aggregate")]
        self.profile
            .array_write_ownership(elements.owner_count() != 1);
        set_dense_element(elements, slot, stored);
        self.sync_mapped_argument(object, index, stored);
    }

    /// The store at `index` at or past the dense length: a sparse entry where the array keeps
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
                && let Some(array_object) = self.heap.array_store_mut(object, value)
                && array_object.try_store_inline(slot, value)
            {
                return;
            }
            #[cfg(feature = "profile-aggregate")]
            if let Some(array_object) = self.heap.array(object)
                && let Some(elements) = array_object.elements_if_backed()
            {
                self.profile
                    .array_write_ownership(elements.owner_count() != 1);
            }
            self.heap.grow_array_elements(object, |elements| {
                elements.resize(slot + 1, Value::DELETED);
                elements.set(slot, value);
            });
        }
    }

    pub(in crate::vm) fn check_array_element_write(
        &self,
        object: Value,
        index: usize,
    ) -> Result<(), JsError> {
        let Some(array_object) = self.heap.array(object) else {
            return Err(JsError("array receiver is not array".into()));
        };
        let existing = self.element_present(object, array_object, index);
        if self.integrity_refuses_store(object, existing) {
            return Err(JsError("cannot write sealed or frozen array".into()));
        }
        Ok(())
    }
}
