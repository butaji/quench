//! array index access: element writes.

use super::*;

impl Vm {
    pub fn set_index_mode(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        value: Value,
        strict: bool,
    ) -> Result<(), JsError> {
        if object.is_null() || object.is_undefined() {
            let property = self.detail_string(key);
            return Err(self.nullish_assignment_error(p, object, &property));
        }
        if let Some(index) = self.array_index_key(key) {
            let index = index as usize;
            if self.store_plain_element(object, index, value) {
                return Ok(());
            }
            // A typed array's integer-indexed [[Set]] is TypedArraySetElement: its indices
            // carry no descriptors, accessors or integrity state for the checks below.
            if self.typed_array_set(p, object, index, value)? {
                return Ok(());
            }
            if let Some((atom, attributes)) = self.array_descriptor_entry(object, index)
                && attributes.accessor
            {
                if strict && attributes.setter.is_none() {
                    return Err(self.type_error(p, "array index has no setter".into()));
                }
                return self.set_property_with_program(p, object, atom, value);
            }
            // An index the array does not hold is OrdinarySet's to answer whenever a prototype
            // claims it.
            if self.heap.array(object).is_some()
                && !self.has_own_array_index(object, index)
                && !self.inherited_index_unclaimed(object, index)
            {
                let atom = self.index_key_atom(index);
                return self.set_property_with_program_mode(p, object, atom, value, strict);
            }
            if self
                .array_descriptor(object, index)
                .is_some_and(|attributes| !attributes.writable)
            {
                return if strict {
                    Err(self.type_error(p, "array index is not writable".into()))
                } else {
                    Ok(())
                };
            }
            if let Some(array_object) = self.heap.array(object) {
                let elements = array_object.elements();
                let existing = index < elements.len()
                    && elements.get(index).is_some_and(|value| !value.is_deleted())
                    || self
                        .heap
                        .sparse_get(object, index)
                        .is_some_and(|value| !value.is_deleted());
                let integrity = self.object_data(object);
                if integrity.is_some_and(Object::is_frozen)
                    || integrity.is_some_and(|object| !object.is_extensible()) && !existing
                {
                    let atom = self.index_key_atom(index);
                    return self.set_property_with_program_mode(p, object, atom, value, strict);
                }
                // An array cannot gain an index at or past a non-writable length
                // (ArrayDefineOwnProperty step 3.f), so the store fails.
                if !existing
                    && self
                        .own_array_length(object)
                        .is_some_and(|length| index >= length)
                    && self
                        .property_attributes(object, PropertyKey::string(self.length_atom))
                        .is_some_and(|attributes| !attributes.writable)
                {
                    return if strict {
                        Err(self.type_error(p, "array length is not writable".into()))
                    } else {
                        Ok(())
                    };
                }
            }
            if self.heap.array(object).is_some()
                && !self.has_own_array_index(object, index)
                && self.set_array_element(object, index, value)
            {
                return Ok(());
            }
            let replaces = self.heap.array_elements(object).is_some_and(|elements| {
                elements.get(index).is_some_and(|value| !value.is_deleted())
            });
            if replaces {
                self.replace_dense_element(object, index, value);
                return Ok(());
            }
        }
        // A symbol or an existing non-index name that the plain chain walk decides, as the
        // lane stores it: no guest code runs and nothing fails before the slow path would.
        if self.try_plain_symbol_set(object, key, value)
            || self.try_plain_string_key_set(object, key, value)
        {
            return Ok(());
        }
        self.set_index_slow(p, object, key, value, strict)
    }

    #[inline(never)]
    pub(super) fn set_index_slow(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        value: Value,
        strict: bool,
    ) -> Result<(), JsError> {
        let key = if self.heap.is_string(key) || self.heap.is_symbol(key) {
            key
        } else {
            self.to_property_key(p, key)?
        };
        if self.heap.is_symbol(key) {
            let succeeded =
                self.set_symbol_property_with_receiver(p, object, key, value, object)?;
            return if succeeded || !strict {
                Ok(())
            } else {
                Err(self.type_error(p, "cannot assign symbol property".into()))
            };
        }
        if self.heap.array(object).is_some() && self.prototype_chain_contains_proxy(object) {
            let key = self.coerce_js_string(p, key)?;
            let atom = self.intern_js_atom(&key);
            return self.set_property_with_program(p, object, atom, value);
        }

        let key_value = key;
        let key = self.coerce_js_string(p, key)?;
        if let Some(index) = super::super::object_static::array_index(key.host_string())
            && self.heap.array(object).is_some()
            && !self.has_own_array_index(object, index as usize)
            && !self.inherited_index_unclaimed(object, index as usize)
        {
            let atom = self.intern_js_atom(&key);
            return self.set_property_with_program_mode(p, object, atom, value, strict);
        }
        if let Some(index) = super::super::object_static::array_index(key.host_string())
            && self.heap.array(object).is_some()
        {
            if self
                .array_descriptor(object, index as usize)
                .is_some_and(|attributes| attributes.accessor)
            {
                if strict
                    && self
                        .array_descriptor(object, index as usize)
                        .is_some_and(|attributes| attributes.setter.is_none())
                {
                    return Err(self.type_error(p, "array index has no setter".into()));
                }
                let atom = self.intern_js_atom(&key);
                return self.set_property_with_program(p, object, atom, value);
            }
            if self
                .array_descriptor(object, index as usize)
                .is_some_and(|attributes| !attributes.writable)
            {
                return if strict {
                    Err(self.type_error(p, "array index is not writable".into()))
                } else {
                    Ok(())
                };
            }
            if self.set_array_element(object, index as usize, value) {
                return Ok(());
            }
        }
        let atom = match self.string_key_atom(key_value) {
            Some(atom) => atom,
            None => self.intern_js_atom(&key),
        };
        self.set_property_with_program_mode(p, object, atom, value, strict)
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
        match data.elements().get(index) {
            Some(_) => {
                !data.is_arguments_object()
                    && self.inherited_index_unclaimed(object, index)
                    && self.set_array_element(object, index, value)
            }
            None => self.append_dense_element(object, index, value),
        }
    }

    /// Replaces the present dense element `index` of the plain array `object` with `value`: no guest code
    /// and no allocation, so the direct helper runs it too (`family_helpers`). `false`, before any effect,
    /// where the element is absent or the array's descriptors or integrity govern the store.
    #[inline(always)]
    pub fn store_present_element(&mut self, object: Value, index: usize, value: Value) -> bool {
        let Some(data) = self.heap.array(object) else {
            return false;
        };
        if data.has_indexed_descriptors() || data.is_frozen() {
            return false;
        }
        if !data
            .elements()
            .get(index)
            .is_some_and(|present| !present.is_deleted())
        {
            return false;
        }
        self.replace_dense_element(object, index, value);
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
        let elements = array_object.elements();
        let dense_len = elements.len();
        if index < dense_len {
            let Some(array_object) = self.heap.array_store_mut(object, value) else {
                unreachable!()
            };
            let elements = array_object.elements_mut();
            #[cfg(feature = "profile-aggregate")]
            self.profile
                .array_write_ownership(elements.owner_count() != 1);
            set_dense_element(elements, index, value);
            self.sync_mapped_argument(object, index, value);
            return true;
        }
        let sparse = self.array_index_uses_sparse_storage(object, index, dense_len);
        if sparse {
            self.heap.sparse_set(object, index, value);
        } else {
            #[cfg(feature = "profile-aggregate")]
            if let Some(array_object) = self.heap.array(object) {
                self.profile
                    .array_write_ownership(array_object.elements().owner_count() != 1);
            }
            self.heap.grow_array_elements(object, |elements| {
                elements.resize(index + 1, Value::DELETED);
                elements.set(index, value);
            });
        }
        self.sync_mapped_argument(object, index, value);
        true
    }

    pub(in crate::vm) fn check_array_element_write(
        &self,
        object: Value,
        index: usize,
    ) -> Result<(), JsError> {
        let Some(array_object) = self.heap.array(object) else {
            return Err(JsError("array receiver is not array".into()));
        };
        let elements = array_object.elements();
        let existing = index < elements.len()
            && elements.get(index).is_some_and(|value| !value.is_deleted())
            || self
                .heap
                .sparse_get(object, index)
                .is_some_and(|value| !value.is_deleted());
        let integrity = self.object_data(object);
        if integrity.is_some_and(Object::is_frozen)
            || integrity.is_some_and(|object| !object.is_extensible()) && !existing
        {
            return Err(JsError("cannot write sealed or frozen array".into()));
        }
        Ok(())
    }
}
