//! Map and Set builtins: installation.

use super::*;
use crate::vm::builtins::constructors::{WeakConstructor, WEAK};

impl Vm {
    pub(in crate::vm) fn install_weak_collections(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let weak_map = self.native_value(Native::WeakMap);
        let parent = self.realm_object_prototype(self.realm.globals);
        self.proto.weak_map = self.new_weak_map_prototype(parent, weak_map)?;
        self.set_frozen_prototype(weak_map, self.proto.weak_map)?;
        self.set_builtin_function_name(weak_map, crate::vm::static_atoms::static_atom!("WeakMap"))?;
        self.global(program, crate::vm::static_atoms::static_atom!("WeakMap"), weak_map)?;
        WEAK.publish(self, program)
    }

    pub(in crate::vm) fn build_weak_constructor(
        &mut self,
        program: &ResidualProgram,
        name: Atom,
        member: WeakConstructor,
    ) -> Result<(Value, Value), JsError> {
        let prototype = self.object();
        let constructor = match member {
            WeakConstructor::Set => {
                self.proto.weak_set = prototype;
                let set = self.native_value(Native::WeakSet);
                self.install_native_rows(program, prototype, Holder::WeakSetPrototype)?;
                self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), set)?;
                set
            }
            WeakConstructor::Ref => {
                self.proto.weak_ref = prototype;
                let weak_ref = self.native_value(Native::WeakRef);
                self.install_weak_ref_prototype(program, weak_ref, prototype)?;
                weak_ref
            }
        };
        self.install_builtin_to_string_tag(prototype, crate::vm::static_atoms::name_text(name))?;
        self.set_frozen_prototype(constructor, prototype)?;
        self.set_builtin_function_name(constructor, name)?;
        self.global(program, name, constructor)?;
        Ok((constructor, prototype))
    }

    pub(super) fn install_weak_ref_prototype(
        &mut self,
        program: &ResidualProgram,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        self.set_builtin_named(program, prototype, crate::vm::static_atoms::static_atom!("deref"), Native::WeakRefDeref)?;
        Ok(())
    }

    fn new_weak_map_prototype(
        &mut self,
        parent: Value,
        constructor: Value,
    ) -> Result<Value, JsError> {
        let prototype = self.new_method_object(parent, Holder::WeakMapPrototype, None)?;
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        Ok(prototype)
    }

    pub(in crate::vm) fn install_weak_collections_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let weak_map = self.named_native_in(Native::WeakMap, Value::NULL, Some(global), crate::vm::static_atoms::static_atom!("WeakMap"))?;
        let weak_map_prototype = self.new_weak_map_prototype(object_prototype, weak_map)?;
        self.set_frozen_prototype(weak_map, weak_map_prototype)?;
        self.set_builtin_value_named(global, crate::vm::static_atoms::static_atom!("WeakMap"), weak_map)?;

        let weak_set = self.named_native_in(Native::WeakSet, Value::NULL, Some(global), crate::vm::static_atoms::static_atom!("WeakSet"))?;
        let weak_set_prototype = self.heap.alloc_object(Self::empty_object(object_prototype));
        self.set_frozen_prototype(weak_set, weak_set_prototype)?;
        self.set_builtin_value_named(weak_set_prototype, crate::vm::static_atoms::static_atom!("constructor"), weak_set)?;
        self.install_native_rows(program, weak_set_prototype, Holder::WeakSetPrototype)?;
        self.install_builtin_to_string_tag(weak_set_prototype, "WeakSet")?;
        self.set_builtin_value_named(global, crate::vm::static_atoms::static_atom!("WeakSet"), weak_set)?;

        let weak_ref = self.named_native_in(Native::WeakRef, Value::NULL, Some(global), crate::vm::static_atoms::static_atom!("WeakRef"))?;
        let weak_ref_prototype = self.heap.alloc_object(Self::empty_object(object_prototype));
        self.install_weak_ref_prototype(program, weak_ref, weak_ref_prototype)?;
        self.install_builtin_to_string_tag(weak_ref_prototype, "WeakRef")?;
        self.set_frozen_prototype(weak_ref, weak_ref_prototype)?;
        self.set_builtin_value_named(global, crate::vm::static_atoms::static_atom!("WeakRef"), weak_ref)
    }

    pub(in crate::vm) fn install_collections(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let map = self.native_value(Native::Map);
        let global = self.realm.globals;
        let parent = self.realm_object_prototype(global);
        self.proto.map = self.install_map(program, global, map, parent)?;
        self.global(program, crate::vm::static_atoms::static_atom!("Map"), map)?;
        let set = self.native_value(Native::Set);
        self.proto.set = self.install_set_prototype(program, set, self.proto.object)?;
        self.global(program, crate::vm::static_atoms::static_atom!("Set"), set)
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
        self.set_builtin_value_named(map_proto, crate::vm::static_atoms::static_atom!("constructor"), map)?;
        self.install_native_getter(map_proto, crate::vm::static_atoms::static_atom!("size"), Native::MapSizeGetter, None)?;
        self.set_frozen_prototype(map, map_proto)?;
        self.set_builtin_function_name(map, crate::vm::static_atoms::static_atom!("Map"))?;
        self.set_builtin_named(program, map, crate::vm::static_atoms::static_atom!("groupBy"), Native::MapGroupBy)?;
        Ok(map_proto)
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
        self.install_native_getter(set_proto, crate::vm::static_atoms::static_atom!("size"), Native::SetSizeGetter, None)?;
        self.install_native_rows(program, set_proto, Holder::SetPrototype)?;
        let values = self.native_value(Native::SetValues);
        self.set_builtin_value_named(set_proto, crate::vm::static_atoms::static_atom!("keys"), values)?;
        self.set_builtin_value_named(set_proto, crate::vm::static_atoms::static_atom!("constructor"), set)?;
        self.set_frozen_prototype(set, set_proto)?;
        self.set_builtin_function_name(set, crate::vm::static_atoms::static_atom!("Set"))?;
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
        self.set_key_with_attributes(
            prototype,
            PropertyKey::symbol(iterator),
            method,
            PropertyAttributes::BUILTIN,
        )?;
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
            crate::vm::static_atoms::static_atom!("next"),
            Native::IteratorNext,
        )?;
        self.install_builtin_to_string_tag(self.proto.map_iterator, "Map Iterator")?;

        self.proto.set_iterator = self
            .heap
            .alloc_object(Self::empty_object(self.proto.iterator));
        self.set_builtin_named(
            program,
            self.proto.set_iterator,
            crate::vm::static_atoms::static_atom!("next"),
            Native::IteratorNext,
        )?;
        self.install_builtin_to_string_tag(self.proto.set_iterator, "Set Iterator")?;

        Ok(())
    }
}
