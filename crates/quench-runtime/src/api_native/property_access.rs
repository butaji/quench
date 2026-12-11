//! Native context API: property access.

use super::*;

impl<'a> NativeContext<'a> {
    /// Apply [[HasProperty]], including prototype lookup and Proxy has traps.
    pub fn has_property_rooted(
        &mut self,
        object: RootId,
        key: RootId,
    ) -> Result<bool, RootedError> {
        self.vm
            .embedding_has_property(object, key)
            .map_err(|error| self.error(error))
    }

    /// Apply shared InstanceofOperator, including original @@hasInstance hooks
    /// and proxy prototype effects.
    pub fn instance_of_rooted(
        &mut self,
        value: RootId,
        constructor: RootId,
    ) -> Result<bool, RootedError> {
        let result = self.vm.embedding_instanceof(value, constructor);
        result.map_err(|error| self.error(error))
    }

    /// Get an object's prototype through its internal method, preserving proxy effects.
    pub fn prototype_rooted(&mut self, root: RootId) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_prototype(root);
        self.completion(result)
    }

    /// Read a WeakMap entry through its internal slots, without guest hooks.
    pub fn weak_map_get_rooted(&mut self, map: RootId, key: RootId) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_weak_map_get(map, key);
        self.completion(result)
    }

    /// CreateListFromArrayLike: the values `length` and the indices below it give, read as
    /// guest code reads them.
    pub fn array_like_values_rooted(&mut self, root: RootId) -> Result<Vec<RootId>, RootedError> {
        let result = self.vm.embedding_array_like_values(root);
        let roots = result.map_err(|error| self.error(error))?;
        self.roots.extend(roots.iter().copied());
        Ok(roots)
    }

    /// Returns the dense/own array length when `root` is an Array object.
    pub fn array_len_rooted(&self, root: RootId) -> Option<usize> {
        let value = self.vm.embedding_value(root).ok()?;
        let len = self.vm.array_length_value(value)?.as_number()?;
        (len >= 0.0).then_some(len as usize)
    }

    /// `Array.prototype.includes` as the intrinsic runs it (the `ArrayPrototypeIncludes`
    /// primordial Node's loader calls): SameValueZero over the elements of `array`, read as
    /// guest code reads them, with the dense walk where the array is dense.
    pub fn array_includes_rooted(
        &mut self,
        array: RootId,
        value: RootId,
    ) -> Result<bool, RootedError> {
        let result = self.vm.embedding_array_includes(array, value);
        result.map_err(|error| self.error(error))
    }

    /// Reflect all own keys through the object's internal method.
    pub fn own_keys_rooted(&mut self, root: RootId) -> Result<Vec<RootId>, RootedError> {
        let result = self.vm.embedding_own_keys(root);
        let roots = result.map_err(|error| self.error(error))?;
        self.roots.extend(roots.iter().copied());
        Ok(roots)
    }

    /// [[GetOwnProperty]]: the own property `key` of `object` as descriptor fields, with
    /// no descriptor object; `None` when there is none.
    pub fn own_property_fields_rooted(
        &mut self,
        object: RootId,
        key: RootId,
    ) -> Result<Option<DescriptorFields>, RootedError> {
        let result = self.vm.embedding_own_property_fields(object, key);
        let fields = result.map_err(|error| self.error(error))?;
        fields
            .map(|fields| fields.try_map_values(|value| Ok(self.scoped_value(value))))
            .transpose()
    }

    /// `Reflect.defineProperty` with a descriptor given as its fields: whether the
    /// definition succeeded.
    pub fn define_property_fields_rooted(
        &mut self,
        object: RootId,
        key: RootId,
        fields: DescriptorFields,
    ) -> Result<bool, RootedError> {
        let result = fields
            .try_map_values(|root| self.vm.embedding_value(root))
            .and_then(|fields| {
                self.vm
                    .embedding_define_property_fields(object, key, fields)
            });
        result.map_err(|error| self.error(error))
    }

    /// Own non-array-index keys without expanding a view's virtual element keys.
    pub fn own_non_index_keys_rooted(
        &mut self,
        root: RootId,
        enumerable_only: bool,
    ) -> Result<Vec<RootId>, RootedError> {
        let result = self.vm.embedding_non_index_own_keys(root, enumerable_only);
        let roots = result.map_err(|error| self.error(error))?;
        self.roots.extend(roots.iter().copied());
        Ok(roots)
    }

    /// Enumerable own string keys, optionally including Symbols, through internal methods.
    pub fn enumerable_own_keys_rooted(
        &mut self,
        root: RootId,
        include_symbols: bool,
        include_indices: bool,
    ) -> Result<Vec<RootId>, RootedError> {
        let result = self
            .vm
            .embedding_enumerable_own_keys(root, include_symbols, include_indices);
        let roots = result.map_err(|error| self.error(error))?;
        self.roots.extend(roots.iter().copied());
        Ok(roots)
    }

    /// Capture an original data property from the sealed startup snapshot.
    /// Accessors, absent properties and expired holders return `None`.
    pub fn startup_data_property_rooted(&mut self, holder: RootId, name: &str) -> Option<RootId> {
        let holder = self.vm.root_value(holder)?;
        let value = self.vm.startup_data_property(holder, name)?;
        Some(self.scoped_value(value))
    }

    /// `startup_data_property_rooted` for a holder's member that may still be a lazy data
    /// property: the member's group materializes first, so the captured value is the built one.
    pub fn materialized_startup_data_property_rooted(
        &mut self,
        holder: RootId,
        name: &str,
    ) -> Result<Option<RootId>, RootedError> {
        let value = self
            .vm
            .materialized_startup_data_property_rooted(holder, name)
            .map_err(|error| self.error(error))?;
        Ok(value.map(|value| self.scoped_value(value)))
    }

    /// Diagnostic own-property test shared with Runtime; no accessors or Proxy traps.
    pub fn has_own_property_rooted(
        &mut self,
        object: RootId,
        name: &str,
    ) -> Result<bool, RootedError> {
        self.vm
            .embedding_has_own_property(object, name)
            .map_err(|error| self.error(error))
    }

    pub fn undefined(&mut self) -> RootId {
        self.scoped_value(Value::UNDEFINED)
    }

    /// `%AsyncIteratorPrototype%`, the prototype every built-in async iterator inherits.
    pub fn async_iterator_prototype_rooted(&mut self) -> RootId {
        let value = self.vm.embedding_async_iterator_prototype();
        self.scoped_value(value)
    }

    pub fn get_property_rooted(
        &mut self,
        object: RootId,
        key: RootId,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.get_property_rooted(object, key);
        self.completion(result)
    }

    /// `Object.keys(object)` with each key's text and value, where reading them runs no guest
    /// code (`Vm::plain_enumerable_entries`); `None` when the caller must read them as guest
    /// code would.
    pub fn plain_enumerable_entries_rooted(
        &mut self,
        object: RootId,
    ) -> Option<Vec<(String, RootId)>> {
        let object = self.vm.root_value(object)?;
        let entries = self.vm.plain_enumerable_entries(object)?;
        Some(
            entries
                .into_iter()
                .map(|(key, value)| (key, self.scoped_value(value)))
                .collect(),
        )
    }

    /// Capture an object template (`Vm::capture_object_template`) of `template`'s graph,
    /// against `witness`, built by a second construction of the same call, with `probes`,
    /// (holder, key) pairs naming each own data property the construction reads. `None` when
    /// the graph cannot be templated.
    pub fn capture_object_template_rooted(
        &mut self,
        template: RootId,
        witness: RootId,
        probes: &[(RootId, RootId)],
        parameters: &[RootId],
    ) -> Option<u32> {
        let (template, witness) = (self.vm.root_value(template)?, self.vm.root_value(witness)?);
        let probes = probes
            .iter()
            .map(|&(holder, key)| Some((self.vm.root_value(holder)?, self.vm.root_value(key)?)))
            .collect::<Option<Vec<_>>>()?;
        let parameters = parameters
            .iter()
            .map(|&key| self.vm.root_value(key))
            .collect::<Option<Vec<_>>>()?;
        self.vm
            .capture_object_template(template, witness, &probes, &parameters)
    }

    /// A copy of object template `id` with `arguments` in its parameters
    /// (`Vm::instantiate_object_template`), or `None` when its construction's reads no longer
    /// hold and the caller must construct.
    pub fn instantiate_object_template_rooted(
        &mut self,
        id: u32,
        arguments: &[RootId],
    ) -> Option<RootId> {
        let arguments = arguments
            .iter()
            .map(|&argument| self.vm.root_value(argument))
            .collect::<Option<smallvec::SmallVec<[_; 16]>>>()?;
        let copy = self.vm.instantiate_object_template(id, &arguments)?;
        Some(self.scoped_value(copy))
    }

    /// `object[name]` for a key given as Rust text; equivalent to `get_property_rooted` with
    /// a string key, without allocating the key.
    pub fn get_named_property_rooted(
        &mut self,
        object: RootId,
        name: &str,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.get_named_property_rooted(object, name);
        self.completion(result)
    }

    /// Perform the same strict named assignment as guest JavaScript.
    pub fn assign_named_property_rooted(
        &mut self,
        object: RootId,
        name: &str,
        value: RootId,
    ) -> Result<(), RootedError> {
        self.vm
            .assign_named_property_rooted(object, name, value)
            .map_err(|error| self.error(error))
    }

    /// Perform the same strict keyed assignment as guest JavaScript.
    pub fn assign_property_rooted(
        &mut self,
        object: RootId,
        key: RootId,
        value: RootId,
    ) -> Result<(), RootedError> {
        self.vm
            .assign_property_rooted(object, key, value)
            .map_err(|error| self.error(error))
    }

    /// Perform strict guest deletion, including proxy traps and primitive boxing.
    pub fn delete_property_strict_rooted(
        &mut self,
        object: RootId,
        key: RootId,
    ) -> Result<(), RootedError> {
        self.vm
            .delete_property_strict_rooted(object, key)
            .map_err(|error| self.error(error))
    }

    /// Guest deletion without strict-mode rejection of a non-configurable property.
    pub fn delete_property_rooted(
        &mut self,
        object: RootId,
        key: RootId,
    ) -> Result<bool, RootedError> {
        self.vm
            .delete_property_rooted(object, key)
            .map_err(|error| self.error(error))
    }

    pub fn set_property_rooted(
        &mut self,
        object: RootId,
        key: RootId,
        value: RootId,
        receiver: RootId,
    ) -> Result<bool, RootedError> {
        let result = self.vm.set_property_rooted(object, key, value, receiver);
        result.map_err(|error| self.error(error))
    }

    /// `define_data_property_rooted` with a string key the host spells, without allocating
    /// the key where the object is plain.
    pub fn define_named_data_property_rooted(
        &mut self,
        object: RootId,
        name: &str,
        value: RootId,
        writable: bool,
        enumerable: bool,
        configurable: bool,
    ) -> Result<bool, RootedError> {
        let result = self.vm.define_named_data_property_rooted(
            object,
            name,
            value,
            writable,
            enumerable,
            configurable,
        );
        result.map_err(|error| self.error(error))
    }

    /// `set_property_rooted` with the receiver `object` and a string key the host spells,
    /// without allocating the key.
    pub fn set_named_property_rooted(
        &mut self,
        object: RootId,
        name: &str,
        value: RootId,
    ) -> Result<bool, RootedError> {
        let result = self.vm.set_named_property_rooted(object, name, value);
        result.map_err(|error| self.error(error))
    }

    pub fn define_data_property_rooted(
        &mut self,
        object: RootId,
        key: RootId,
        value: RootId,
        writable: bool,
        enumerable: bool,
        configurable: bool,
    ) -> Result<bool, RootedError> {
        self.vm
            .define_data_property_rooted(object, key, value, writable, enumerable, configurable)
            .map_err(|error| self.error(error))
    }

    pub fn set_prototype_rooted(
        &mut self,
        object: RootId,
        prototype: RootId,
    ) -> Result<bool, RootedError> {
        self.vm
            .set_prototype_rooted(object, prototype)
            .map_err(|error| self.error(error))
    }

    /// Find currently live objects whose internal prototype chain contains `prototype`.
    /// The heap traversal does not invoke guest code or Proxy traps.
    pub fn objects_with_prototype_rooted(
        &mut self,
        prototype: RootId,
    ) -> Result<Vec<RootId>, RootedError> {
        self.collect()?;
        let prototype = self
            .rooted_value(prototype)
            .ok_or_else(|| RootedError::host("missing prototype root"))?;
        let objects = self.vm.embedding_objects_with_prototype(prototype);
        Ok(objects
            .into_iter()
            .map(|object| self.scoped_value(object))
            .collect())
    }
}
