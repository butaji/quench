//! TypedArray builtins: installation.

use super::*;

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
            self.proto.typed_array,
            Holder::TypedArrayPrototype,
        )?;
        self.install_native_rows(
            program,
            self.proto.typed_arrays[TypedArrayKind::Uint8 as usize],
            Holder::Uint8ArrayPrototype,
        )?;
        self.install_typed_array_getters(program)?;
        self.global(program, Holder::Uint8ArrayConstructor.global_name(), uint8_array)?;
        self.install_native_rows(program, uint8_array, Holder::Uint8ArrayConstructor)?;
        self.realm.intrinsics.builtin_prototypes.insert(
            (self.realm.globals, Native::Uint8Array),
            self.proto.typed_arrays[TypedArrayKind::Uint8 as usize],
        );
        self.install_lazy_typed_array_kinds(program)
    }

    /// Defines every typed array kind but Uint8Array, in `TYPED_ARRAYS` order, as its own lazy
    /// block: one shared initializer builds the kind its global names on first demand (a read
    /// of the global, or a native needing its prototype: `Vm::typed_array_proto`).
    fn install_lazy_typed_array_kinds(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let global = self.realm.globals;
        let initializer =
            self.native_in(Native::TypedArrayKindInitialize, Value::NULL, Some(global));
        self.with_call_roots([initializer], |vm| {
            for row in &crate::heap::TYPED_ARRAYS {
                if row.kind != TypedArrayKind::Uint8 {
                    vm.define_lazy_builtin_namespace(program, global, row.name, initializer)?;
                }
            }
            Ok(())
        })
    }

    /// `Native::TypedArrayKindInitialize`: builds the kind whose global `args[1]` names.
    pub(in crate::vm) fn install_typed_array_kind_named(
        &mut self,
        program: &ResidualProgram,
        args: &[Value],
    ) -> Result<(), JsError> {
        let atom = args.get(1).and_then(|&key| self.string_key_atom(key));
        let row = crate::heap::TYPED_ARRAYS
            .iter()
            .filter(|row| row.kind != TypedArrayKind::Uint8)
            .find(|row| atom.is_some() && atom == self.lookup_atom(row.name))
            .ok_or_else(|| JsError("typed array kind initializer names no kind".into()))?;
        self.install_typed_array_kind(program, row.kind, row.native, row.name)
    }

    /// Creates the `%TypedArray%.prototype` and the Uint8Array prototype, chained as the spec has them.
    fn link_typed_array_prototypes(
        &mut self,
        program: &ResidualProgram,
        typed_array: Value,
    ) -> Result<(), JsError> {
        self.proto.typed_arrays[TypedArrayKind::Uint8 as usize] = self.object();
        self.proto.typed_array = self.object();
        let (typed_array_proto, function_proto) = (self.proto.typed_array, self.proto.function);
        self.heap.object_mutation(self.proto.typed_arrays[TypedArrayKind::Uint8 as usize])
            .expect("Uint8Array prototype")
            .set_prototype(typed_array_proto);
        self.heap.object_mutation(typed_array)
            .expect("TypedArray constructor")
            .set_prototype(function_proto);
        self.set_named(program, typed_array, "prototype", self.proto.typed_array)?;
        self.set_builtin_value_named(self.proto.typed_array, "constructor", typed_array)?;
        let typed_name = self.heap.alloc_string("TypedArray".into());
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
        self.heap.object_mutation(uint8_array)
            .expect("Uint8Array constructor")
            .set_prototype(typed_array);
        self.set_named(
            program,
            uint8_array,
            "prototype",
            self.proto.typed_arrays[TypedArrayKind::Uint8 as usize],
        )?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            uint8_array,
            PropertyKey::string(prototype_atom),
            PropertyAttributes::FROZEN,
        );
        self.set_builtin_value_named(
            self.proto.typed_arrays[TypedArrayKind::Uint8 as usize],
            "constructor",
            uint8_array,
        )?;
        let kind = TypedArrayKind::Uint8;
        self.set_builtin_function_name(uint8_array, kind.name())?;
        let prototype = self.proto.typed_arrays[kind as usize];
        self.install_element_width(program, kind, (uint8_array, prototype))
    }

    /// The `buffer`, `byteLength`, `byteOffset` and `length` accessors of `%TypedArray%.prototype`.
    fn install_typed_array_getters(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        for (name, native) in super::accessors::GEOMETRY_GETTERS {
            let getter = self.native_in(native, Value::NULL, Some(self.realm.globals));
            self.set_builtin_function_name(getter, &format!("get {name}"))?;
            let atom = self.intern_atom(name);
            self.set_named(program, self.proto.typed_array, name, Value::UNDEFINED)?;
            self.set_property_attributes(
                self.proto.typed_array,
                PropertyKey::string(atom),
                PropertyAttributes::builtin_accessor(Some(getter), None),
            );
        }
        Ok(())
    }

    pub(in crate::vm) fn install_typed_array_iterator_symbol(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        let iterator = self.well_known_symbols[WellKnownSymbol::Iterator];
        let values_atom = self.intern_atom("values");
        let values = self.get_property(p, self.proto.typed_array, values_atom)?;
        self.set_symbol_property(self.proto.typed_array, iterator, values)?;
        self.set_property_attributes(
            self.proto.typed_array,
            PropertyKey::symbol(iterator),
            PropertyAttributes::BUILTIN,
        );
        Ok(())
    }
}
