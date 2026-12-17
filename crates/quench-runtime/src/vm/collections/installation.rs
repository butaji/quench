//! Map and Set builtins: installation.

use super::*;
use crate::vm::builtins::lazy_namespace::LazyFamily;

enum WeakConstructor {
    Set,
    Ref,
}

impl LazyFamily for WeakConstructor {
    const INITIALIZER: Native = Native::WeakConstructorInitialize;

    fn members() -> impl Iterator<Item = (&'static str, Self)> {
        [("WeakSet", Self::Set), ("WeakRef", Self::Ref)].into_iter()
    }
}

impl Vm {
    pub(in crate::vm) fn install_weak_collections(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let weak_map = self.native_value(Native::WeakMap);
        let parent = self.realm_object_prototype(self.realm.globals);
        self.proto.weak_map = self.new_weak_map_prototype(parent, weak_map)?;
        self.set_named(program, weak_map, "prototype", self.proto.weak_map)?;
        self.set_builtin_function_name(weak_map, "WeakMap")?;
        self.set_constructor_prototype_attributes(weak_map);
        self.global(program, "WeakMap", weak_map)?;
        WeakConstructor::publish(self, program)
    }

    pub(in crate::vm) fn install_weak_constructor(
        &mut self,
        program: &ResidualProgram,
        args: &[Value],
    ) -> Result<(), JsError> {
        let (name, member) = WeakConstructor::demand(self, args)?;
        let prototype = self.object();
        let constructor = match member {
            WeakConstructor::Set => {
                self.proto.weak_set = prototype;
                let set = self.native_value(Native::WeakSet);
                self.install_native_rows(program, prototype, Holder::WeakSetPrototype)?;
                self.set_builtin_value_named(prototype, "constructor", set)?;
                set
            }
            WeakConstructor::Ref => {
                self.proto.weak_ref = prototype;
                let weak_ref = self.native_value(Native::WeakRef);
                self.install_weak_ref_prototype(program, weak_ref, prototype)?;
                weak_ref
            }
        };
        self.install_builtin_to_string_tag(prototype, name)?;
        self.set_named(program, constructor, "prototype", prototype)?;
        self.set_constructor_prototype_attributes(constructor);
        self.set_builtin_function_name(constructor, name)?;
        self.seal_initialized_intrinsic(constructor);
        self.seal_initialized_intrinsic(prototype);
        self.global(program, name, constructor)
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

    fn new_weak_map_prototype(
        &mut self,
        parent: Value,
        constructor: Value,
    ) -> Result<Value, JsError> {
        let prototype = self.new_method_object(parent, Holder::WeakMapPrototype, None)?;
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        Ok(prototype)
    }

    pub(in crate::vm) fn set_constructor_prototype_attributes(&mut self, constructor: Value) {
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes::FROZEN,
        );
    }

    pub(in crate::vm) fn install_weak_collections_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let weak_map = self.native_in(Native::WeakMap, Value::NULL, Some(global));
        self.set_builtin_function_name(weak_map, "WeakMap")?;
        let weak_map_prototype = self.new_weak_map_prototype(object_prototype, weak_map)?;
        self.set_builtin_value_named(weak_map, "prototype", weak_map_prototype)?;
        self.set_constructor_prototype_attributes(weak_map);
        self.set_builtin_value_named(global, "WeakMap", weak_map)?;

        let weak_set = self.native_in(Native::WeakSet, Value::NULL, Some(global));
        self.set_builtin_function_name(weak_set, "WeakSet")?;
        let weak_set_prototype = self.heap.alloc_object(Self::empty_object(object_prototype));
        self.set_builtin_value_named(weak_set, "prototype", weak_set_prototype)?;
        self.set_builtin_value_named(weak_set_prototype, "constructor", weak_set)?;
        self.install_native_rows(program, weak_set_prototype, Holder::WeakSetPrototype)?;
        self.install_builtin_to_string_tag(weak_set_prototype, "WeakSet")?;
        self.set_constructor_prototype_attributes(weak_set);
        self.set_builtin_value_named(global, "WeakSet", weak_set)?;

        let weak_ref = self.native_in(Native::WeakRef, Value::NULL, Some(global));
        self.set_builtin_function_name(weak_ref, "WeakRef")?;
        let weak_ref_prototype = self.heap.alloc_object(Self::empty_object(object_prototype));
        self.install_weak_ref_prototype(program, weak_ref, weak_ref_prototype)?;
        self.install_builtin_to_string_tag(weak_ref_prototype, "WeakRef")?;
        self.set_builtin_value_named(weak_ref, "prototype", weak_ref_prototype)?;
        self.set_constructor_prototype_attributes(weak_ref);
        self.set_builtin_value_named(global, "WeakRef", weak_ref)
    }

    pub(in crate::vm) fn install_collections(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let map = self.native_value(Native::Map);
        let global = self.realm.globals;
        let parent = self.realm_object_prototype(global);
        self.proto.map = self.install_map(program, global, map, parent)?;
        self.global(program, "Map", map)?;
        let set = self.native_value(Native::Set);
        self.proto.set = self.install_set_prototype(program, set, self.proto.object)?;
        self.global(program, "Set", set)
    }

    /// Installs the Map constructor and returns its new prototype for this realm.
    pub(in crate::vm) fn install_map(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        map: Value,
        parent: Value,
    ) -> Result<Value, JsError> {
        let map_proto = self.new_method_object(parent, Holder::MapPrototype, None)?;
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Map), map_proto);
        self.set_builtin_value_named(map_proto, "constructor", map)?;
        self.install_size_accessor(program, map_proto, Native::MapSizeGetter)?;
        self.set_named(program, map, "prototype", map_proto)?;
        self.set_constructor_prototype_attributes(map);
        self.set_builtin_function_name(map, "Map")?;
        self.set_builtin_named(program, map, "groupBy", Native::MapGroupBy)?;
        Ok(map_proto)
    }

    /// Installs the `size` accessor of a keyed collection prototype, whose getter is `getter`.
    fn install_size_accessor(
        &mut self,
        program: &ResidualProgram,
        prototype: Value,
        getter: Native,
    ) -> Result<(), JsError> {
        let size_getter = self.native_value(getter);
        self.set_builtin_function_name(size_getter, "get size")?;
        self.set_named(program, prototype, "size", size_getter)?;
        let size_atom = self.intern_atom("size");
        self.set_property_attributes(
            prototype,
            PropertyKey::string(size_atom),
            PropertyAttributes::builtin_accessor(Some(size_getter), None),
        );
        Ok(())
    }

    pub(in crate::vm) fn install_set_prototype(
        &mut self,
        program: &ResidualProgram,
        set: Value,
        prototype_parent: Value,
    ) -> Result<Value, JsError> {
        let set_proto = self.heap.alloc_object(Self::empty_object(prototype_parent));
        let global = self.function_realm(program, set)?;
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Set), set_proto);
        self.install_size_accessor(program, set_proto, Native::SetSizeGetter)?;
        self.install_native_rows(program, set_proto, Holder::SetPrototype)?;
        let values = self.native_value(Native::SetValues);
        self.set_builtin_value_named(set_proto, "keys", values)?;
        self.set_builtin_value_named(set_proto, "constructor", set)?;
        self.set_named(program, set, "prototype", set_proto)?;
        self.set_constructor_prototype_attributes(set);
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
    ) -> Result<(), JsError> {
        for (prototype, method) in [(map_proto, "entries"), (set_proto, "values")] {
            self.install_iterator_symbol(prototype, method)?;
        }
        for (prototype, tag) in [
            (map_proto, "Map"),
            (set_proto, "Set"),
            (weak_map_proto, "WeakMap"),
        ] {
            self.install_builtin_to_string_tag(prototype, tag)?;
        }
        self.install_species(map, |vm| vm.native_value(Native::ArraySpecies))?;
        self.install_species(set, |vm| vm.native_value(Native::SetSpeciesGetter))
    }

    /// Makes the prototype's own method `method` (`entries` or `values`) its `@@iterator`.
    fn install_iterator_symbol(&mut self, prototype: Value, method: &str) -> Result<(), JsError> {
        let iterator = self.well_known_symbols[WellKnownSymbol::Iterator];
        let atom = self.intern_atom(method);
        let method = self
            .own_property(prototype, atom)
            .expect("collection prototype has its iteration method");
        self.set_symbol_property(prototype, iterator, method)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::symbol(iterator),
            PropertyAttributes::BUILTIN,
        );
        Ok(())
    }

    pub(in crate::vm) fn install_collection_iterators(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.proto.map_iterator = self
            .heap
            .alloc_object(Self::empty_object(self.proto.iterator));
        self.set_builtin_named(
            program,
            self.proto.map_iterator,
            "next",
            Native::IteratorNext,
        )?;
        self.install_builtin_to_string_tag(self.proto.map_iterator, "Map Iterator")?;

        self.proto.set_iterator = self
            .heap
            .alloc_object(Self::empty_object(self.proto.iterator));
        self.set_builtin_named(
            program,
            self.proto.set_iterator,
            "next",
            Native::IteratorNext,
        )?;
        self.install_builtin_to_string_tag(self.proto.set_iterator, "Set Iterator")?;

        Ok(())
    }
}
