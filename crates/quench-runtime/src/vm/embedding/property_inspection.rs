//! embedding API: property inspection.

use super::*;

impl Vm {
    pub(crate) fn embedding_prototype(&mut self, root: RootId) -> Result<Value, JsError> {
        let value = self.embedding_value(root)?;
        let program = self.embedding_program()?;
        self.object_get_prototype_of(&program, value)
    }

    pub(crate) fn embedding_array_like_values(
        &mut self,
        root: RootId,
    ) -> Result<Vec<RootId>, JsError> {
        let value = self.embedding_value(root)?;
        let program = self.embedding_program()?;
        let values = self.create_list_from_array_like(
            &program,
            value,
            super::super::operations::ArrayLikeElementKind::Any,
        )?;
        Ok(values.into_iter().map(|value| self.root(value)).collect())
    }

    pub(crate) fn embedding_array_includes(
        &mut self,
        array: RootId,
        value: RootId,
    ) -> Result<bool, JsError> {
        let array = self.embedding_value(array)?;
        let value = self.embedding_value(value)?;
        let program = self.embedding_program()?;
        let found = self.array_includes_native(&program, array, &[value])?;
        Ok(found.as_bool() == Some(true))
    }

    pub(crate) fn embedding_own_keys(&mut self, root: RootId) -> Result<Vec<RootId>, JsError> {
        let value = self.embedding_value(root)?;
        let program = self.embedding_program()?;
        let keys = self.object_own_key_values(&program, value)?;
        Ok(keys.into_iter().map(|key| self.root(key)).collect())
    }

    /// [[GetOwnProperty]] of ToObject(`root`) for ToPropertyKey(`key`), as descriptor fields
    /// rather than a descriptor object. The values are unrooted; the caller roots them before
    /// anything else allocates.
    pub(crate) fn embedding_own_property_fields(
        &mut self,
        root: RootId,
        key: RootId,
    ) -> Result<Option<crate::api::DescriptorFields<Value>>, JsError> {
        let program = self.embedding_program()?;
        let target = self.embedding_value(root)?;
        let target = self.box_object_or_type_error(&program, target)?;
        let target_root = self.heap.root(target);
        let mut key_root = None;
        let outcome = (|| {
            let key = self.embedding_value(key)?;
            let key = self.to_property_key(&program, key)?;
            key_root = Some(self.heap.root(key));
            let record = self.own_property_record(&program, target, key)?;
            Ok(record.map(|record| crate::api::DescriptorFields {
                value: record.value,
                writable: record.writable,
                get: record.getter,
                set: record.setter,
                enumerable: record.enumerable,
                configurable: record.configurable,
            }))
        })();
        for root in [Some(target_root), key_root].into_iter().flatten() {
            self.heap.release_root(root);
        }
        outcome
    }

    /// The descriptor record of `key` on `target` (already an object): a Proxy answers through its
    /// `getOwnPropertyDescriptor` trap, any other object from its own properties.
    fn own_property_record(
        &mut self,
        program: &ResidualProgram,
        target: Value,
        key: Value,
    ) -> Result<Option<super::super::object_descriptors::PropertyDescriptorRecord>, JsError> {
        if matches!(self.heap.get(target), Some(Cell::Proxy { .. })) {
            let descriptor = self.object_get_own_property_descriptor(program, &[target, key])?;
            if descriptor.is_undefined() {
                Ok(None)
            } else {
                Ok(Some(self.to_property_descriptor(program, descriptor)?))
            }
        } else {
            Ok(self
                .ordinary_get_own_property(program, target, key)?
                .map(|(value, attributes)| {
                    super::super::object_descriptors::PropertyDescriptorRecord::from_attributes(
                        value, attributes,
                    )
                }))
        }
    }

    pub(crate) fn embedding_enumerable_own_keys(
        &mut self,
        root: RootId,
        include_symbols: bool,
        include_indices: bool,
    ) -> Result<Vec<RootId>, JsError> {
        self.embedding_filtered_own_keys(root, include_symbols, include_indices, true)
    }

    pub(crate) fn embedding_non_index_own_keys(
        &mut self,
        root: RootId,
        enumerable_only: bool,
    ) -> Result<Vec<RootId>, JsError> {
        self.embedding_filtered_own_keys(root, true, false, enumerable_only)
    }

    pub(super) fn embedding_filtered_own_keys(
        &mut self,
        root: RootId,
        include_symbols: bool,
        include_indices: bool,
        enumerable_only: bool,
    ) -> Result<Vec<RootId>, JsError> {
        let value = self.embedding_value(root)?;
        let program = self.embedding_program()?;
        let keys = if !include_indices && !matches!(self.heap.get(value), Some(Cell::Proxy { .. }))
        {
            self.ordinary_own_key_values(value, false)
        } else {
            self.object_own_key_values(&program, value)?
        }
        .into_iter()
        .map(|key| self.root(key))
        .collect::<Vec<_>>();
        let mut retained = vec![false; keys.len()];
        let outcome = self.retain_enumerable_keys(
            &program,
            value,
            &keys,
            &mut retained,
            include_symbols,
            include_indices,
            enumerable_only,
        );
        for (key, retained) in keys.into_iter().zip(retained) {
            if outcome.is_err() || !retained {
                self.release_root(key);
            }
        }
        outcome
    }

    /// Keeps the keys of `value` that `embedding_filtered_own_keys` retains, marking each in
    /// `retained`, and returns them in order.
    fn retain_enumerable_keys(
        &mut self,
        program: &ResidualProgram,
        value: Value,
        keys: &[RootId],
        retained: &mut [bool],
        include_symbols: bool,
        include_indices: bool,
        enumerable_only: bool,
    ) -> Result<Vec<RootId>, JsError> {
        let mut enumerable = Vec::with_capacity(keys.len());
        for (index, key) in keys.iter().enumerate() {
            let property = self.root_value(*key).expect("own key root is live");
            if !include_indices
                && let Some(text) = self.heap.string(property)
                && super::super::object_static::array_index(text.host_string()).is_some()
            {
                continue;
            }
            if !include_symbols && self.heap.is_symbol(property) {
                continue;
            }
            // As `Object.keys` asks: a pending lazy data property answers from its
            // attributes without materializing, and a Proxy through its descriptor trap.
            let found = self.own_property_enumerable(program, value, property)?;
            if found.is_some_and(|enumerable| enumerable || !enumerable_only) {
                enumerable.push(*key);
                retained[index] = true;
            }
        }
        Ok(enumerable)
    }

    pub(crate) fn embedding_has_property(
        &mut self,
        object: RootId,
        key: RootId,
    ) -> Result<bool, JsError> {
        let object = self.embedding_value(object)?;
        let key = self.embedding_value(key)?;
        let program = self.embedding_program()?;
        self.has_property(&program, object, key)
    }

    pub(crate) fn embedding_has_own_property(
        &self,
        root: RootId,
        name: &str,
    ) -> Result<bool, JsError> {
        let object = self.embedding_value(root)?;
        if matches!(self.heap.get(object), Some(Cell::Proxy { .. })) {
            return Ok(false);
        }
        let Some(atom) = self.lookup_atom(name) else {
            return Ok(false);
        };
        Ok(self
            .property_attributes(
                object,
                super::super::property_key::PropertyKey::string(atom),
            )
            .is_some())
    }

    pub(super) fn create_embedding_object_with_prototype(
        &mut self,
        prototype: Value,
    ) -> Result<Value, JsError> {
        let program = self.embedding_program()?;
        self.call_object_native(&program, Native::ObjectCreate, &[prototype])
    }

    pub(crate) fn set_prototype_rooted(
        &mut self,
        object: RootId,
        prototype: RootId,
    ) -> Result<bool, JsError> {
        let object = self.embedding_value(object)?;
        let prototype = self.embedding_value(prototype)?;
        let program = self.embedding_program()?;
        self.set_prototype_of(&program, object, prototype)
    }
}
