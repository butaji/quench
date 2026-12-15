//! Realm builtin installation: builtin properties.

use super::*;

impl Vm {
    pub fn set_named(
        &mut self,
        _p: &ResidualProgram,
        object: Value,
        name: &str,
        value: Value,
    ) -> Result<(), JsError> {
        let atom = self.intern_atom(name);
        self.set_property(object, atom, value)
    }

    pub(in crate::vm) fn set_named_constant(
        &mut self,
        program: &ResidualProgram,
        object: Value,
        name: &str,
        value: Value,
    ) -> Result<(), JsError> {
        self.set_named(program, object, name, value)?;
        let atom = self.intern_atom(name);
        self.set_property_attributes(
            object,
            PropertyKey::string(atom),
            PropertyAttributes::FROZEN,
        );
        Ok(())
    }

    pub fn set_builtin_named(
        &mut self,
        _program: &ResidualProgram,
        object: Value,
        name: &str,
        native: Native,
    ) -> Result<(), JsError> {
        self.install_native_method(object, name, native, None)
    }

    /// A shared alias keeps its function and original name. A fresh method with
    /// a declared arity can be born with both properties, including in another
    /// realm. Private methods supply their own (environment, realm) pair.
    pub(in crate::vm) fn install_native_method(
        &mut self,
        object: Value,
        name: &str,
        native: Native,
        private: Option<(Value, Value)>,
    ) -> Result<(), JsError> {
        if private.is_none()
            && let Some(function) = self.native.table.get(native)
        {
            return self.set_builtin_function_value_named(object, name, function);
        }
        let info = crate::vm::promise::native_length(native)
            .map(|length| (self.intern_atom(name), length));
        let function = self.create_builtin(native, private, info);
        match info {
            Some((atom, _)) => {
                self.set_property_with_attributes(object, atom, function, PropertyAttributes::BUILTIN)
            }
            None => self.set_builtin_function_value_named(object, name, function),
        }
    }

    pub(in crate::vm) fn set_builtin_function_value_named(
        &mut self,
        object: Value,
        name: &str,
        function: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_function_name(function, name)?;
        self.set_builtin_value_named(object, name, function)
    }

    pub fn set_builtin_function_name(
        &mut self,
        function: Value,
        name: &str,
    ) -> Result<(), JsError> {
        let atom = self.atom.runtime.name;
        let current = self.own_property(function, atom);
        if current.is_some_and(|value| {
            !self
                .heap
                .string(value)
                .is_some_and(|text| text.units().is_empty())
        }) {
            return Ok(());
        }
        self.override_builtin_function_name(function, name)
    }

    pub fn override_builtin_function_name(
        &mut self,
        function: Value,
        name: &str,
    ) -> Result<(), JsError> {
        let atom = self.atom.runtime.name;
        let property = PropertyKey::string(atom);
        // An existing `name` is made writable so the store below replaces it. A function
        // without one (a fresh bound function) gets it from the store; recording attributes
        // for an absent key would leave a stale descriptor and flush every field cache.
        let existing = self.object_property_slot(function, property).is_some();
        if existing {
            self.set_property_attributes(
                function,
                property,
                PropertyAttributes::BUILTIN,
            );
        }
        // A builtin's name usually spells the key it is installed under, whose interned
        // string the name then shares instead of copying the text for every function.
        let name_atom = self.intern_atom(name);
        let value = self.heap.alloc_string(self.atom_value(name_atom));
        self.store_builtin_function_name(function, existing, value)?;
        // A native function's source text derives from this name when requested
        // (`function_source_value`), so creating one records no source string.
        self.capture_function_name_for_atom(function, name_atom);
        Ok(())
    }

    /// Stores a builtin's `name` value: over an existing (made writable) property, or as a fresh
    /// property with its final attributes.
    fn store_builtin_function_name(
        &mut self,
        function: Value,
        existing: bool,
        value: Value,
    ) -> Result<(), JsError> {
        let atom = self.atom.runtime.name;
        let property = PropertyKey::string(atom);
        let attributes = PropertyAttributes::READ_ONLY;
        if existing {
            self.set_property(function, atom, value)?;
            self.set_property_attributes(function, property, attributes);
        } else {
            // A fresh function (every builtin at startup) adds `name` with its final attributes
            // in one transition, not as a writable property made read-only after.
            self.set_property_with_attributes(function, atom, value, attributes)?;
        }
        Ok(())
    }

    /// Sets a constructor's `prototype` (fixed, non-writable) and the prototype's `constructor`.
    pub fn link_constructor(
        &mut self,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes::FROZEN,
        );
        self.set_builtin_value_named(prototype, "constructor", constructor)
    }

    pub fn set_builtin_value_named(
        &mut self,
        object: Value,
        name: &str,
        value: Value,
    ) -> Result<(), JsError> {
        let atom = self.intern_atom(name);
        self.set_property_with_attributes(
            object,
            atom,
            value,
            PropertyAttributes::BUILTIN,
        )?;
        Ok(())
    }
}
