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
        if let Some(index) = self.array_index_key(key)
            && self.set_array_index(p, object, index as usize, value, strict)?
        {
            return Ok(());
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

    /// The store at array index `index`: `Ok(true)` once settled, `Ok(false)` where no element,
    /// descriptor or refusal decides it and the key falls to `set_index_slow`.
    fn set_array_index(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        index: usize,
        value: Value,
        strict: bool,
    ) -> Result<bool, JsError> {
        if self.store_plain_element(object, index, value) {
            return Ok(true);
        }
        // A typed array's integer-indexed [[Set]] is TypedArraySetElement: its indices
        // carry no descriptors, accessors or integrity state for the checks below.
        if self.typed_array_set(p, object, index, value)? {
            return Ok(true);
        }
        // A String wrapper, a module namespace or a proxy answers its indices outside the element store.
        if !self.is_element_store_owner(object) {
            return Ok(false);
        }
        if self.set_described_index(p, object, index, value, strict)?
            || self.settle_refused_array_store(p, object, index, value, strict)?
        {
            return Ok(true);
        }
        Ok(self.store_plain_array_element(object, index, value))
    }

    /// The store at `index` that an own accessor, a claiming prototype or a non-writable element
    /// decides. `Ok(false)` when the element's own descriptors say nothing about it.
    fn set_described_index(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        index: usize,
        value: Value,
        strict: bool,
    ) -> Result<bool, JsError> {
        if let Some((atom, attributes)) = self.array_descriptor_entry(object, index)
            && attributes.accessor
        {
            if strict && attributes.setter.is_none() {
                return Err(self.type_error(p, "array index has no setter".into()));
            }
            return self
                .set_property_with_program(p, object, atom, value)
                .map(|()| true);
        }
        // An index the array does not hold is OrdinarySet's to answer whenever a prototype
        // claims it.
        if self.is_unclaimed_array_index(object, index) {
            let atom = self.index_key_atom(index);
            return self
                .set_property_with_program_mode(p, object, atom, value, strict)
                .map(|()| true);
        }
        if self
            .array_descriptor(object, index)
            .is_some_and(|attributes| !attributes.writable)
        {
            return self.refuse_non_writable_index(p, strict);
        }
        Ok(false)
    }

    /// Whether `object` keeps its indices in its indexed store (`Object::owns_indexed_store`).
    pub(in crate::vm) fn is_element_store_owner(&self, object: Value) -> bool {
        self.heap.object(object).is_some_and(Object::owns_indexed_store)
    }

    /// Whether `object` holds any index key (`Object::holds_index_keys`): its shape then lists
    /// only its other keys, so a walk of the shape alone declines.
    pub(in crate::vm) fn holds_index_keys(&self, object: Value) -> bool {
        self.heap.object(object).is_some_and(Object::holds_index_keys)
    }

    /// An index the object does not hold but a prototype claims: the store is OrdinarySet's to
    /// answer, through the named [[Set]].
    fn is_unclaimed_array_index(&self, object: Value, index: usize) -> bool {
        self.heap.object(object).is_some()
            && !self.has_own_array_index(object, index)
            && !self.inherited_index_unclaimed(object, index)
    }

    /// The refusals of a store at `index` by a frozen or non-extensible object, and by an
    /// array's non-writable length. `Ok(false)` leaves the store to the element write.
    fn settle_refused_array_store(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        index: usize,
        value: Value,
        strict: bool,
    ) -> Result<bool, JsError> {
        let Some(data) = self.heap.object(object) else {
            return Ok(false);
        };
        let existing = self.element_present(object, data.elements(), index);
        if self.integrity_refuses_store(object, existing) {
            let atom = self.index_key_atom(index);
            return self
                .set_property_with_program_mode(p, object, atom, value, strict)
                .map(|()| true);
        }
        // An array cannot gain an index at or past a non-writable length
        // (ArrayDefineOwnProperty step 3.f), so the store fails.
        if !existing
            && self.heap.array(object).is_some()
            && self
                .own_array_length(object)
                .is_some_and(|length| index >= length)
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

    /// The element store of an object past its refusals: a new own index that no prototype
    /// claims, or the replacement of a present dense element.
    fn store_plain_array_element(&mut self, object: Value, index: usize, value: Value) -> bool {
        if self.heap.object(object).is_some()
            && !self.has_own_array_index(object, index)
            && self.set_array_element(object, index, value)
        {
            return true;
        }
        let replaces = self
            .heap
            .indexed_elements(object)
            .is_some_and(|elements| elements.get(index).is_some_and(|value| !value.is_deleted()));
        if replaces {
            self.replace_dense_element(object, index, value);
            return true;
        }
        false
    }

    /// Whether `object` holds an element at `index`: a present dense one, or a sparse entry.
    fn element_present(
        &self,
        object: Value,
        elements: &crate::heap::ArrayElements,
        index: usize,
    ) -> bool {
        index < elements.len() && elements.get(index).is_some_and(|value| !value.is_deleted())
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
            return self.set_symbol_key(p, object, key, value, strict);
        }
        self.set_string_key(p, object, key, value, strict)
    }

    fn set_symbol_key(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        value: Value,
        strict: bool,
    ) -> Result<(), JsError> {
        let succeeded = self.set_symbol_property_with_receiver(p, object, key, value, object)?;
        if succeeded || !strict {
            Ok(())
        } else {
            Err(self.type_error(p, "cannot assign symbol property".into()))
        }
    }

    /// The [[Set]] of a string key of `set_index_slow`: an array index named by the key first,
    /// then the named property.
    fn set_string_key(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key_value: Value,
        value: Value,
        strict: bool,
    ) -> Result<(), JsError> {
        let key = self.coerce_js_string(p, key_value)?;
        if self.is_element_store_owner(object) && self.prototype_chain_contains_proxy(object) {
            let atom = self.intern_js_atom(&key);
            return self.set_property_with_program_mode(p, object, atom, value, strict);
        }
        if let Some(index) = super::super::object_static::array_index(key.host_string())
            && self.is_element_store_owner(object)
            && self.set_array_index_string_key(p, object, index as usize, &key, value, strict)?
        {
            return Ok(());
        }
        let atom = match self.string_key_atom(key_value) {
            Some(atom) => atom,
            None => self.intern_js_atom(&key),
        };
        self.set_property_with_program_mode(p, object, atom, value, strict)
    }

    /// The store of an array index named by a string key: an unclaimed index goes to
    /// OrdinarySet, an accessor to its setter, a non-writable element is refused, and the
    /// element store settles the rest. `Ok(false)` leaves the key to the named-property store.
    fn set_array_index_string_key(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        index: usize,
        key: &JsString,
        value: Value,
        strict: bool,
    ) -> Result<bool, JsError> {
        if self.is_unclaimed_array_index(object, index) {
            let atom = self.intern_js_atom(key);
            return self
                .set_property_with_program_mode(p, object, atom, value, strict)
                .map(|()| true);
        }
        if self
            .array_descriptor(object, index)
            .is_some_and(|attributes| attributes.accessor)
        {
            return self
                .set_accessor_index_by_key(p, object, index, key, value, strict)
                .map(|()| true);
        }
        if self
            .array_descriptor(object, index)
            .is_some_and(|attributes| !attributes.writable)
        {
            return self.refuse_non_writable_index(p, strict);
        }
        Ok(self.set_array_element(object, index, value))
    }

    /// The [[Set]] of an accessor index named by `key`: strict mode refuses one without a setter.
    fn set_accessor_index_by_key(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        index: usize,
        key: &JsString,
        value: Value,
        strict: bool,
    ) -> Result<(), JsError> {
        if strict
            && self
                .array_descriptor(object, index)
                .is_some_and(|attributes| attributes.setter.is_none())
        {
            return Err(self.type_error(p, "array index has no setter".into()));
        }
        let atom = self.intern_js_atom(key);
        self.set_property_with_program(p, object, atom, value)
    }

    /// A store to a non-writable array element: strict mode throws, otherwise the store is skipped.
    fn refuse_non_writable_index(
        &mut self,
        p: &ResidualProgram,
        strict: bool,
    ) -> Result<bool, JsError> {
        if strict {
            Err(self.type_error(p, "array index is not writable".into()))
        } else {
            Ok(true)
        }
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
        let Some(data) = self.heap.object(object) else {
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
        let Some(data) = self.heap.object(object) else {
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
        let Some(data) = self.heap.object(object) else {
            return false;
        };
        let dense_len = data.elements().len();
        if index < dense_len {
            let Some(data) = self.heap.object_store_mut(object, value) else {
                unreachable!()
            };
            let elements = data.elements_mut();
            set_dense_element(elements, index, value);
            self.sync_mapped_argument(object, index, value);
            return true;
        }
        self.store_past_dense_length(object, index, value, dense_len);
        self.sync_mapped_argument(object, index, value);
        true
    }

    /// The store at `index` at or past the dense length: a sparse entry where the array keeps
    /// its indices sparse, otherwise the dense backing grows to hold it.
    fn store_past_dense_length(
        &mut self,
        object: Value,
        index: usize,
        value: Value,
        dense_len: usize,
    ) {
        let sparse = self.array_index_uses_sparse_storage(object, index, dense_len);
        if sparse {
            self.heap.sparse_set(object, index, value);
        } else {
            self.heap.grow_elements(object, |elements| {
                elements.resize(index + 1, Value::DELETED);
                elements.set(index, value);
            });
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
        let existing = self.element_present(object, data.elements(), index);
        if self.integrity_refuses_store(object, existing) {
            return Err(JsError("cannot write sealed or frozen array".into()));
        }
        Ok(())
    }
}
