//! iterator protocol: iterator prototype install.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_iterator_prototype(
        &mut self,
        prototype: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        self.name_iterator_accessors(realm)?;
        self.install_iterator_constructor_accessor(prototype, realm)?;
        if let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::ToStringTag) {
            self.set_symbol_property(prototype, symbol, Value::UNDEFINED)?;
            self.install_iterator_tag_accessor(prototype, symbol, realm);
        }
        if let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::Iterator) {
            self.install_iterator_symbol_method(
                prototype,
                symbol,
                Native::IteratorSelf,
                "[Symbol.iterator]",
                realm,
            )?;
        }
        if let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::Dispose) {
            self.install_iterator_symbol_method(
                prototype,
                symbol,
                Native::IteratorDispose,
                "[Symbol.dispose]",
                realm,
            )?;
        }
        self.install_iterator_methods(prototype, realm)
    }

    /// The names of the `constructor` and `Symbol.toStringTag` accessors' functions.
    fn name_iterator_accessors(&mut self, realm: Option<Value>) -> Result<(), JsError> {
        for (native, name) in [
            (
                Native::IteratorPrototypeConstructorGetter,
                "get constructor",
            ),
            (
                Native::IteratorPrototypeConstructorSetter,
                "set constructor",
            ),
            (
                Native::IteratorPrototypeToStringTagGetter,
                "get [Symbol.toStringTag]",
            ),
            (
                Native::IteratorPrototypeToStringTagSetter,
                "set [Symbol.toStringTag]",
            ),
        ] {
            let function = self.native_in(native, realm.unwrap_or(Value::NULL), realm);
            self.set_builtin_function_name(function, name)?;
        }
        Ok(())
    }

    /// The `constructor` accessor of the iterator prototype.
    fn install_iterator_constructor_accessor(
        &mut self,
        prototype: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        let constructor_getter =
            self.native_in(Native::IteratorPrototypeConstructorGetter, realm.unwrap_or(Value::NULL), realm);
        let constructor_setter =
            self.native_in(Native::IteratorPrototypeConstructorSetter, realm.unwrap_or(Value::NULL), realm);
        let constructor_atom = self.atom.runtime.constructor;
        self.set_property_with_attributes(
            prototype,
            constructor_atom,
            Value::UNDEFINED,
            PropertyAttributes::builtin_accessor(Some(constructor_getter), Some(constructor_setter)),
        )?;
        Ok(())
    }

    /// The `Symbol.toStringTag` accessor of the iterator prototype (`symbol`).
    fn install_iterator_tag_accessor(
        &mut self,
        prototype: Value,
        symbol: Value,
        realm: Option<Value>,
    ) {
        let getter = self.native_in(Native::IteratorPrototypeToStringTagGetter, realm.unwrap_or(Value::NULL), realm);
        let setter = self.native_in(Native::IteratorPrototypeToStringTagSetter, realm.unwrap_or(Value::NULL), realm);
        self.set_property_attributes(
            prototype,
            PropertyKey::symbol(symbol),
            PropertyAttributes::builtin_accessor(Some(getter), Some(setter)),
        );
    }

    /// The methods of the iterator prototype, by name.
    fn install_iterator_methods(
        &mut self,
        prototype: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("map", Native::IteratorMap),
            ("filter", Native::IteratorFilter),
            ("take", Native::IteratorTake),
            ("drop", Native::IteratorDrop),
            ("flatMap", Native::IteratorFlatMap),
            ("reduce", Native::IteratorReduce),
            ("toArray", Native::IteratorToArray),
            ("forEach", Native::IteratorForEach),
            ("every", Native::IteratorEvery),
            ("find", Native::IteratorFind),
            ("some", Native::IteratorSome),
        ] {
            let method = self.native_in(native, realm.unwrap_or(Value::NULL), realm);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        Ok(())
    }

    pub(super) fn install_iterator_symbol_method(
        &mut self,
        prototype: Value,
        symbol: Value,
        native: Native,
        name: &str,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        let method = self.native_in(native, realm.unwrap_or(Value::NULL), realm);
        self.set_builtin_function_name(method, name)?;
        self.set_key_with_attributes(
            prototype,
            PropertyKey::symbol(symbol),
            method,
            PropertyAttributes::BUILTIN,
        )?;
        Ok(())
    }
}
