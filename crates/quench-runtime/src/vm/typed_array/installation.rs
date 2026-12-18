//! TypedArray builtins: installation.

use super::*;
use crate::vm::builtins::lazy_namespace::LazyFamily;

impl LazyFamily for TypedArrayKind {
    const INITIALIZER: Native = Native::TypedArrayKindInitialize;

    fn members() -> impl Iterator<Item = (Atom, Self)> {
        crate::heap::TYPED_ARRAYS.iter()
            .filter(|row| row.kind != Self::Uint8)
            .map(|row| (row.name, row.kind))
    }
}

impl Vm {
    pub(in crate::vm) fn install_typed_array(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        use crate::vm::native_rows::Holder;
        let uint8_array = self.native_value(Native::Uint8Array);
        let typed_array = self.native_value(Native::TypedArray);
        self.link_typed_array_prototypes(program, typed_array)?;
        self.hide_typed_array_constructor_properties(typed_array);
        self.install_uint8_array_constructor(program, uint8_array, typed_array)?;
        self.install_native_rows(
            program,
            self.proto.typed_arrays[TypedArrayKind::Uint8 as usize],
            Holder::Uint8ArrayPrototype,
        )?;
        self.install_typed_array_getters(self.proto.typed_array, self.realm.globals)?;
        self.global(program, Holder::Uint8ArrayConstructor.global_name(), uint8_array)?;
        self.install_native_rows(program, uint8_array, Holder::Uint8ArrayConstructor)?;
        self.realm.intrinsics.builtin_prototypes.insert(
            (self.realm.globals, Native::Uint8Array),
            self.proto.typed_arrays[TypedArrayKind::Uint8 as usize],
        );
        TypedArrayKind::publish(self, program)
    }

    pub(in crate::vm) fn install_typed_array_kind_named(
        &mut self,
        program: &ResidualProgram,
        args: &[Value],
    ) -> Result<(), JsError> {
        let (name, kind) = TypedArrayKind::demand(self, args)?;
        self.install_typed_array_kind(program, kind, kind.native(), name)
    }

    /// Creates the `%TypedArray%.prototype` and the Uint8Array prototype, chained as the spec has them.
    fn link_typed_array_prototypes(
        &mut self,
        program: &ResidualProgram,
        typed_array: Value,
    ) -> Result<(), JsError> {
        self.proto.typed_arrays[TypedArrayKind::Uint8 as usize] = self.object();
        let parent = self.realm_object_prototype(self.realm.globals);
        self.proto.typed_array = self.new_method_object(
            parent,
            crate::vm::native_rows::Holder::TypedArrayPrototype,
            Some(typed_array),
        )?;
        let (typed_array_proto, function_proto) = (self.proto.typed_array, self.proto.function);
        self.heap.object_mutation(self.proto.typed_arrays[TypedArrayKind::Uint8 as usize])
            .expect("Uint8Array prototype")
            .set_prototype(typed_array_proto);
        self.heap.object_mutation(typed_array)
            .expect("TypedArray constructor")
            .set_prototype(function_proto);
        self.set_named(program, typed_array, crate::vm::static_atoms::static_atom!("prototype"), self.proto.typed_array)?;
        let typed_name = self.heap.alloc_string("TypedArray".into());
        self.set_named(program, typed_array, crate::vm::static_atoms::static_atom!("name"), typed_name)?;
        Ok(())
    }

    /// The `length`, `name` and `prototype` attributes of the `%TypedArray%` constructor.
    fn hide_typed_array_constructor_properties(&mut self, typed_array: Value) {
        for (name, configurable) in [(crate::vm::static_atoms::static_atom!("length"), true), (crate::vm::static_atoms::static_atom!("name"), true), (crate::vm::static_atoms::static_atom!("prototype"), false)] {
            let atom = name;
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
        self.heap.object_mutation(uint8_array)
            .expect("Uint8Array constructor")
            .set_prototype(typed_array);
        self.link_frozen_constructor(
            uint8_array,
            self.proto.typed_arrays[TypedArrayKind::Uint8 as usize],
        )?;
        let kind = TypedArrayKind::Uint8;
        self.set_builtin_function_name(uint8_array, kind.name())?;
        let prototype = self.proto.typed_arrays[kind as usize];
        self.install_element_width(program, kind, (uint8_array, prototype))
    }

    /// The `buffer`, `byteLength`, `byteOffset` and `length` accessors of `%TypedArray%.prototype`.
    pub(in crate::vm) fn install_typed_array_getters(
        &mut self,
        prototype: Value,
        realm: Value,
    ) -> Result<(), JsError> {
        let binding = Some((Value::NULL, realm));
        for (name, native) in super::accessors::GEOMETRY_GETTERS {
            self.install_native_getter(prototype, name, native, binding)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn install_typed_array_iterator_symbol(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        let iterator = self.well_known_symbols[WellKnownSymbol::Iterator];
        let values_atom = crate::vm::static_atoms::static_atom!("values");
        let values = self.get_property(p, prototype, values_atom)?;
        self.set_key_with_attributes(
            prototype,
            PropertyKey::symbol(iterator),
            values,
            PropertyAttributes::BUILTIN,
        )?;
        Ok(())
    }
}
