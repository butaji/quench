//! Typed array species and prototype: the intrinsic prototype a kind takes, and the `species` create that a method builds its result through.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn typed_array_proto(&mut self, kind: TypedArrayKind) -> Value {
        let native = kind.native();
        self.demand_builtin_family(native);
        if let Some(prototype) = self
            .realm
            .intrinsics
            .builtin_prototypes
            .get(&(self.realm.globals, native))
        {
            return *prototype;
        }
        self.proto.typed_arrays[kind as usize]
    }

    /// `typed_array_proto(kind)` keeping `buffer` across the demand, which may build the kind
    /// and collect: the prototype, and the buffer as it is after.
    pub(in crate::vm) fn typed_array_proto_over(
        &mut self,
        kind: TypedArrayKind,
        buffer: Value,
    ) -> (Value, Value) {
        let root = self.heap.root(buffer);
        let prototype = self.typed_array_proto(kind);
        let buffer = self.heap.root_value(root).unwrap_or(buffer);
        self.heap.release_root(root);
        (prototype, buffer)
    }

    pub(in crate::vm) fn install_typed_array_species(
        &mut self,
        constructor: Value,
        prototype: Value,
        realm: Value,
    ) -> Result<(), JsError> {
        let to_string_tag = self.named_native_in(
            Native::TypedArrayToStringTag,
            Value::NULL,
            Some(realm),
            crate::vm::static_atoms::static_atom!("get [Symbol.toStringTag]"),
        )?;
        let tag_symbol = self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .unwrap();
        self.set_symbol_property(prototype, tag_symbol, Value::UNDEFINED)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::symbol(tag_symbol),
            PropertyAttributes::builtin_accessor(Some(to_string_tag), None),
        );
        self.install_species(constructor, |vm| {
            vm.native_in(Native::ArraySpecies, realm, Some(realm))
        })?;
        self.install_realm_native_rows(
            constructor,
            crate::vm::native_rows::Holder::TypedArrayConstructor,
            realm,
        )?;
        Ok(())
    }

    pub(in crate::vm) fn typed_array_species_create(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        length: usize,
    ) -> Result<Value, JsError> {
        self.typed_array_species_create_with_args(
            p,
            source,
            &[Value::number(length as f64)],
            length,
        )
    }

    pub(in crate::vm) fn typed_array_species_create_with_args(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        args: &[Value],
        minimum_length: usize,
    ) -> Result<Value, JsError> {
        let kind = self
            .typed_array_kind(source)
            .ok_or_else(|| self.expected_error(p, Expected::TypedArraySpeciesSourceIsInvalid))?;
        let constructor_atom = self.atom.runtime.constructor;
        let mut constructor = self.get_property(p, source, constructor_atom)?;
        if self.is_object_like(constructor) {
            constructor = self.species_of(p, constructor)?;
            if constructor.is_null() {
                constructor = Value::UNDEFINED;
            }
        }
        if constructor.is_undefined() {
            let native = kind.native();
            constructor = self.native_value(native);
        }
        if !self.is_constructable(constructor) {
            return Err(self.expected_error(p, Expected::TypedArraySpeciesIsNotAConstructor));
        }
        let target = self.construct_value(p, constructor, args)?;
        let Some(target_kind) = self.typed_array_kind(target) else {
            return Err(
                self.expected_error(p, Expected::TypedArraySpeciesResultIsNotATypedArray)
            );
        };
        if !kind.same_content_type(target_kind) {
            return Err(self.expected_error(p, Expected::TypedArraySpeciesContentTypeDiffers));
        }
        self.validate_typed_array_result(p, target, minimum_length, false)?;
        Ok(target)
    }

    pub(in crate::vm) fn typed_array_species_create_for_writing(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        length: usize,
    ) -> Result<Value, JsError> {
        let target = self.typed_array_species_create(p, source, length)?;
        self.validate_typed_array_result(p, target, length, true)?;
        Ok(target)
    }
}
