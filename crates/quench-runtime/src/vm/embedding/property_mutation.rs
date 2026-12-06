//! embedding API: property mutation.

use super::*;

impl Vm {
    /// The checks of `ToPropertyDescriptor` that a descriptor object would have passed, for a descriptor `record` given as fields.
    fn check_descriptor_fields(
        &mut self,
        program: &Rc<ResidualProgram>,
        record: &super::super::object_descriptors::PropertyDescriptorRecord,
    ) -> Result<(), JsError> {
        // ToPropertyDescriptor's checks, which a descriptor object would have passed.
        if [record.getter, record.setter]
            .into_iter()
            .flatten()
            .any(|accessor| !accessor.is_undefined() && !self.is_function(accessor))
        {
            return Err(self.type_error(program, "Accessor descriptor must be callable".into()));
        }
        if record.has_accessor_fields() && record.has_data_fields() {
            return Err(self.type_error(
                program,
                "Property descriptor cannot mix accessor and data fields".into(),
            ));
        }
        Ok(())
    }

    /// `Reflect.defineProperty(object, key, descriptor)` for a descriptor given as its fields:
    /// whether [[DefineOwnProperty]] succeeded. The fields' values stay rooted by the caller.
    pub(crate) fn embedding_define_property_fields(
        &mut self,
        object: RootId,
        key: RootId,
        fields: crate::api::DescriptorFields<Value>,
    ) -> Result<bool, JsError> {
        let program = self.embedding_program()?;
        let target = self.embedding_value(object)?;
        if !self.is_object_like(target) {
            return Err(self.type_error(
                &program,
                "Reflect.defineProperty called on non-object".into(),
            ));
        }
        let record = super::super::object_descriptors::PropertyDescriptorRecord {
            value: fields.value,
            writable: fields.writable,
            enumerable: fields.enumerable,
            configurable: fields.configurable,
            getter: fields.get,
            setter: fields.set,
        };
        self.check_descriptor_fields(&program, &record)?;
        let key = self.embedding_value(key)?;
        let key = self.to_property_key(&program, key)?;
        self.define_own_property_record(&program, target, key, record)
    }

    /// Creates and initializes the active realm's mutable global lexical binding `name`, as
    /// a Script's top-level `let name = value` does; an existing one is a SyntaxError.
    pub(crate) fn define_embedding_global_lexical(
        &mut self,
        name: &str,
        root: RootId,
    ) -> Result<(), JsError> {
        let program = self.embedding_program()?;
        let value = self.embedding_value(root)?;
        let atom = self.intern_atom(name);
        if self.core.realm.global_lexical_declarations.contains(&atom) {
            return self
                .syntax_error_result(&program, "global lexical declaration already exists")
                .map(drop);
        }
        self.bind_global_lexical(atom, value);
        Ok(())
    }

    pub(crate) fn get_property_rooted(
        &mut self,
        object: RootId,
        key: RootId,
    ) -> Result<Value, JsError> {
        let object = self.embedding_value(object)?;
        let key = self.embedding_value(key)?;
        let program = self.embedding_program()?;
        self.get_index(&program, object, key)
    }

    /// `object[name]` for a property key given as Rust text, without allocating the key
    /// string: an array-index name keeps `get_index`'s element path, and any other name is
    /// the interned atom `get_index` would resolve.
    pub(crate) fn get_named_property_rooted(
        &mut self,
        object: RootId,
        name: &str,
    ) -> Result<Value, JsError> {
        let object = self.embedding_value(object)?;
        let program = self.embedding_program()?;
        if super::super::object_static::array_index(name).is_some() {
            let key = self.core.heap.alloc_string(JsString::from_str(name));
            return self.get_index(&program, object, key);
        }
        let atom = self.intern_atom(name);
        self.get_property(&program, object, atom)
    }

    /// Host builtins that perform strict named assignment share the language
    /// operation, including rejected-write diagnostics and Proxy effects.
    pub(crate) fn assign_named_property_rooted(
        &mut self,
        object: RootId,
        name: &str,
        value: RootId,
    ) -> Result<(), JsError> {
        let object = self.embedding_value(object)?;
        let value = self.embedding_value(value)?;
        let program = self.embedding_program()?;
        if super::super::object_static::array_index(name).is_some() {
            let key = self.core.heap.alloc_string(JsString::from_str(name));
            return self.set_index_mode(&program, object, key, value, true);
        }
        let atom = self.intern_atom(name);
        self.set_property_with_program_mode(&program, object, atom, value, true)
    }

    /// Strict-mode `object[key] = value` for a string or symbol key, as the guest's
    /// `SetIndex` performs it.
    pub(crate) fn assign_property_rooted(
        &mut self,
        object: RootId,
        key: RootId,
        value: RootId,
    ) -> Result<(), JsError> {
        let object = self.embedding_value(object)?;
        let key = self.embedding_value(key)?;
        let value = self.embedding_value(value)?;
        let program = self.embedding_program()?;
        self.set_index_mode(&program, object, key, value, true)
    }

    pub(crate) fn delete_property_strict_rooted(
        &mut self,
        object: RootId,
        key: RootId,
    ) -> Result<(), JsError> {
        let object = self.embedding_value(object)?;
        let key = self.embedding_value(key)?;
        let program = self.embedding_program()?;
        self.delete_reference_property_mode(&program, object, key, true)
            .map(|_| ())
    }

    pub(crate) fn delete_property_rooted(
        &mut self,
        object: RootId,
        key: RootId,
    ) -> Result<bool, JsError> {
        let object = self.embedding_value(object)?;
        let key = self.embedding_value(key)?;
        let program = self.embedding_program()?;
        self.delete_reference_property_mode(&program, object, key, false)
            .map(|value| value == Value::TRUE)
    }

    pub(crate) fn set_property_rooted(
        &mut self,
        object: RootId,
        key: RootId,
        value: RootId,
        receiver: RootId,
    ) -> Result<bool, JsError> {
        let object = self.embedding_value(object)?;
        let key = self.embedding_value(key)?;
        let value = self.embedding_value(value)?;
        let receiver = self.embedding_value(receiver)?;
        let program = self.embedding_program()?;
        let accepted = self.call_reflect_native(
            &program,
            Native::ReflectSet,
            &[object, key, value, receiver],
        )?;
        Ok(accepted.as_bool().expect("Reflect.set returns a boolean"))
    }

    /// `Reflect.set(object, name, value)` for a string key the host spells, without
    /// allocating the key: the same `[[Set]]` that `Reflect.set` makes after `ToPropertyKey`.
    pub(crate) fn set_named_property_rooted(
        &mut self,
        object: RootId,
        name: &str,
        value: RootId,
    ) -> Result<bool, JsError> {
        let object = self.embedding_value(object)?;
        let value = self.embedding_value(value)?;
        let program = self.embedding_program()?;
        if !self.is_object_like(object) {
            return Err(self.type_error(&program, "Reflect target is not an object".into()));
        }
        let atom = self.intern_atom(name);
        self.set_property_with_receiver(&program, object, atom, value, object)
    }

    pub(crate) fn define_data_property_rooted(
        &mut self,
        object: RootId,
        key: RootId,
        value: RootId,
        writable: bool,
        enumerable: bool,
        configurable: bool,
    ) -> Result<bool, JsError> {
        let object = self.embedding_value(object)?;
        let key = self.embedding_value(key)?;
        let value = self.embedding_value(value)?;
        let program = self.embedding_program()?;
        let key = self.to_property_key(&program, key)?;
        self.define_own_property_record(
            &program,
            object,
            key,
            super::super::object_descriptors::PropertyDescriptorRecord {
                value: Some(value),
                writable: Some(writable),
                enumerable: Some(enumerable),
                configurable: Some(configurable),
                getter: None,
                setter: None,
            },
        )
    }

    /// `define_data_property_rooted` for a string key the host spells, without allocating
    /// the key where it can: an absent key of an extensible plain object is a shape addition
    /// with the given attributes, exactly as `[[DefineOwnProperty]]` adds it.
    pub(crate) fn define_named_data_property_rooted(
        &mut self,
        object: RootId,
        name: &str,
        value: RootId,
        writable: bool,
        enumerable: bool,
        configurable: bool,
    ) -> Result<bool, JsError> {
        let object = self.embedding_value(object)?;
        let value = self.embedding_value(value)?;
        let program = self.embedding_program()?;
        let atom = self.intern_atom(name);
        let key = super::super::property_key::PropertyKey::string(atom);
        if self.is_absent_plain_named(object, atom, key) {
            let attributes = super::super::PropertyAttributes {
                writable,
                enumerable,
                configurable,
                accessor: false,
                getter: None,
                setter: None,
            };
            self.set_property_with_attributes(object, atom, value, attributes)?;
            return Ok(true);
        }
        let key = self.atom_string(atom);
        let key = self.to_property_key(&program, key)?;
        self.define_own_property_record(
            &program,
            object,
            key,
            full_data_descriptor(value, writable, enumerable, configurable),
        )
    }

    /// Whether `object` has no property `key` (`atom`) yet, and nothing else can answer for it:
    /// the named key is plain, no descriptor or shape entry exists, and the object is an ordinary
    /// extensible object that is not a module namespace.
    fn is_absent_plain_named(
        &self,
        object: Value,
        atom: Atom,
        key: super::super::property_key::PropertyKey,
    ) -> bool {
        self.plain_named_key(atom)
            && !self.object_tables.descriptors.contains_key(&(object, key))
            && self.core.heap.ordinary_object(object).is_some_and(|data| {
                data.is_extensible()
                    && !data.is_module_namespace()
                    && data.deferred_module().is_none()
                    && self.property_shape_slot(data.shape(), key).is_none()
            })
    }
}

/// The descriptor record of a data property with every field given.
fn full_data_descriptor(
    value: Value,
    writable: bool,
    enumerable: bool,
    configurable: bool,
) -> super::super::object_descriptors::PropertyDescriptorRecord {
    super::super::object_descriptors::PropertyDescriptorRecord {
        value: Some(value),
        writable: Some(writable),
        enumerable: Some(enumerable),
        configurable: Some(configurable),
        getter: None,
        setter: None,
    }
}
