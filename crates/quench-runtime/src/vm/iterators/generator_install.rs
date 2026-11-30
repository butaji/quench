//! iterator protocol: generator install.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_generator_prototype(
        &mut self,
        prototype: Value,
        constructor: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        self.install_generator_methods(prototype, realm)?;
        self.install_generator_constructor(prototype, constructor)?;
        self.install_generator_to_string_tag(prototype)?;
        Ok(())
    }

    pub(super) fn install_generator_methods(
        &mut self,
        prototype: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("next", Native::GeneratorNext),
            ("return", Native::GeneratorReturn),
            ("throw", Native::GeneratorThrow),
        ] {
            let method = realm
                .map(|realm| self.native_with_realm(native, realm, realm))
                .unwrap_or_else(|| self.native_value(native));
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
            let atom = self.intern_atom(name);
            self.set_property_attributes(
                prototype,
                PropertyKey::string(atom),
                PropertyAttributes {
                    writable: true,
                    enumerable: false,
                    configurable: true,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        Ok(())
    }

    pub(super) fn install_generator_constructor(
        &mut self,
        prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        let constructor_atom = self.runtime_atoms.constructor;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(constructor_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        Ok(())
    }

    pub(super) fn install_generator_to_string_tag(&mut self, prototype: Value) -> Result<(), JsError> {
        if let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::ToStringTag) {
            let tag = self
                .heap
                .alloc_string(JsString::from_str("Generator"));
            self.set_symbol_property(prototype, symbol, tag)?;
            self.set_property_attributes(
                prototype,
                PropertyKey::symbol(symbol),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        Ok(())
    }

    pub(in crate::vm) fn install_async_iterator_prototype(
        &mut self,
        prototype: Value,
        parent: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        self.object_data_mut(prototype)
            .expect("async iterator prototype is an object")
            .set_proto(parent);
        for (symbol_name, native, function_name) in [
            (
                "asyncIterator",
                Native::AsyncIteratorSelf,
                "[Symbol.asyncIterator]",
            ),
            (
                "asyncDispose",
                Native::AsyncIteratorDispose,
                "[Symbol.asyncDispose]",
            ),
        ] {
            let Some(symbol) = self.well_known_symbols.named(symbol_name) else {
                continue;
            };
            let method = realm
                .map(|realm| self.native_with_realm(native, realm, realm))
                .unwrap_or_else(|| self.native_value(native));
            self.set_builtin_function_name(method, function_name)?;
            self.set_symbol_property(prototype, symbol, method)?;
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
        }
        Ok(())
    }

    pub(in crate::vm) fn install_async_generator_prototype(
        &mut self,
        prototype: Value,
        constructor: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("next", Native::AsyncGeneratorNext),
            ("return", Native::AsyncGeneratorReturn),
            ("throw", Native::AsyncGeneratorThrow),
        ] {
            let method = realm
                .map(|realm| self.native_with_realm(native, realm, realm))
                .unwrap_or_else(|| self.native_value(native));
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        let constructor_atom = self.runtime_atoms.constructor;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(constructor_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.install_builtin_to_string_tag(prototype, "AsyncGenerator")?;
        Ok(())
    }
}
