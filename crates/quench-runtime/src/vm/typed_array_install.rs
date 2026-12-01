use super::*;

impl Vm {
    pub(super) fn install_typed_array_constructors_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
    ) -> Result<(), JsError> {
        let typed_array = self.native_with_realm(Native::TypedArray, Value::NULL, global);
        self.set_builtin_function_name(typed_array, "TypedArray")?;
        let typed_array_proto = self
            .heap
            .alloc_object(Self::empty_object(self.typed_array_proto));
        self.set_builtin_value_named(typed_array, "prototype", typed_array_proto)?;
        self.set_builtin_value_named(typed_array_proto, "constructor", typed_array)?;
        self.install_typed_array_species(typed_array, typed_array_proto, global)?;

        for &crate::heap::TypedArrayRow {
            kind, native, name, ..
        } in &crate::heap::TYPED_ARRAYS
        {
            self.install_typed_array_row(
                program,
                global,
                (typed_array, typed_array_proto),
                (kind, native, name),
            )?;
        }
        Ok(())
    }

    /// One typed array kind's constructor and prototype, linked to `%TypedArray%` and installed as
    /// a global of the realm. `intrinsics` is the `%TypedArray%` constructor and its prototype.
    fn install_typed_array_row(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        intrinsics: (Value, Value),
        row: (TypedArrayKind, Native, &str),
    ) -> Result<(), JsError> {
        let (typed_array, typed_array_proto) = intrinsics;
        let (kind, native, name) = row;
        let constructor = self.native_with_realm(native, Value::NULL, global);
        self.object_data_mut(constructor)
            .expect("typed array constructor")
            .set_proto(typed_array);
        self.set_builtin_function_name(constructor, name)?;
        let prototype = self
            .heap
            .alloc_object(Self::empty_object(typed_array_proto));
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, native), prototype);
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        self.hide_constructor_prototype(constructor);
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_typed_array_constants(program, kind, global, (constructor, prototype))?;
        self.set_builtin_value_named(global, name, constructor)
    }

    /// Makes a typed array constructor's `prototype` property read-only and non-configurable.
    fn hide_constructor_prototype(&mut self, constructor: Value) {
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

    /// The per-kind installs of a typed array constructor and its prototype: the Uint8Array
    /// methods where the kind is Uint8, and `BYTES_PER_ELEMENT` on both.
    fn install_typed_array_constants(
        &mut self,
        program: &ResidualProgram,
        kind: TypedArrayKind,
        global: Value,
        pair: (Value, Value),
    ) -> Result<(), JsError> {
        let (constructor, prototype) = pair;
        if kind == TypedArrayKind::Uint8 {
            self.install_realm_native_rows(
                prototype,
                super::native_rows::Holder::Uint8ArrayPrototype,
                global,
            )?;
            self.install_realm_native_rows(
                constructor,
                super::native_rows::Holder::Uint8ArrayConstructor,
                global,
            )?;
        }
        let width = Value::number(kind.width() as f64);
        self.set_named_constant(program, constructor, "BYTES_PER_ELEMENT", width)?;
        self.set_named_constant(program, prototype, "BYTES_PER_ELEMENT", width)
    }

    pub(super) fn install_typed_array_kind(
        &mut self,
        program: &ResidualProgram,
        kind: TypedArrayKind,
        native: Native,
        name: &str,
    ) -> Result<(), JsError> {
        let constructor = self.native_value(native);
        let typed_array = self.native_value(Native::TypedArray);
        self.object_data_mut(constructor)
            .expect("typed array constructor")
            .set_proto(typed_array);
        let proto = self
            .heap
            .alloc_object(Self::empty_object(self.typed_array_proto));
        debug_assert!(
            kind != TypedArrayKind::Uint8,
            "Uint8Array's prototype is installed first (`install_uint8_array`)"
        );
        self.typed_array_protos[kind as usize] = proto;
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((self.realm.globals, native), proto);
        self.set_named(program, constructor, "prototype", proto)?;
        self.hide_constructor_prototype(constructor);
        self.set_builtin_value_named(proto, "constructor", constructor)?;
        self.set_builtin_function_name(constructor, name)?;
        let width = Value::number(kind.width() as f64);
        self.set_named_constant(program, constructor, "BYTES_PER_ELEMENT", width)?;
        self.set_named_constant(program, proto, "BYTES_PER_ELEMENT", width)?;
        self.global(program, name, constructor)
    }
}
