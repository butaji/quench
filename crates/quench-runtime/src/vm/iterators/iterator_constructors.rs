//! iterator protocol: iterator constructors.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_iterators(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.install_iterator_objects(program)?;
        let (generator_function_proto, async_generator_function_proto, async_function_proto) =
            self.install_function_prototypes(program)?;
        self.install_generator_prototype(
            self.iteration_prototypes.generator_proto,
            generator_function_proto,
            None,
        )?;
        self.install_iterator_constructor(
            self.core.realm.globals,
            self.iteration_prototypes.iterator_proto,
            None,
        )?;
        self.install_function_constructors([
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
        ])?;
        let native_iterator_next = self.native_value(Native::IteratorNext);
        self.set_named(
            program,
            self.iteration_prototypes.async_from_sync_iterator_proto,
            "next",
            native_iterator_next,
        )
    }

    /// The iterator, generator and async iterator objects and the prototypes of the iterator
    /// kinds, with their `next` methods.
    fn install_iterator_objects(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        self.iteration_prototypes.iterator_proto = self.object();
        self.iteration_prototypes.string_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iteration_prototypes.iterator_proto));
        self.set_builtin_named(
            program,
            self.iteration_prototypes.string_iterator_proto,
            "next",
            Native::StringIteratorNext,
        )?;
        self.iteration_prototypes.regexp_string_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iteration_prototypes.iterator_proto));
        self.set_builtin_named(
            program,
            self.iteration_prototypes.regexp_string_iterator_proto,
            "next",
            Native::RegExpStringIteratorNext,
        )?;
        self.iteration_prototypes.generator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iteration_prototypes.iterator_proto));
        self.iteration_prototypes.async_iterator_proto = self.object();
        self.iteration_prototypes.async_generator_proto = self.core.heap.alloc_object(
            Self::empty_object(self.iteration_prototypes.async_iterator_proto),
        );
        self.iteration_prototypes.async_from_sync_iterator_proto = self.core.heap.alloc_object(
            Self::empty_object(self.iteration_prototypes.async_iterator_proto),
        );
        Ok(())
    }

    /// The prototypes of the generator, async function and async generator functions, returned
    /// as (generator function, async generator function, async function).
    fn install_function_prototypes(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(Value, Value, Value), JsError> {
        let (generator_function_proto, async_generator_function_proto, async_function_proto) =
            self.alloc_function_prototypes();
        self.install_generator_function_constructor(program, generator_function_proto)?;
        self.set_named(
            program,
            async_generator_function_proto,
            "prototype",
            self.iteration_prototypes.async_generator_proto,
        )?;
        let prototype_atom = self.prototype_atom();
        self.set_builtin_constant_attributes(
            async_generator_function_proto,
            PropertyKey::string(prototype_atom),
        );
        self.set_builtin_constant_attributes(
            generator_function_proto,
            PropertyKey::string(prototype_atom),
        );
        let constructor_atom = self.atom_state.runtime_atoms.constructor;
        self.set_builtin_constant_attributes(
            generator_function_proto,
            PropertyKey::string(constructor_atom),
        );
        self.install_async_function_constructors(
            async_function_proto,
            async_generator_function_proto,
        )?;
        Ok((
            generator_function_proto,
            async_generator_function_proto,
            async_function_proto,
        ))
    }

    /// The `constructor` of the async function and async generator prototypes, and the
    /// attributes of the latter's.
    fn install_async_function_constructors(
        &mut self,
        async_function_proto: Value,
        async_generator_function_proto: Value,
    ) -> Result<(), JsError> {
        let native_async_function = self.native_value(Native::AsyncFunction);
        self.set_builtin_value_named(async_function_proto, "constructor", native_async_function)?;
        let native_async_generator_function = self.native_value(Native::AsyncGeneratorFunction);
        self.set_builtin_value_named(
            async_generator_function_proto,
            "constructor",
            native_async_generator_function,
        )?;
        let constructor_atom = self.atom_state.runtime_atoms.constructor;
        self.set_builtin_constant_attributes(
            async_generator_function_proto,
            PropertyKey::string(constructor_atom),
        );
        Ok(())
    }

    /// Fresh prototypes of the generator function, async generator function and async function
    /// kinds, each inheriting from `%Function.prototype%`.
    fn alloc_function_prototypes(&mut self) -> (Value, Value, Value) {
        let generator_function_proto = self
            .heap
            .alloc_object(Self::empty_object(self.prototypes.function_proto));
        let async_generator_function_proto = self
            .heap
            .alloc_object(Self::empty_object(self.prototypes.function_proto));
        let async_function_proto = self
            .heap
            .alloc_object(Self::empty_object(self.prototypes.function_proto));
        (
            generator_function_proto,
            async_generator_function_proto,
            async_function_proto,
        )
    }

    /// The generator function prototype's `prototype` and `constructor` properties.
    fn install_generator_function_constructor(
        &mut self,
        program: &ResidualProgram,
        generator_function_proto: Value,
    ) -> Result<(), JsError> {
        self.set_named(
            program,
            generator_function_proto,
            "prototype",
            self.iteration_prototypes.generator_proto,
        )?;
        let native_generator_function = self.native_value(Native::GeneratorFunction);
        self.set_builtin_value_named(
            generator_function_proto,
            "constructor",
            native_generator_function,
        )
    }

    /// Each function kind's constructor, bound to its prototype (`prototypes`).
    fn install_function_constructors(
        &mut self,
        constructors: [(Native, Value, &str); 3],
    ) -> Result<(), JsError> {
        for (native, prototype, name) in constructors {
            self.core
                .realm
                .intrinsics
                .builtin_prototypes
                .insert((self.core.realm.globals, native), prototype);
            let constructor = self.native_value(native);
            self.core
                .realm
                .intrinsics
                .function_constructors
                .insert((self.core.realm.globals, native), constructor);
            self.set_builtin_function_name(constructor, name)?;
            let function = self.native_value(Native::Function);
            self.object_data_mut(constructor)
                .expect("function constructor")
                .set_proto(function);
            self.set_builtin_value_named(constructor, "prototype", prototype)?;
            let prototype_atom = self.prototype_atom();
            self.set_builtin_fixed_attributes(constructor, PropertyKey::string(prototype_atom));
        }
        Ok(())
    }

    pub(in crate::vm) fn install_iterator_self(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        let prototype_atom = self.prototype_atom();
        self.install_iterator_helper_protos()?;
        self.install_function_iterator_tags(prototype_atom)?;
        self.install_async_iterator_protos(prototype_atom)?;
        self.install_array_iterator_proto(p)?;
        self.install_iterator_symbol_members(p)
    }

    /// The iterator prototype itself, and the helper, wrapper and generator prototypes that the
    /// realm's intrinsics record.
    fn install_iterator_helper_protos(&mut self) -> Result<(), JsError> {
        self.install_iterator_prototype(self.iteration_prototypes.iterator_proto, None)?;
        self.install_builtin_to_string_tag(
            self.iteration_prototypes.string_iterator_proto,
            "String Iterator",
        )?;
        self.install_builtin_to_string_tag(
            self.iteration_prototypes.regexp_string_iterator_proto,
            "RegExp String Iterator",
        )?;
        self.iteration_prototypes.iterator_helper_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iteration_prototypes.iterator_proto));
        self.iteration_prototypes.wrap_for_valid_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iteration_prototypes.iterator_proto));
        self.install_iterator_helper_prototype(
            self.iteration_prototypes.iterator_helper_proto,
            None,
        )?;
        self.install_wrap_for_valid_iterator_prototype(
            self.iteration_prototypes.wrap_for_valid_iterator_proto,
            None,
        )?;
        self.core.realm.intrinsics.iterator_prototypes.insert(
            self.core.realm.globals,
            IteratorRealmPrototypes {
                helper: self.iteration_prototypes.iterator_helper_proto,
                wrapper: self.iteration_prototypes.wrap_for_valid_iterator_proto,
                generator: self.iteration_prototypes.generator_proto,
                async_generator: self.iteration_prototypes.async_generator_proto,
            },
        );
        self.install_builtin_to_string_tag(self.iteration_prototypes.generator_proto, "Generator")?;
        Ok(())
    }

    /// The `Symbol.toStringTag` of each function kind's prototype.
    fn install_function_iterator_tags(&mut self, prototype_atom: Atom) -> Result<(), JsError> {
        for (native, tag) in [
            (Native::AsyncFunction, "AsyncFunction"),
            (Native::GeneratorFunction, "GeneratorFunction"),
            (Native::AsyncGeneratorFunction, "AsyncGeneratorFunction"),
        ] {
            let constructor = self.native_value(native);
            let prototype = self
                .own_property(constructor, prototype_atom)
                .unwrap_or(self.prototypes.object_proto);
            self.install_builtin_to_string_tag(prototype, tag)?;
        }
        Ok(())
    }

    /// The async iterator and async generator prototypes.
    fn install_async_iterator_protos(&mut self, prototype_atom: Atom) -> Result<(), JsError> {
        self.install_async_iterator_prototype(
            self.iteration_prototypes.async_iterator_proto,
            self.prototypes.object_proto,
            None,
        )?;
        let native_async_generator_function = self.native_value(Native::AsyncGeneratorFunction);
        let async_generator_function_prototype = self
            .own_property(native_async_generator_function, prototype_atom)
            .unwrap_or(self.prototypes.function_proto);
        self.install_async_generator_prototype(
            self.iteration_prototypes.async_generator_proto,
            async_generator_function_prototype,
            None,
        )
    }

    /// The array iterator prototype, and the collection iterators.
    fn install_array_iterator_proto(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        self.iteration_prototypes.array_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iteration_prototypes.iterator_proto));
        self.set_builtin_named(
            p,
            self.iteration_prototypes.array_iterator_proto,
            "next",
            Native::ArrayIteratorNext,
        )?;
        let native_array = self.native_value(Native::Array);
        self.set_builtin_value_named(
            self.iteration_prototypes.array_iterator_proto,
            "constructor",
            native_array,
        )?;
        self.install_builtin_to_string_tag(
            self.iteration_prototypes.array_iterator_proto,
            "Array Iterator",
        )?;
        self.install_collection_iterators(p)
    }

    /// The `[Symbol.iterator]` members: the iterator prototypes' `self` method, and the array
    /// and string values methods.
    fn install_iterator_symbol_members(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        let Some(iterator) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::Iterator)
        else {
            return Ok(());
        };
        let native_iterator_self = self.native_value(Native::IteratorSelf);
        self.set_index(
            p,
            self.iteration_prototypes.iterator_proto,
            iterator,
            native_iterator_self,
        )?;
        let native_iterator_self = self.native_value(Native::IteratorSelf);
        self.set_index(
            p,
            self.iteration_prototypes.string_iterator_proto,
            iterator,
            native_iterator_self,
        )?;
        let native_array_values = self.native_value(Native::ArrayValues);
        self.set_symbol_property(self.prototypes.array_proto, iterator, native_array_values)?;
        let native_string_values = self.native_value(Native::StringValues);
        self.set_symbol_property(self.prototypes.string_proto, iterator, native_string_values)?;
        self.set_builtin_method_attributes(
            self.prototypes.array_proto,
            PropertyKey::symbol(iterator),
        );
        self.set_builtin_method_attributes(
            self.prototypes.string_proto,
            PropertyKey::symbol(iterator),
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
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Iterator), prototype);
        let constructor = realm
            .map(|realm| self.native_with_realm(Native::Iterator, realm, realm))
            .unwrap_or_else(|| self.native_value(Native::Iterator));
        self.set_builtin_function_name(constructor, "Iterator")?;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_builtin_fixed_attributes(constructor, PropertyKey::string(prototype_atom));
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
        self.set_iterator_global(global, constructor)
    }

    /// Binds the `Iterator` global to `constructor`.
    fn set_iterator_global(&mut self, global: Value, constructor: Value) -> Result<(), JsError> {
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
