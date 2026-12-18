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
                crate::vm::static_atoms::static_atom!("[Symbol.iterator]"),
                realm,
            )?;
        }
        if let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::Dispose) {
            self.install_iterator_symbol_method(
                prototype,
                symbol,
                Native::IteratorDispose,
                crate::vm::static_atoms::static_atom!("[Symbol.dispose]"),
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
                crate::vm::static_atoms::static_atom!("get constructor"),
            ),
            (
                Native::IteratorPrototypeConstructorSetter,
                crate::vm::static_atoms::static_atom!("set constructor"),
            ),
            (
                Native::IteratorPrototypeToStringTagGetter,
                crate::vm::static_atoms::static_atom!("get [Symbol.toStringTag]"),
            ),
            (
                Native::IteratorPrototypeToStringTagSetter,
                crate::vm::static_atoms::static_atom!("set [Symbol.toStringTag]"),
            ),
        ] {
            self.named_native_in(native, realm.unwrap_or(Value::NULL), realm, name)?;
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
            (crate::vm::static_atoms::static_atom!("map"), Native::IteratorMap),
            (crate::vm::static_atoms::static_atom!("filter"), Native::IteratorFilter),
            (crate::vm::static_atoms::static_atom!("take"), Native::IteratorTake),
            (crate::vm::static_atoms::static_atom!("drop"), Native::IteratorDrop),
            (crate::vm::static_atoms::static_atom!("flatMap"), Native::IteratorFlatMap),
            (crate::vm::static_atoms::static_atom!("reduce"), Native::IteratorReduce),
            (crate::vm::static_atoms::static_atom!("toArray"), Native::IteratorToArray),
            (crate::vm::static_atoms::static_atom!("forEach"), Native::IteratorForEach),
            (crate::vm::static_atoms::static_atom!("every"), Native::IteratorEvery),
            (crate::vm::static_atoms::static_atom!("find"), Native::IteratorFind),
            (crate::vm::static_atoms::static_atom!("some"), Native::IteratorSome),
        ] {
            let method = self.named_native_in(native, realm.unwrap_or(Value::NULL), realm, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        Ok(())
    }

    pub(super) fn install_iterator_symbol_method(
        &mut self,
        prototype: Value,
        symbol: Value,
        native: Native,
        name: Atom,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        let method = self.named_native_in(native, realm.unwrap_or(Value::NULL), realm, name)?;
        self.set_key_with_attributes(
            prototype,
            PropertyKey::symbol(symbol),
            method,
            PropertyAttributes::BUILTIN,
        )?;
        Ok(())
    }
}
