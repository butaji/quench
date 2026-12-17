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
        _program: &ResidualProgram,
        object: Value,
        name: &str,
        value: Value,
    ) -> Result<(), JsError> {
        let atom = self.intern_atom(name);
        self.set_property_with_attributes(object, atom, value, PropertyAttributes::FROZEN)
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

    pub(in crate::vm) fn install_native_method(
        &mut self,
        object: Value,
        name: &str,
        native: Native,
        private: Option<(Value, Value)>,
    ) -> Result<(), JsError> {
        let (atom, function) = self.prepare_native_method(name, native, private)?;
        self.set_property_with_attributes(object, atom, function, PropertyAttributes::BUILTIN)
    }

    /// A fresh prototype's declared getter never has an intermediate data
    /// slot. Bind its function exactly as a method, then publish the accessor.
    pub(in crate::vm) fn install_native_getter(
        &mut self,
        prototype: Value,
        name: &str,
        native: Native,
        binding: Option<(Value, Value)>,
    ) -> Result<(), JsError> {
        let (_, getter) = self.prepare_native_method(&format!("get {name}"), native, binding)?;
        let key = PropertyKey::string(self.intern_atom(name));
        self.create_shape_accessor_property(
            prototype,
            key,
            PropertyAttributes::builtin_accessor(Some(getter), None),
        )
    }

    /// Resolve identity and name once, before either publishing to a live
    /// object or adding the value to an unpublished record.
    pub(in crate::vm) fn prepare_native_method(
        &mut self,
        name: &str,
        native: Native,
        private: Option<(Value, Value)>,
    ) -> Result<(Atom, Value), JsError> {
        let atom = self.intern_atom(name);
        let function = if private.is_none()
            && let Some(function) = self.native.table.get(native)
        {
            function
        } else {
            let info = crate::vm::promise::native_length(native).map(|length| (atom, length));
            let function = self.create_builtin(native, private, info);
            if info.is_some() {
                return Ok((atom, function));
            }
            function
        };
        self.set_builtin_function_name(function, name)?;
        Ok((atom, function))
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
