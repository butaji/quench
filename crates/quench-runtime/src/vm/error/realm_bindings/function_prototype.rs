//! error objects: realm bindings, the `Function` prototype and its members.

use super::*;

impl Vm {
    pub(in crate::vm::error) fn install_function_prototype_for_realm(
        &mut self,
        global: Value,
        object_prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        self.install_function_constructor_properties(constructor)?;
        let prototype = self.alloc_function_prototype(global, object_prototype, constructor)?;
        self.install_function_prototype_members(global, prototype, constructor)?;
        let name = self.intern_atom("Function");
        self.set_property_attributes(
            global,
            PropertyKey::string(name),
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

    /// The name and length of the `Function` constructor, the length hidden from enumeration.
    fn install_function_constructor_properties(
        &mut self,
        constructor: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_function_name(constructor, "Function")?;
        self.set_builtin_value_named(constructor, "length", Value::number(1.0))?;
        let constructor_length = self.atom_state.length_atom;
        self.set_property_attributes(
            constructor,
            PropertyKey::string(constructor_length),
            hidden_attributes(true),
        );
        Ok(())
    }

    /// Allocates `%Function.prototype%`, registers it and `Function` as the realm's intrinsics,
    /// and links the constructor to it.
    fn alloc_function_prototype(
        &mut self,
        global: Value,
        object_prototype: Value,
        constructor: Value,
    ) -> Result<Value, JsError> {
        let prototype = self.alloc_function_in(
            FunctionRecord {
                object: Self::empty_object(object_prototype),
                kind: FunctionKind::Native(Native::FunctionPrototype),
                env: Value::NULL,
            },
            global,
        );
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Function), prototype);
        self.core
            .realm
            .intrinsics
            .function_constructors
            .insert((global, Native::Function), constructor);
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            hidden_attributes(false),
        );
        Ok(prototype)
    }

    /// The properties of `%Function.prototype%`: its `constructor`, `length`, `name`, methods,
    /// `[Symbol.hasInstance]` and the poisoned `caller` and `arguments`.
    fn install_function_prototype_members(
        &mut self,
        global: Value,
        prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.set_builtin_value_named(prototype, "length", Value::number(0.0))?;
        let length = self.atom_state.length_atom;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(length),
            hidden_attributes(true),
        );
        self.set_builtin_function_name(prototype, "")?;
        for (name, native) in [
            ("call", Native::FunctionCall),
            ("apply", Native::FunctionApply),
            ("bind", Native::FunctionBind),
            ("toString", Native::FunctionToString),
        ] {
            let method = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        self.install_function_has_instance(global, prototype)?;
        self.install_poisoned_function_properties(global, prototype)
    }

    /// `%Function.prototype%[@@hasInstance]`, when the realm has the well-known symbol.
    fn install_function_has_instance(
        &mut self,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        if let Some(symbol) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::HasInstance)
        {
            let method =
                self.native_with_realm(Native::FunctionPrototypeHasInstance, global, global);
            self.set_builtin_function_name(method, "[Symbol.hasInstance]")?;
            self.set_symbol_property(prototype, symbol, method)?;
            self.set_property_attributes(
                prototype,
                PropertyKey::symbol(symbol),
                hidden_attributes(false),
            );
        }
        Ok(())
    }

    /// The `caller` and `arguments` accessors of `%Function.prototype%`, which throw.
    fn install_poisoned_function_properties(
        &mut self,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        let throw_type_error = self.throw_type_error_for_realm(global);
        for key in ["caller", "arguments"] {
            let atom = self.intern_atom(key);
            self.set_property_with_attributes(
                prototype,
                atom,
                Value::UNDEFINED,
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: true,
                    getter: Some(throw_type_error),
                    setter: Some(throw_type_error),
                },
            )?;
        }
        Ok(())
    }
}
