//! iterator protocol: iterator constructors.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_iterators(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        self.iterator_proto = self.object();
        self.string_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iterator_proto));
        self.set_builtin_named(
            program,
            self.string_iterator_proto,
            "next",
            Native::StringIteratorNext,
        )?;
        self.regexp_string_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iterator_proto));
        self.set_builtin_named(
            program,
            self.regexp_string_iterator_proto,
            "next",
            Native::RegExpStringIteratorNext,
        )?;
        self.generator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iterator_proto));
        self.async_iterator_proto = self.object();
        self.async_generator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.async_iterator_proto));
        self.async_from_sync_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.async_iterator_proto));
        let generator_function_proto = self
            .heap
            .alloc_object(Self::empty_object(self.function_proto));
        let async_generator_function_proto = self
            .heap
            .alloc_object(Self::empty_object(self.function_proto));
        let async_function_proto = self
            .heap
            .alloc_object(Self::empty_object(self.function_proto));
        self.set_named(
            program,
            generator_function_proto,
            "prototype",
            self.generator_proto,
        )?;
        let native_generator_function = self.native_value(Native::GeneratorFunction);
        self.set_builtin_value_named(
            generator_function_proto,
            "constructor",
            native_generator_function,
        )?;
        let constructor_atom = self.runtime_atoms.constructor;
        self.set_named(
            program,
            async_generator_function_proto,
            "prototype",
            self.async_generator_proto,
        )?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            async_generator_function_proto,
            PropertyKey::string(prototype_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_property_attributes(
            generator_function_proto,
            PropertyKey::string(prototype_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_property_attributes(
            generator_function_proto,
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
        let native_async_function = self.native_value(Native::AsyncFunction);
        self.set_builtin_value_named(
            async_function_proto,
            "constructor",
            native_async_function,
        )?;
        let native_async_generator_function = self.native_value(Native::AsyncGeneratorFunction);
        self.set_builtin_value_named(
            async_generator_function_proto,
            "constructor",
            native_async_generator_function,
        )?;
        self.set_property_attributes(
            async_generator_function_proto,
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
        self.install_generator_prototype(self.generator_proto, generator_function_proto, None)?;
        self.install_iterator_constructor(self.realm.globals, self.iterator_proto, None)?;
        for (native, prototype, name) in [
            (Native::AsyncFunction, async_function_proto, "AsyncFunction"),
            (
                Native::GeneratorFunction,
                generator_function_proto,
                "GeneratorFunction",
            ),
            (
                Native::AsyncGeneratorFunction,
                async_generator_function_proto,
                "AsyncGeneratorFunction",
            ),
        ] {
            self.realm
                .intrinsics
                .builtin_prototypes
                .insert((self.realm.globals, native), prototype);
            let constructor = self.native_value(native);
            self.realm
                .intrinsics
                .function_constructors
                .insert((self.realm.globals, native), constructor);
            self.set_builtin_function_name(constructor, name)?;
            let function = self.native_value(Native::Function);
            self.object_data_mut(constructor)
                .expect("function constructor")
                .set_proto(function);
            self.set_builtin_value_named(constructor, "prototype", prototype)?;
            let prototype_atom = self.prototype_atom();
            self.set_property_attributes(
                constructor,
                PropertyKey::string(prototype_atom),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        let native_iterator_next = self.native_value(Native::IteratorNext);
        self.set_named(
            program,
            self.async_from_sync_iterator_proto,
            "next",
            native_iterator_next,
        )
    }

    pub(in crate::vm) fn install_iterator_self(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        let prototype_atom = self.prototype_atom();
        self.install_iterator_prototype(self.iterator_proto, None)?;
        self.install_builtin_to_string_tag(self.string_iterator_proto, "String Iterator")?;
        self.install_builtin_to_string_tag(
            self.regexp_string_iterator_proto,
            "RegExp String Iterator",
        )?;
        self.iterator_helper_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iterator_proto));
        self.wrap_for_valid_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iterator_proto));
        self.install_iterator_helper_prototype(self.iterator_helper_proto, None)?;
        self.install_wrap_for_valid_iterator_prototype(self.wrap_for_valid_iterator_proto, None)?;
        self.realm.intrinsics.iterator_prototypes.insert(
            self.realm.globals,
            IteratorRealmPrototypes {
                helper: self.iterator_helper_proto,
                wrapper: self.wrap_for_valid_iterator_proto,
                generator: self.generator_proto,
                async_generator: self.async_generator_proto,
            },
        );
        self.install_builtin_to_string_tag(self.generator_proto, "Generator")?;
        for (native, tag) in [
            (Native::AsyncFunction, "AsyncFunction"),
            (Native::GeneratorFunction, "GeneratorFunction"),
            (Native::AsyncGeneratorFunction, "AsyncGeneratorFunction"),
        ] {
            let constructor = self.native_value(native);
            let prototype = self
                .own_property(constructor, prototype_atom)
                .unwrap_or(self.object_proto);
            self.install_builtin_to_string_tag(prototype, tag)?;
        }
        self.install_async_iterator_prototype(
            self.async_iterator_proto,
            self.object_proto,
            None,
        )?;
        let native_async_generator_function = self.native_value(Native::AsyncGeneratorFunction);
        let async_generator_function_prototype = self
            .own_property(
                native_async_generator_function,
                prototype_atom,
            )
            .unwrap_or(self.function_proto);
        self.install_async_generator_prototype(
            self.async_generator_proto,
            async_generator_function_prototype,
            None,
        )?;
        self.array_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iterator_proto));
        self.set_builtin_named(
            p,
            self.array_iterator_proto,
            "next",
            Native::ArrayIteratorNext,
        )?;
        let native_array = self.native_value(Native::Array);
        self.set_builtin_value_named(
            self.array_iterator_proto,
            "constructor",
            native_array,
        )?;
        self.install_builtin_to_string_tag(self.array_iterator_proto, "Array Iterator")?;
        self.install_collection_iterators(p)?;
        let Some(iterator) = self.well_known_symbols.get(WellKnownSymbol::Iterator) else {
            return Ok(());
        };
        let native_iterator_self = self.native_value(Native::IteratorSelf);
        self.set_index(
            p,
            self.iterator_proto,
            iterator,
            native_iterator_self,
        )?;
        let native_iterator_self = self.native_value(Native::IteratorSelf);
        self.set_index(
            p,
            self.string_iterator_proto,
            iterator,
            native_iterator_self,
        )?;
        let native_array_values = self.native_value(Native::ArrayValues);
        self.set_symbol_property(
            self.array_proto,
            iterator,
            native_array_values,
        )?;
        let native_string_values = self.native_value(Native::StringValues);
        self.set_symbol_property(
            self.string_proto,
            iterator,
            native_string_values,
        )?;
        self.set_property_attributes(
            self.array_proto,
            PropertyKey::symbol(iterator),
            PropertyAttributes {
                writable: true,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_property_attributes(
            self.string_proto,
            PropertyKey::symbol(iterator),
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

    pub(in crate::vm) fn install_iterator_helper_prototype(
        &mut self,
        prototype: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("next", Native::IteratorHelperNext),
            ("return", Native::IteratorHelperReturn),
        ] {
            let method = self.iterator_native(native, realm);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn install_wrap_for_valid_iterator_prototype(
        &mut self,
        prototype: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        let next = self.iterator_native(Native::IteratorProtocolNext, realm);
        self.set_builtin_function_name(next, "next")?;
        self.set_builtin_value_named(prototype, "next", next)?;
        let return_method = self.iterator_native(Native::IteratorProtocolReturn, realm);
        self.set_builtin_function_name(return_method, "return")?;
        self.set_builtin_value_named(prototype, "return", return_method)?;
        Ok(())
    }

    pub(in crate::vm) fn install_iterator_constructor(
        &mut self,
        global: Value,
        prototype: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Iterator), prototype);
        let constructor = realm
            .map(|realm| self.native_with_realm(Native::Iterator, realm, realm))
            .unwrap_or_else(|| self.native_value(Native::Iterator));
        self.set_builtin_function_name(constructor, "Iterator")?;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        let from = realm
            .map(|realm| self.native_with_realm(Native::IteratorFrom, realm, realm))
            .unwrap_or_else(|| self.native_value(Native::IteratorFrom));
        self.set_builtin_function_name(from, "from")?;
        self.set_builtin_value_named(constructor, "from", from)?;
        for (name, native) in [
            ("concat", Native::IteratorConcat),
            ("zip", Native::IteratorZip),
            ("zipKeyed", Native::IteratorZipKeyed),
        ] {
            let method = self.iterator_native(native, realm);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(constructor, name, method)?;
        }
        let iterator_atom = self.intern_atom("Iterator");
        self.set_property_with_attributes(
            global,
            iterator_atom,
            constructor,
            PropertyAttributes {
                writable: true,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        )?;
        Ok(())
    }
}
