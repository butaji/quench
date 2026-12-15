//! array index access: element writes.

use super::*;

mod array_store;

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
        if p.key_rule == crate::bytecode::KeyRule::TypedValue {
            if self.try_replace_dense_element(object, key, value) {
                return Ok(());
            }
            return self.typed_index_write(p, object, key, value);
        }
        if let Some(index) = self.array_index_key_for(key, p.key_rule)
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
        if self.heap.array(object).is_some_and(|array| {
            index < array.origin(&self.heap.extras_arena, &self.heap.element_arena)
                || (self.has_metatable(array)
                    && self
                        .raw_meta_hook(object, super::MetaHook::NewIndex)
                        .is_some()
                    && !self.element_present(object, array, index))
        }) {
            return Ok(false);
        }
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
                return Err(self.expected_error(p, Expected::ArrayIndexHasNoSetter));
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
        self.heap.object(object).is_some_and(|object| object.owns_indexed_store(self.heap.extras_arena()))
    }

    /// Whether `object` holds any index key (`Object::holds_index_keys`): its shape then lists
    /// only its other keys, so a walk of the shape alone declines.
    pub(in crate::vm) fn holds_index_keys(&self, object: Value) -> bool {
        self.heap.object(object).is_some_and(|object| object.holds_index_keys(&self.heap.extras_arena, &self.heap.element_arena))
    }

    /// An index the object does not hold but a prototype claims: the store is OrdinarySet's to
    /// answer, through the named [[Set]].
    fn is_unclaimed_array_index(&self, object: Value, index: usize) -> bool {
        self.heap.object(object).is_some()
            && !self.has_own_array_index(object, index)
            && !self.inherited_index_unclaimed(object, index)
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
        if p.key_rule == crate::bytecode::KeyRule::TypedValue {
            return self.typed_index_write(p, object, key, value);
        }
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
            Err(self.expected_error(p, Expected::CannotAssignSymbolProperty))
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
            return Err(self.expected_error(p, Expected::ArrayIndexHasNoSetter));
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
            Err(self.expected_error(p, Expected::ArrayIndexIsNotWritable))
        } else {
            Ok(true)
        }
    }
}
