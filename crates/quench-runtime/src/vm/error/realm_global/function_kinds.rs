//! error objects: realm global, the function-kind constructors.

use super::*;

/// The function-kind constructors a realm installs, in installation order.
const FUNCTION_KIND_CONSTRUCTORS: [(Atom, Native); 3] = [
    (crate::vm::static_atoms::static_atom!("AsyncFunction"), Native::AsyncFunction),
    (crate::vm::static_atoms::static_atom!("GeneratorFunction"), Native::GeneratorFunction),
    (crate::vm::static_atoms::static_atom!("AsyncGeneratorFunction"), Native::AsyncGeneratorFunction),
];

impl Vm {
    /// Installs the `AsyncFunction`, `GeneratorFunction` and `AsyncGeneratorFunction`
    /// constructors and their prototypes, then the async generator prototype's methods.
    pub(super) fn install_function_kind_constructors(
        &mut self,
        global: Value,
        function: Value,
        realm_generator_proto: Value,
        realm_async_generator_proto: Value,
    ) -> Result<(), JsError> {
        let generator_protos = (realm_generator_proto, realm_async_generator_proto);
        let prototypes = FUNCTION_KIND_CONSTRUCTORS.map(|_| {
            self.heap
                .alloc_object(Self::empty_object(self.proto.function))
        });
        for ((name, native), prototype) in FUNCTION_KIND_CONSTRUCTORS.into_iter().zip(prototypes) {
            self.install_function_kind_constructor(
                global,
                function,
                name,
                native,
                prototype,
                generator_protos,
            )?;
        }
        let async_generator_function_prototype =
            self.realm.intrinsics.builtin_prototypes[&(global, Native::AsyncGeneratorFunction)];
        self.install_async_generator_prototype(
            realm_async_generator_proto,
            async_generator_function_prototype,
            Some(global),
        )
    }

    /// Installs one function-kind constructor `name` with its `prototype` object.
    fn install_function_kind_constructor(
        &mut self,
        global: Value,
        function: Value,
        name: Atom,
        native: Native,
        prototype: Value,
        generator_protos: (Value, Value),
    ) -> Result<(), JsError> {
        let (realm_generator_proto, realm_async_generator_proto) = generator_protos;
        self.create_function_kind_constructor(global, function, name, native, prototype)?;
        if native == Native::GeneratorFunction {
            self.install_generator_function_prototype(global, prototype, realm_generator_proto)?;
        }
        if matches!(
            native,
            Native::GeneratorFunction | Native::AsyncGeneratorFunction
        ) {
            let constructor_atom = self.atom.runtime.constructor;
            self.set_property_attributes(
                prototype,
                PropertyKey::string(constructor_atom),
                PropertyAttributes::READ_ONLY,
            );
        }
        if native == Native::AsyncGeneratorFunction {
            self.install_async_generator_function_prototype(
                prototype,
                realm_async_generator_proto,
            )?;
        }
        self.install_builtin_to_string_tag(prototype, crate::vm::static_atoms::name_text(name))
    }

    /// Creates the constructor `name` of a function kind, registered as that kind's intrinsic
    /// with `prototype` as its `prototype` and `constructor` as the prototype's `constructor`.
    fn create_function_kind_constructor(
        &mut self,
        global: Value,
        function: Value,
        name: Atom,
        native: Native,
        prototype: Value,
    ) -> Result<Value, JsError> {
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, native), prototype);
        let constructor = self.named_native_in(native, global, Some(global), name)?;
        self.realm
            .intrinsics
            .function_constructors
            .insert((global, native), constructor);
        self.heap
            .object_mutation(constructor)
            .expect("realm dynamic function")
            .set_prototype(function);
        self.link_frozen_constructor(constructor, prototype)?;
        Ok(constructor)
    }

    /// The `prototype` of `GeneratorFunction.prototype`: the generator prototype, configurable.
    fn install_generator_function_prototype(
        &mut self,
        global: Value,
        prototype: Value,
        realm_generator_proto: Value,
    ) -> Result<(), JsError> {
        self.install_generator_prototype(realm_generator_proto, prototype, Some(global))?;
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("prototype"), realm_generator_proto)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            prototype,
            PropertyKey::string(prototype_atom),
            PropertyAttributes::READ_ONLY,
        );
        Ok(())
    }

    /// The `prototype` and `constructor` of `AsyncGeneratorFunction.prototype`, both configurable.
    fn install_async_generator_function_prototype(
        &mut self,
        prototype: Value,
        realm_async_generator_proto: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("prototype"), realm_async_generator_proto)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            prototype,
            PropertyKey::string(prototype_atom),
            PropertyAttributes::READ_ONLY,
        );
        let constructor_atom = self.atom.runtime.constructor;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(constructor_atom),
            PropertyAttributes::READ_ONLY,
        );
        Ok(())
    }
}
