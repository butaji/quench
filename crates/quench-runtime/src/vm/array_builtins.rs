use super::*;
use super::native_rows::Holder;

/// The names `Array.prototype[@@unscopables]` hides from `with` statements.
const UNSCOPABLE_NAMES: [Atom; 16] = [
    crate::vm::static_atoms::static_atom!("at"),
    crate::vm::static_atoms::static_atom!("copyWithin"),
    crate::vm::static_atoms::static_atom!("entries"),
    crate::vm::static_atoms::static_atom!("fill"),
    crate::vm::static_atoms::static_atom!("find"),
    crate::vm::static_atoms::static_atom!("findIndex"),
    crate::vm::static_atoms::static_atom!("findLast"),
    crate::vm::static_atoms::static_atom!("findLastIndex"),
    crate::vm::static_atoms::static_atom!("flat"),
    crate::vm::static_atoms::static_atom!("flatMap"),
    crate::vm::static_atoms::static_atom!("includes"),
    crate::vm::static_atoms::static_atom!("keys"),
    crate::vm::static_atoms::static_atom!("values"),
    crate::vm::static_atoms::static_atom!("toReversed"),
    crate::vm::static_atoms::static_atom!("toSorted"),
    crate::vm::static_atoms::static_atom!("toSpliced"),
];

const ARRAY_CONSTRUCTOR_LENGTH: f64 = 1.0;

impl Vm {
    pub(super) fn install_array(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let array = self.named_native_in(Native::Array, Value::NULL, None, crate::vm::static_atoms::static_atom!("Array"))?;
        self.proto.array = self.heap.alloc_array_of(self.proto.object, &[]);
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((self.realm.globals, Native::Array), self.proto.array);
        self.install_native_rows(program, self.proto.array, Holder::ArrayPrototype)?;
        self.set_builtin_named(program, self.proto.array, crate::vm::static_atoms::static_atom!("constructor"), Native::Array)?;
        self.set_builtin_value_named(array, crate::vm::static_atoms::static_atom!("length"), Value::number(ARRAY_CONSTRUCTOR_LENGTH))?;
        self.set_array_length_attributes(array);
        self.set_builtin_value_named(array, crate::vm::static_atoms::static_atom!("prototype"), self.proto.array)?;
        self.set_array_prototype_attributes(array);
        self.install_native_rows(program, array, Holder::ArrayConstructor)?;
        self.global(program, crate::vm::native_rows::Holder::ArrayConstructor.global_name(), array)
    }

    pub(super) fn install_array_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        let array = self.named_native_in(Native::Array, global, Some(global), crate::vm::static_atoms::static_atom!("Array"))?;
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Array), prototype);
        self.set_builtin_value_named(array, crate::vm::static_atoms::static_atom!("prototype"), prototype)?;
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), array)?;
        self.set_builtin_value_named(array, crate::vm::static_atoms::static_atom!("length"), Value::number(ARRAY_CONSTRUCTOR_LENGTH))?;
        self.set_array_length_attributes(array);
        self.set_array_prototype_attributes(array);
        self.install_realm_native_rows(prototype, Holder::ArrayPrototype, global)?;
        self.install_array_iterator_alias(program, prototype)?;
        self.install_realm_native_rows(array, Holder::ArrayConstructor, global)?;
        self.install_species(array, |vm| {
            vm.native_in(Native::ArraySpecies, global, Some(global))
        })?;
        self.install_array_unscopables(prototype)?;
        self.set_builtin_value_named(global, crate::vm::static_atoms::static_atom!("Array"), array)
    }

    /// `Array`'s own `length`: not writable, not enumerable, configurable.
    fn set_array_length_attributes(&mut self, array: Value) {
        let length_atom = self.atom.length;
        self.set_property_attributes(
            array,
            PropertyKey::string(length_atom),
            PropertyAttributes::READ_ONLY,
        );
    }

    /// `Array`'s own `prototype`: not writable, not enumerable, not configurable.
    fn set_array_prototype_attributes(&mut self, array: Value) {
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            array,
            PropertyKey::string(prototype_atom),
            PropertyAttributes::FROZEN,
        );
    }

    /// `Array.prototype[@@iterator]` is the same function object as `values`, when the realm has
    /// the well-known `@@iterator` symbol.
    fn install_array_iterator_alias(
        &mut self,
        program: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        if let Some(iterator_symbol) = self.well_known_symbols.get(WellKnownSymbol::Iterator) {
            let values_atom = crate::vm::static_atoms::static_atom!("values");
            let values = self.get_property(program, prototype, values_atom)?;
            self.set_key_with_attributes(
                prototype,
                PropertyKey::symbol(iterator_symbol),
                values,
                PropertyAttributes::BUILTIN,
            )?;
        }
        Ok(())
    }

    pub(super) fn install_array_species(&mut self) -> Result<(), JsError> {
        let array = self.native_value(Native::Array);
        self.install_species(array, |vm| vm.native_value(Native::ArraySpecies))
    }

    pub(super) fn install_array_unscopables(&mut self, array_proto: Value) -> Result<(), JsError> {
        let unscopables = self.heap.alloc_object(Self::empty_object(Value::NULL));
        for atom in UNSCOPABLE_NAMES {
            self.set_property(unscopables, atom, Value::TRUE)?;
        }
        let symbol = self
            .well_known_symbols
            .get(WellKnownSymbol::Unscopables)
            .unwrap();
        self.set_key_with_attributes(
            array_proto,
            PropertyKey::symbol(symbol),
            unscopables,
            PropertyAttributes::READ_ONLY,
        )?;
        Ok(())
    }
}
