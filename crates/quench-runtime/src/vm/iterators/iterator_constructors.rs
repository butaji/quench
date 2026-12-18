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
        self.install_generator_prototype(self.proto.generator, generator_function_proto, None)?;
        self.install_iterator_constructor(self.realm.globals, self.proto.iterator, None)?;
        self.install_function_constructors([
            (Native::AsyncFunction, async_function_proto, crate::vm::static_atoms::static_atom!("AsyncFunction")),
            (
                Native::GeneratorFunction,
                generator_function_proto,
                crate::vm::static_atoms::static_atom!("GeneratorFunction"),
            ),
            (
                Native::AsyncGeneratorFunction,
                async_generator_function_proto,
                crate::vm::static_atoms::static_atom!("AsyncGeneratorFunction"),
            ),
        ])?;
        let native_iterator_next = self.native_value(Native::IteratorNext);
        self.set_named(
            program,
            self.proto.async_from_sync_iterator,
            crate::vm::static_atoms::static_atom!("next"),
            native_iterator_next,
        )
    }

    /// The iterator, generator and async iterator objects and the prototypes of the iterator
    /// kinds, with their `next` methods.
    fn install_iterator_objects(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        self.proto.iterator = self.object();
        self.proto.string_iterator = self
            .heap
            .alloc_object(Self::empty_object(self.proto.iterator));
        self.set_builtin_named(
            program,
            self.proto.string_iterator,
            crate::vm::static_atoms::static_atom!("next"),
            Native::StringIteratorNext,
        )?;
        self.proto.regexp_string_iterator = self
            .heap
            .alloc_object(Self::empty_object(self.proto.iterator));
        self.set_builtin_named(
            program,
            self.proto.regexp_string_iterator,
            crate::vm::static_atoms::static_atom!("next"),
            Native::RegExpStringIteratorNext,
        )?;
        self.proto.generator = self
            .heap
            .alloc_object(Self::empty_object(self.proto.iterator));
        self.proto.async_iterator = self.object();
        self.proto.async_generator = self
            .heap
            .alloc_object(Self::empty_object(self.proto.async_iterator));
        self.proto.async_from_sync_iterator = self
            .heap
            .alloc_object(Self::empty_object(self.proto.async_iterator));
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
            crate::vm::static_atoms::static_atom!("prototype"),
            self.proto.async_generator,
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
        let constructor_atom = self.atom.runtime.constructor;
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
        self.set_builtin_value_named(async_function_proto, crate::vm::static_atoms::static_atom!("constructor"), native_async_function)?;
        let native_async_generator_function = self.native_value(Native::AsyncGeneratorFunction);
        self.set_builtin_value_named(
            async_generator_function_proto,
            crate::vm::static_atoms::static_atom!("constructor"),
            native_async_generator_function,
        )?;
        let constructor_atom = self.atom.runtime.constructor;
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
            .alloc_object(Self::empty_object(self.proto.function));
        let async_generator_function_proto = self
            .heap
            .alloc_object(Self::empty_object(self.proto.function));
        let async_function_proto = self
            .heap
            .alloc_object(Self::empty_object(self.proto.function));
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
            crate::vm::static_atoms::static_atom!("prototype"),
            self.proto.generator,
        )?;
        let native_generator_function = self.native_value(Native::GeneratorFunction);
        self.set_builtin_value_named(
            generator_function_proto,
            crate::vm::static_atoms::static_atom!("constructor"),
            native_generator_function,
        )
    }

    /// Each function kind's constructor, bound to its prototype (`prototypes`).
    fn install_function_constructors(
        &mut self,
        constructors: [(Native, Value, Atom); 3],
    ) -> Result<(), JsError> {
        for (native, prototype, name) in constructors {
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
            self.heap
                .object_mutation(constructor)
                .expect("function constructor")
                .set_prototype(function);
            self.set_frozen_prototype(constructor, prototype)?;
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
        self.install_iterator_prototype(self.proto.iterator, None)?;
        self.install_builtin_to_string_tag(self.proto.string_iterator, "String Iterator")?;
        self.install_builtin_to_string_tag(
            self.proto.regexp_string_iterator,
            "RegExp String Iterator",
        )?;
        self.proto.iterator_helper = self
            .heap
            .alloc_object(Self::empty_object(self.proto.iterator));
        self.proto.wrap_for_valid_iterator = self
            .heap
            .alloc_object(Self::empty_object(self.proto.iterator));
        self.install_iterator_helper_prototype(self.proto.iterator_helper, None)?;
        self.install_wrap_for_valid_iterator_prototype(self.proto.wrap_for_valid_iterator, None)?;
        self.realm.intrinsics.iterator_prototypes.insert(
            self.realm.globals,
            IteratorRealmPrototypes {
                helper: self.proto.iterator_helper,
                wrapper: self.proto.wrap_for_valid_iterator,
                generator: self.proto.generator,
                async_generator: self.proto.async_generator,
            },
        );
        self.install_builtin_to_string_tag(self.proto.generator, "Generator")?;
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
                .unwrap_or(self.proto.object);
            self.install_builtin_to_string_tag(prototype, tag)?;
        }
        Ok(())
    }

    /// The async iterator and async generator prototypes.
    fn install_async_iterator_protos(&mut self, prototype_atom: Atom) -> Result<(), JsError> {
        self.install_async_iterator_prototype(self.proto.async_iterator, self.proto.object, None)?;
        let native_async_generator_function = self.native_value(Native::AsyncGeneratorFunction);
        let async_generator_function_prototype = self
            .own_property(native_async_generator_function, prototype_atom)
            .unwrap_or(self.proto.function);
        self.install_async_generator_prototype(
            self.proto.async_generator,
            async_generator_function_prototype,
            None,
        )
    }

    /// The array iterator prototype, and the collection iterators.
    fn install_array_iterator_proto(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        self.proto.array_iterator = self
            .heap
            .alloc_object(Self::empty_object(self.proto.iterator));
        self.set_builtin_named(
            p,
            self.proto.array_iterator,
            crate::vm::static_atoms::static_atom!("next"),
            Native::ArrayIteratorNext,
        )?;
        let native_array = self.native_value(Native::Array);
        self.set_builtin_value_named(self.proto.array_iterator, crate::vm::static_atoms::static_atom!("constructor"), native_array)?;
        self.install_builtin_to_string_tag(self.proto.array_iterator, "Array Iterator")?;
        self.install_collection_iterators(p)
    }

    /// The `[Symbol.iterator]` members: the iterator prototypes' `self` method, and the array
    /// and string values methods.
    fn install_iterator_symbol_members(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        let Some(iterator) = self.well_known_symbols.get(WellKnownSymbol::Iterator) else {
            return Ok(());
        };
        let native_iterator_self = self.native_value(Native::IteratorSelf);
        self.set_index(p, self.proto.iterator, iterator, native_iterator_self)?;
        let native_iterator_self = self.native_value(Native::IteratorSelf);
        self.set_index(
            p,
            self.proto.string_iterator,
            iterator,
            native_iterator_self,
        )?;
        let native_array_values = self.native_value(Native::ArrayValues);
        self.set_key_with_attributes(
            self.proto.array,
            PropertyKey::symbol(iterator),
            native_array_values,
            PropertyAttributes::BUILTIN,
        )?;
        let native_string_values = self.native_value(Native::StringValues);
        self.set_key_with_attributes(
            self.proto.string,
            PropertyKey::symbol(iterator),
            native_string_values,
            PropertyAttributes::BUILTIN,
        )?;
        Ok(())
    }

    pub(in crate::vm) fn install_iterator_helper_prototype(
        &mut self,
        prototype: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        for (name, native) in [
            (crate::vm::static_atoms::static_atom!("next"), Native::IteratorHelperNext),
            (crate::vm::static_atoms::static_atom!("return"), Native::IteratorHelperReturn),
        ] {
            let method = self.named_native_in(native, realm.unwrap_or(Value::NULL), realm, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn install_wrap_for_valid_iterator_prototype(
        &mut self,
        prototype: Value,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        let next = self.named_native_in(Native::IteratorProtocolNext, realm.unwrap_or(Value::NULL), realm, crate::vm::static_atoms::static_atom!("next"))?;
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("next"), next)?;
        let return_method = self.named_native_in(Native::IteratorProtocolReturn, realm.unwrap_or(Value::NULL), realm, crate::vm::static_atoms::static_atom!("return"))?;
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("return"), return_method)?;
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
            .map(|realm| self.native_in(Native::Iterator, realm, Some(realm)))
            .unwrap_or_else(|| self.native_value(Native::Iterator));
        self.set_builtin_function_name(constructor, crate::vm::static_atoms::static_atom!("Iterator"))?;
        self.set_frozen_prototype(constructor, prototype)?;
        let from = realm
            .map(|realm| self.native_in(Native::IteratorFrom, realm, Some(realm)))
            .unwrap_or_else(|| self.native_value(Native::IteratorFrom));
        self.set_builtin_function_name(from, crate::vm::static_atoms::static_atom!("from"))?;
        self.set_builtin_value_named(constructor, crate::vm::static_atoms::static_atom!("from"), from)?;
        for (name, native) in [
            (crate::vm::static_atoms::static_atom!("concat"), Native::IteratorConcat),
            (crate::vm::static_atoms::static_atom!("zip"), Native::IteratorZip),
            (crate::vm::static_atoms::static_atom!("zipKeyed"), Native::IteratorZipKeyed),
        ] {
            let method = self.named_native_in(native, realm.unwrap_or(Value::NULL), realm, name)?;
            self.set_builtin_value_named(constructor, name, method)?;
        }
        self.set_iterator_global(global, constructor)
    }

    /// Binds the `Iterator` global to `constructor`.
    fn set_iterator_global(&mut self, global: Value, constructor: Value) -> Result<(), JsError> {
        let iterator_atom = crate::vm::static_atoms::static_atom!("Iterator");
        self.set_property_with_attributes(
            global,
            iterator_atom,
            constructor,
            PropertyAttributes::BUILTIN,
        )?;
        Ok(())
    }
}
