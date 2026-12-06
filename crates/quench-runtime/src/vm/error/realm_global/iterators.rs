//! error objects: realm global, the iterator prototypes.

use super::*;

impl Vm {
    /// Installs the realm's iterator prototypes (`Iterator`, its helper and wrapper prototypes,
    /// and the generator and async generator prototypes), returning the last two.
    pub(super) fn install_iterator_intrinsics(
        &mut self,
        global: Value,
        object_prototype: Value,
    ) -> Result<(Value, Value), JsError> {
        let realm_iterator_proto = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_iterator_constructor(global, realm_iterator_proto, Some(global))?;
        self.install_iterator_prototype(realm_iterator_proto, Some(global))?;
        let realm_iterator_helper_proto = self
            .heap
            .alloc_object(Self::empty_object(realm_iterator_proto));
        let realm_wrap_for_valid_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(realm_iterator_proto));
        self.install_iterator_helper_prototype(realm_iterator_helper_proto, Some(global))?;
        self.install_wrap_for_valid_iterator_prototype(
            realm_wrap_for_valid_iterator_proto,
            Some(global),
        )?;
        let realm_generator_proto = self
            .heap
            .alloc_object(Self::empty_object(realm_iterator_proto));
        let realm_async_generator_proto =
            self.install_async_generator_protos(global, object_prototype)?;
        self.core.realm.intrinsics.iterator_prototypes.insert(
            global,
            IteratorRealmPrototypes {
                helper: realm_iterator_helper_proto,
                wrapper: realm_wrap_for_valid_iterator_proto,
                generator: realm_generator_proto,
                async_generator: realm_async_generator_proto,
            },
        );
        Ok((realm_generator_proto, realm_async_generator_proto))
    }

    /// Installs the async iterator prototype and the async generator prototype that inherits from
    /// it, returning the latter.
    fn install_async_generator_protos(
        &mut self,
        global: Value,
        object_prototype: Value,
    ) -> Result<Value, JsError> {
        let realm_async_iterator_proto = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_async_iterator_prototype(
            realm_async_iterator_proto,
            object_prototype,
            Some(global),
        )?;
        let realm_async_generator_proto = self
            .heap
            .alloc_object(Self::empty_object(realm_async_iterator_proto));
        let native_iterator_next = self.native_value(Native::IteratorNext);
        self.set_builtin_value_named(realm_async_generator_proto, "next", native_iterator_next)?;
        Ok(realm_async_generator_proto)
    }
}
