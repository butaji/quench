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
            (crate::vm::static_atoms::static_atom!("next"), Native::GeneratorNext),
            (crate::vm::static_atoms::static_atom!("return"), Native::GeneratorReturn),
            (crate::vm::static_atoms::static_atom!("throw"), Native::GeneratorThrow),
        ] {
            let method = self.named_native_in(native, realm.unwrap_or(Value::NULL), realm, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        Ok(())
    }

    pub(super) fn install_generator_constructor(
        &mut self,
        prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        let constructor_atom = self.atom.runtime.constructor;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(constructor_atom),
            PropertyAttributes::READ_ONLY,
        );
        Ok(())
    }

    pub(super) fn install_generator_to_string_tag(
        &mut self,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.install_to_string_tag_if_present(prototype, "Generator")
    }

    pub(in crate::vm) fn install_async_iterator_prototype(
        &mut self,
        prototype: Value,
        parent: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        self.heap
            .object_mutation(prototype)
            .expect("async iterator prototype is an object")
            .set_prototype(parent);
        for (symbol_name, native, function_name) in [
            (crate::vm::static_atoms::static_atom!("asyncIterator"),
                Native::AsyncIteratorSelf,
                crate::vm::static_atoms::static_atom!("[Symbol.asyncIterator]"),
            ),
            (crate::vm::static_atoms::static_atom!("asyncDispose"),
                Native::AsyncIteratorDispose,
                crate::vm::static_atoms::static_atom!("[Symbol.asyncDispose]"),
            ),
        ] {
            let Some(symbol) = self.well_known_symbols.named(symbol_name) else {
                continue;
            };
            let method = self.named_native_in(native, realm.unwrap_or(Value::NULL), realm, function_name)?;
            self.set_key_with_attributes(
                prototype,
                PropertyKey::symbol(symbol),
                method,
                PropertyAttributes::BUILTIN,
            )?;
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
            (crate::vm::static_atoms::static_atom!("next"), Native::AsyncGeneratorNext),
            (crate::vm::static_atoms::static_atom!("return"), Native::AsyncGeneratorReturn),
            (crate::vm::static_atoms::static_atom!("throw"), Native::AsyncGeneratorThrow),
        ] {
            let method = self.named_native_in(native, realm.unwrap_or(Value::NULL), realm, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        let constructor_atom = self.atom.runtime.constructor;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(constructor_atom),
            PropertyAttributes::READ_ONLY,
        );
        self.install_builtin_to_string_tag(prototype, "AsyncGenerator")?;
        Ok(())
    }
}
