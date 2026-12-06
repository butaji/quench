use super::native_rows::Holder;
use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(super) fn object_define_properties(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let target = self
            .heap
            .root(args.first().copied().unwrap_or(Value::UNDEFINED));
        let input = self
            .heap
            .root(args.get(1).copied().unwrap_or(Value::UNDEFINED));
        let mut descriptors_root = None;
        let mut keys = Vec::new();
        let mut definitions = Vec::new();
        let outcome = self.define_properties_rooted(
            p,
            target,
            input,
            &mut descriptors_root,
            &mut keys,
            &mut definitions,
        );
        for (_, descriptor) in definitions {
            descriptor.release(&mut self.core.heap);
        }
        for key in keys {
            self.core.heap.release_root(key);
        }
        for root in [Some(target), Some(input), descriptors_root]
            .into_iter()
            .flatten()
        {
            self.core.heap.release_root(root);
        }
        outcome
    }

    /// `object_define_properties` with its operands rooted: the descriptors object is boxed and its
    /// enumerable own properties are collected as descriptors, which are then defined on `target`.
    /// The roots taken on the way are left in `descriptors_root`, `keys` and `definitions` for the
    /// caller to release.
    fn define_properties_rooted(
        &mut self,
        p: &ResidualProgram,
        target: crate::heap::RootId,
        input: crate::heap::RootId,
        descriptors_root: &mut Option<crate::heap::RootId>,
        keys: &mut Vec<crate::heap::RootId>,
        definitions: &mut Vec<(
            crate::heap::RootId,
            super::property_definition::RootedPropertyDescriptor,
        )>,
    ) -> Result<Value, JsError> {
        if !self.is_object_like(self.core.heap.root_value(target).unwrap()) {
            return Err(self.type_error(p, "defineProperties target is not an object".into()));
        }
        let descriptors = self.core.heap.root_value(input).unwrap();
        let descriptors = self.box_object_or_type_error(p, descriptors)?;
        let descriptors = self.core.heap.root(descriptors);
        *descriptors_root = Some(descriptors);
        let object = self.core.heap.root_value(descriptors).unwrap();
        *keys = self
            .object_own_key_values(p, object)?
            .into_iter()
            .map(|key| self.core.heap.root(key))
            .collect();
        self.collect_enumerable_definitions(p, descriptors, keys, definitions)?;
        self.define_collected_properties(p, target, definitions)?;
        Ok(self.core.heap.root_value(target).unwrap())
    }

    /// Reads the descriptor of each of `keys` on the object rooted `descriptors` that is enumerable,
    /// and adds the rooted descriptor object it holds to `definitions`.
    fn collect_enumerable_definitions(
        &mut self,
        p: &ResidualProgram,
        descriptors: crate::heap::RootId,
        keys: &[crate::heap::RootId],
        definitions: &mut Vec<(
            crate::heap::RootId,
            super::property_definition::RootedPropertyDescriptor,
        )>,
    ) -> Result<(), JsError> {
        for &key in keys {
            let object = self.core.heap.root_value(descriptors).unwrap();
            let property = self.core.heap.root_value(key).unwrap();
            let current = self.object_get_own_property_descriptor(p, &[object, property])?;
            if current.is_undefined()
                || !self.descriptor_flag(current, self.atom_state.runtime_atoms.enumerable)
            {
                continue;
            }
            let object = self.core.heap.root_value(descriptors).unwrap();
            let property = self.core.heap.root_value(key).unwrap();
            let view = self.get_index(p, object, property)?;
            let record = self.to_property_descriptor(p, view)?;
            definitions.push((
                key,
                super::property_definition::RootedPropertyDescriptor::new(
                    &mut self.core.heap,
                    record,
                ),
            ));
        }
        Ok(())
    }

    /// Defines each collected descriptor of `definitions` on the object rooted `target`, in order.
    fn define_collected_properties(
        &mut self,
        p: &ResidualProgram,
        target: crate::heap::RootId,
        definitions: &[(
            crate::heap::RootId,
            super::property_definition::RootedPropertyDescriptor,
        )],
    ) -> Result<(), JsError> {
        for (key, descriptor) in definitions {
            let object = self.core.heap.root_value(target).unwrap();
            let property = self.core.heap.root_value(*key).unwrap();
            self.define_property_or_throw(
                p,
                object,
                property,
                descriptor.resolve(&self.core.heap),
            )?;
        }
        Ok(())
    }

    /// The `Proxy` constructor, built when script first observes the global `Proxy`.
    pub(super) fn install_proxy(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let proxy = self.native_value(Native::Proxy);
        self.set_builtin_function_name(proxy, "Proxy")?;
        self.set_builtin_named(program, proxy, "revocable", Native::ProxyRevocable)?;
        self.seal_initialized_intrinsic(proxy);
        self.global(program, "Proxy", proxy)
    }

    /// The `caller` and `arguments` of the function prototype: undefined data properties whose
    /// accessors throw a TypeError.
    fn install_restricted_function_properties(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let throw_type_error = self.throw_type_error_for_current_realm();
        for name in ["caller", "arguments"] {
            let atom = self.intern_atom(name);
            self.set_named(
                program,
                self.prototypes.function_proto,
                name,
                Value::UNDEFINED,
            )?;
            self.set_property_attributes(
                self.prototypes.function_proto,
                property_key::PropertyKey::string(atom),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: true,
                    getter: Some(throw_type_error),
                    setter: Some(throw_type_error),
                },
            );
        }
        Ok(())
    }

    pub(super) fn install_object(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let object = self.native_value(Native::Object);
        self.set_builtin_function_name(object, "Object")?;
        self.set_named(program, object, "prototype", self.prototypes.object_proto)?;
        let prototype = self.prototype_atom();
        self.set_property_attributes(
            object,
            super::property_key::PropertyKey::string(prototype),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_builtin_named(
            program,
            self.prototypes.object_proto,
            "constructor",
            Native::Object,
        )?;
        self.install_native_rows(
            program,
            self.prototypes.function_proto,
            Holder::FunctionPrototype,
        )?;
        self.install_restricted_function_properties(program)?;
        let proxy = self.native_value(Native::Proxy);
        self.set_builtin_function_name(proxy, "Proxy")?;
        self.install_native_rows(program, proxy, Holder::ProxyConstructor)?;
        self.global(program, "Proxy", proxy)?;
        self.install_object_prototype_methods(program, self.prototypes.object_proto, None)?;
        self.install_native_rows(program, object, Holder::ObjectConstructor)?;
        self.global(program, "Object", object)
    }
}
