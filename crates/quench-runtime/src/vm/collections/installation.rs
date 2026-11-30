//! Map and Set builtins: installation.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_weak_collections(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let weak_map = self.native_value(Native::WeakMap);
        self.weak_map_proto = self.object();
        self.install_weak_map_prototype(program, weak_map, self.weak_map_proto)?;
        self.set_named(program, weak_map, "prototype", self.weak_map_proto)?;
        self.set_builtin_function_name(weak_map, "WeakMap")?;
        self.set_constructor_prototype_attributes(weak_map);
        self.global(program, "WeakMap", weak_map)?;
        let weak_set = self.native_value(Native::WeakSet);
        self.weak_set_proto = self.object();
        self.install_native_rows(program, self.weak_set_proto, Holder::WeakSetPrototype)?;
        self.set_builtin_value_named(self.weak_set_proto, "constructor", weak_set)?;
        self.set_named(program, weak_set, "prototype", self.weak_set_proto)?;
        self.set_constructor_prototype_attributes(weak_set);
        self.set_builtin_function_name(weak_set, "WeakSet")?;
        self.global(program, "WeakSet", weak_set)?;
        self.install_lazy_builtin_namespace(program, "WeakRef", Native::WeakRefInitialize)
    }

    /// The `WeakRef` constructor and its prototype, built when script first observes the global
    /// `WeakRef`.
    pub(in crate::vm) fn install_weak_ref(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let weak_ref = self.native_value(Native::WeakRef);
        self.weak_ref_proto = self.object();
        self.install_weak_ref_prototype(program, weak_ref, self.weak_ref_proto)?;
        self.install_builtin_to_string_tag(self.weak_ref_proto, "WeakRef")?;
        self.set_named(program, weak_ref, "prototype", self.weak_ref_proto)?;
        self.set_constructor_prototype_attributes(weak_ref);
        self.set_builtin_function_name(weak_ref, "WeakRef")?;
        self.seal_initialized_intrinsic(weak_ref);
        self.seal_initialized_intrinsic(self.weak_ref_proto);
        self.global(program, "WeakRef", weak_ref)
    }

    pub(super) fn install_weak_ref_prototype(
        &mut self,
        program: &ResidualProgram,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.set_builtin_named(program, prototype, "deref", Native::WeakRefDeref)?;
        Ok(())
    }

    pub(super) fn install_weak_map_prototype(
        &mut self,
        program: &ResidualProgram,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.install_native_rows(program, prototype, Holder::WeakMapPrototype)?;
        self.set_builtin_value_named(prototype, "constructor", constructor)
    }

    pub(super) fn set_constructor_prototype_attributes(&mut self, constructor: Value) {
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

    pub(in crate::vm) fn install_weak_collections_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let weak_map = self.native_with_realm(Native::WeakMap, Value::NULL, global);
        self.set_builtin_function_name(weak_map, "WeakMap")?;
        let weak_map_prototype = self
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_weak_map_prototype(program, weak_map, weak_map_prototype)?;
        self.set_builtin_value_named(weak_map, "prototype", weak_map_prototype)?;
        self.set_constructor_prototype_attributes(weak_map);
        self.set_builtin_value_named(global, "WeakMap", weak_map)?;

        let weak_set = self.native_with_realm(Native::WeakSet, Value::NULL, global);
        self.set_builtin_function_name(weak_set, "WeakSet")?;
        let weak_set_prototype = self
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.set_builtin_value_named(weak_set, "prototype", weak_set_prototype)?;
        self.set_builtin_value_named(weak_set_prototype, "constructor", weak_set)?;
        self.install_native_rows(program, weak_set_prototype, Holder::WeakSetPrototype)?;
        self.set_constructor_prototype_attributes(weak_set);
        self.set_builtin_value_named(global, "WeakSet", weak_set)?;

        let weak_ref = self.native_with_realm(Native::WeakRef, Value::NULL, global);
        self.set_builtin_function_name(weak_ref, "WeakRef")?;
        let weak_ref_prototype = self
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_weak_ref_prototype(program, weak_ref, weak_ref_prototype)?;
        self.install_builtin_to_string_tag(weak_ref_prototype, "WeakRef")?;
        self.set_builtin_value_named(weak_ref, "prototype", weak_ref_prototype)?;
        self.set_constructor_prototype_attributes(weak_ref);
        self.set_builtin_value_named(global, "WeakRef", weak_ref)
    }

    pub(in crate::vm) fn install_collections(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let map = self.native_value(Native::Map);
        self.map_proto = self.object();
        self.install_map(program, self.realm.globals, map, self.map_proto)?;
        self.global(program, "Map", map)?;
        let set = self.native_value(Native::Set);
        self.set_proto = self.install_set_prototype(program, set, self.object_proto)?;
        self.global(program, "Set", set)
    }

    /// Installs the Map constructor `map` and its prototype for `global`'s realm.
    pub(in crate::vm) fn install_map(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        map: Value,
        map_proto: Value,
    ) -> Result<(), JsError> {
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Map), map_proto);
        self.install_native_rows(program, map_proto, Holder::MapPrototype)?;
        self.set_builtin_value_named(map_proto, "constructor", map)?;
        let size_getter = self.native_value(Native::MapSizeGetter);
        self.set_builtin_function_name(size_getter, "get size")?;
        self.set_named(program, map_proto, "size", size_getter)?;
        let size_atom = self.intern_atom("size");
        self.set_property_attributes(
            map_proto,
            PropertyKey::string(size_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: true,
                getter: Some(size_getter),
                setter: None,
            },
        );
        self.set_named(program, map, "prototype", map_proto)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            map,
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
        self.set_builtin_function_name(map, "Map")?;
        self.set_builtin_named(program, map, "groupBy", Native::MapGroupBy)
    }

    pub(in crate::vm) fn install_set_prototype(
        &mut self,
        program: &ResidualProgram,
        set: Value,
        prototype_parent: Value,
    ) -> Result<Value, JsError> {
        let set_proto = self
            .heap
            .alloc_object(Self::empty_object(prototype_parent));
        let global = self.function_realm(program, set)?;
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Set), set_proto);
        let size_getter = self.native_value(Native::SetSizeGetter);
        self.set_builtin_function_name(size_getter, "get size")?;
        self.set_named(program, set_proto, "size", size_getter)?;
        let size_atom = self.intern_atom("size");
        self.set_property_attributes(
            set_proto,
            PropertyKey::string(size_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: true,
                getter: Some(size_getter),
                setter: None,
            },
        );
        self.install_native_rows(program, set_proto, Holder::SetPrototype)?;
        let values = self.native_value(Native::SetValues);
        self.set_builtin_value_named(set_proto, "keys", values)?;
        self.set_builtin_value_named(set_proto, "constructor", set)?;
        self.set_named(program, set, "prototype", set_proto)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            set,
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
        self.set_builtin_function_name(set, "Set")?;
        Ok(set_proto)
    }

    /// The symbol-keyed members of one realm's keyed collections: `@@iterator` on the Map and
    /// Set prototypes (their own `entries` and `values`), each prototype's `@@toStringTag`, and
    /// the Map and Set constructors' `@@species`.
    pub(in crate::vm) fn install_collection_symbols(
        &mut self,
        map: Value,
        map_proto: Value,
        set: Value,
        set_proto: Value,
        weak_map_proto: Value,
        weak_set_proto: Value,
    ) -> Result<(), JsError> {
        let iterator = self.well_known_symbols[WellKnownSymbol::Iterator];
        for (prototype, method) in [(map_proto, "entries"), (set_proto, "values")] {
            let atom = self.intern_atom(method);
            let method = self
                .own_property(prototype, atom)
                .expect("collection prototype has its iteration method");
            self.set_symbol_property(prototype, iterator, method)?;
            self.set_property_attributes(
                prototype,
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
        }
        for (prototype, tag) in [
            (map_proto, "Map"),
            (set_proto, "Set"),
            (weak_map_proto, "WeakMap"),
            (weak_set_proto, "WeakSet"),
        ] {
            self.install_builtin_to_string_tag(prototype, tag)?;
        }
        self.install_species(map, |vm| vm.native_value(Native::ArraySpecies))?;
        self.install_species(set, |vm| vm.native_value(Native::SetSpeciesGetter))
    }

    pub(in crate::vm) fn install_collection_iterators(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.map_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iterator_proto));
        self.set_builtin_named(
            program,
            self.map_iterator_proto,
            "next",
            Native::IteratorNext,
        )?;
        self.install_builtin_to_string_tag(self.map_iterator_proto, "Map Iterator")?;

        self.set_iterator_proto = self
            .heap
            .alloc_object(Self::empty_object(self.iterator_proto));
        self.set_builtin_named(
            program,
            self.set_iterator_proto,
            "next",
            Native::IteratorNext,
        )?;
        self.install_builtin_to_string_tag(self.set_iterator_proto, "Set Iterator")?;

        Ok(())
    }
}
