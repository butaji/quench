//! String builtins: installation.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_string(
        &mut self,
        program: &ResidualProgram,
        constructor: Value,
    ) -> Result<(), JsError> {
        self.prototypes.string_proto = self.install_string_prototype(
            program,
            constructor,
            self.prototypes.object_proto,
            self.core.realm.globals,
        )?;
        let iterator = self.native_value(Native::StringValues);
        self.set_builtin_function_name(iterator, "[Symbol.iterator]")?;
        Ok(())
    }

    pub(in crate::vm) fn install_string_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_proto: Value,
    ) -> Result<(), JsError> {
        let string = self.native_with_realm(Native::String, global, global);
        self.install_string_prototype(program, string, object_proto, global)?;
        self.set_builtin_value_named(global, "String", string)?;
        self.set_builtin_named_for_realm(
            program,
            string,
            "fromCharCode",
            Native::StringFromCharCode,
            global,
        )?;
        self.set_builtin_named_for_realm(
            program,
            string,
            "fromCodePoint",
            Native::StringFromCodePoint,
            global,
        )?;
        self.set_builtin_named_for_realm(program, string, "raw", Native::StringRaw, global)
    }

    pub(super) fn install_string_prototype(
        &mut self,
        program: &ResidualProgram,
        constructor: Value,
        object_proto: Value,
        realm: Value,
    ) -> Result<Value, JsError> {
        self.set_builtin_function_name(constructor, "String")?;
        let empty = self.core.heap.alloc_string(JsString::from_str(""));
        let prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_proto));
        self.object_data_mut(prototype)
            .expect("primitive prototype")
            .set_boxed_primitive(empty);
        self.set_named_constant(program, prototype, "length", Value::number(0.0))?;
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((realm, Native::String), prototype);
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            super::super::property_key::PropertyKey::string(prototype_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.install_string_methods(program, prototype, realm)?;
        self.install_string_iterator(prototype, realm)?;
        Ok(prototype)
    }

    /// The `String.prototype` method table in installation order: the named methods, the HTML
    /// methods, then the aliases of installed targets.
    fn install_string_methods(
        &mut self,
        program: &ResidualProgram,
        prototype: Value,
        realm: Value,
    ) -> Result<(), JsError> {
        for (name, native, _) in STRING_METHODS {
            self.set_builtin_named_for_realm(program, prototype, name, *native, realm)?;
        }
        for method in STRING_HTML_METHODS {
            self.set_builtin_named_for_realm(
                program,
                prototype,
                method.name,
                method.native,
                realm,
            )?;
        }
        for (alias, original) in STRING_METHOD_ALIASES {
            let original = self.intern_atom(original);
            let function = self
                .own_property(prototype, original)
                .expect("String method aliases have installed targets");
            self.set_builtin_value_named(prototype, alias, function)?;
        }
        Ok(())
    }

    /// `String.prototype[@@iterator]`: the `StringValues` iterator under its well-known symbol.
    fn install_string_iterator(&mut self, prototype: Value, realm: Value) -> Result<(), JsError> {
        let iterator = self.native_with_realm(Native::StringValues, realm, realm);
        self.set_builtin_function_name(iterator, "[Symbol.iterator]")?;
        let symbol = self.atom_state.well_known_symbols[WellKnownSymbol::Iterator];
        self.set_symbol_property(prototype, symbol, iterator)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::symbol(symbol),
            PropertyAttributes {
                writable: true,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        Ok(())
    }

    pub(super) fn set_builtin_named_for_realm(
        &mut self,
        _program: &ResidualProgram,
        object: Value,
        name: &str,
        native: Native,
        realm: Value,
    ) -> Result<(), JsError> {
        let function = self.native_with_realm(native, realm, realm);
        self.set_builtin_function_name(function, name)?;
        self.set_builtin_value_named(object, name, function)
    }
}
