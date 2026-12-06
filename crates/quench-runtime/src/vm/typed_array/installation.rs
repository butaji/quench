//! TypedArray builtins: installation.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_typed_array(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let uint8_array = self.native_value(Native::Uint8Array);
        let typed_array = self.native_value(Native::TypedArray);
        self.link_typed_array_prototypes(program, typed_array)?;
        self.hide_typed_array_constructor_properties(typed_array);
        self.install_uint8_array_constructor(program, uint8_array, typed_array)?;
        self.set_uint8_bytes_per_element(program, uint8_array)?;
        self.install_native_rows(
            program,
            self.prototypes.typed_array_proto,
            super::super::native_rows::Holder::TypedArrayPrototype,
        )?;
        self.install_native_rows(
            program,
            self.prototypes.typed_array_protos[TypedArrayKind::Uint8 as usize],
            super::super::native_rows::Holder::Uint8ArrayPrototype,
        )?;
        self.install_typed_array_getters(program)?;
        self.global(program, "Uint8Array", uint8_array)?;
        self.install_native_rows(
            program,
            uint8_array,
            super::super::native_rows::Holder::Uint8ArrayConstructor,
        )?;
        self.core.realm.intrinsics.builtin_prototypes.insert(
            (self.core.realm.globals, Native::Uint8Array),
            self.prototypes.typed_array_protos[TypedArrayKind::Uint8 as usize],
        );
        self.install_non_uint8_typed_array_kinds(program)
    }

    /// `BYTES_PER_ELEMENT` (1) on the Uint8Array constructor and on its prototype.
    fn set_uint8_bytes_per_element(
        &mut self,
        program: &ResidualProgram,
        uint8_array: Value,
    ) -> Result<(), JsError> {
        self.set_named_constant(
            program,
            uint8_array,
            "BYTES_PER_ELEMENT",
            Value::number(1.0),
        )?;
        self.set_named_constant(
            program,
            self.prototypes.typed_array_protos[TypedArrayKind::Uint8 as usize],
            "BYTES_PER_ELEMENT",
            Value::number(1.0),
        )
    }

    /// Installs every typed array kind but Uint8Array, in `TYPED_ARRAYS` order.
    fn install_non_uint8_typed_array_kinds(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        for &crate::heap::TypedArrayRow {
            kind, native, name, ..
        } in &crate::heap::TYPED_ARRAYS
        {
            if kind != TypedArrayKind::Uint8 {
                self.install_typed_array_kind(program, kind, native, name)?;
            }
        }
        Ok(())
    }

    /// Creates the `%TypedArray%.prototype` and the Uint8Array prototype, chained as the spec has them.
    fn link_typed_array_prototypes(
        &mut self,
        program: &ResidualProgram,
        typed_array: Value,
    ) -> Result<(), JsError> {
        self.prototypes.typed_array_protos[TypedArrayKind::Uint8 as usize] = self.object();
        self.prototypes.typed_array_proto = self.object();
        let (typed_array_proto, function_proto) = (
            self.prototypes.typed_array_proto,
            self.prototypes.function_proto,
        );
        self.object_data_mut(self.prototypes.typed_array_protos[TypedArrayKind::Uint8 as usize])
            .expect("Uint8Array prototype")
            .set_proto(typed_array_proto);
        self.object_data_mut(typed_array)
            .expect("TypedArray constructor")
            .set_proto(function_proto);
        self.set_named(
            program,
            typed_array,
            "prototype",
            self.prototypes.typed_array_proto,
        )?;
        self.set_builtin_value_named(
            self.prototypes.typed_array_proto,
            "constructor",
            typed_array,
        )?;
        let typed_name = self.core.heap.alloc_string("TypedArray".into());
        self.set_named(program, typed_array, "name", typed_name)?;
        Ok(())
    }

    /// The `length`, `name` and `prototype` attributes of the `%TypedArray%` constructor.
    fn hide_typed_array_constructor_properties(&mut self, typed_array: Value) {
        for (name, configurable) in [("length", true), ("name", true), ("prototype", false)] {
            let atom = self.intern_atom(name);
            self.set_property_attributes(
                typed_array,
                PropertyKey::string(atom),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
    }

    /// Makes Uint8Array a subclass constructor of `%TypedArray%` with its prototype and name.
    fn install_uint8_array_constructor(
        &mut self,
        program: &ResidualProgram,
        uint8_array: Value,
        typed_array: Value,
    ) -> Result<(), JsError> {
        self.object_data_mut(uint8_array)
            .expect("Uint8Array constructor")
            .set_proto(typed_array);
        self.set_named(
            program,
            uint8_array,
            "prototype",
            self.prototypes.typed_array_protos[TypedArrayKind::Uint8 as usize],
        )?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            uint8_array,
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
        self.set_builtin_value_named(
            self.prototypes.typed_array_protos[TypedArrayKind::Uint8 as usize],
            "constructor",
            uint8_array,
        )?;
        self.set_builtin_function_name(uint8_array, "Uint8Array")?;
        Ok(())
    }

    /// The `buffer`, `byteLength`, `byteOffset` and `length` accessors of `%TypedArray%.prototype`.
    fn install_typed_array_getters(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        for (name, native) in [
            ("buffer", Native::TypedArrayBufferGetter),
            ("byteLength", Native::TypedArrayByteLengthGetter),
            ("byteOffset", Native::TypedArrayByteOffsetGetter),
            ("length", Native::TypedArrayLengthGetter),
        ] {
            let getter = self.native_with_realm(native, Value::NULL, self.core.realm.globals);
            self.set_builtin_function_name(getter, &format!("get {name}"))?;
            let atom = self.intern_atom(name);
            self.set_named(
                program,
                self.prototypes.typed_array_proto,
                name,
                Value::UNDEFINED,
            )?;
            self.set_property_attributes(
                self.prototypes.typed_array_proto,
                PropertyKey::string(atom),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: true,
                    getter: Some(getter),
                    setter: None,
                },
            );
        }
        Ok(())
    }

    pub(in crate::vm) fn install_typed_array_iterator_symbol(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        let iterator = self.atom_state.well_known_symbols[WellKnownSymbol::Iterator];
        let values_atom = self.intern_atom("values");
        let values = self.get_property(p, self.prototypes.typed_array_proto, values_atom)?;
        self.set_symbol_property(self.prototypes.typed_array_proto, iterator, values)?;
        self.set_property_attributes(
            self.prototypes.typed_array_proto,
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
        Ok(())
    }
}
