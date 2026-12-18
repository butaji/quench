use super::*;

/// The immutable property installed on each constructor and prototype.
pub(crate) fn element_width(kind: TypedArrayKind) -> (Atom, Value) {
    (crate::vm::static_atoms::static_atom!("BYTES_PER_ELEMENT"), Value::number(kind.width() as f64))
}

impl Vm {
    pub(super) fn install_element_width(
        &mut self,
        program: &ResidualProgram,
        kind: TypedArrayKind,
        pair: (Value, Value),
    ) -> Result<(), JsError> {
        let (name, width) = element_width(kind);
        self.set_named_constant(program, pair.0, name, width)?;
        self.set_named_constant(program, pair.1, name, width)
    }

    pub(super) fn install_typed_array_constructors_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
    ) -> Result<(), JsError> {
        let typed_array = self.named_native_in(Native::TypedArray, Value::NULL, Some(global), crate::vm::static_atoms::static_atom!("TypedArray"))?;
        let parent = self.realm_object_prototype(global);
        let typed_array_proto = self.heap.alloc_object(Self::empty_object(parent));
        self.link_frozen_constructor(typed_array, typed_array_proto)?;
        self.install_realm_native_rows(
            typed_array_proto,
            crate::vm::native_rows::Holder::TypedArrayPrototype,
            global,
        )?;
        self.install_typed_array_getters(typed_array_proto, global)?;
        self.install_typed_array_iterator_symbol(program, typed_array_proto)?;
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
        row: (TypedArrayKind, Native, Atom),
    ) -> Result<(), JsError> {
        let (typed_array, typed_array_proto) = intrinsics;
        let (kind, native, name) = row;
        let constructor = self.native_in(native, Value::NULL, Some(global));
        self.heap.object_mutation(constructor)
            .expect("typed array constructor")
            .set_prototype(typed_array);
        self.set_builtin_function_name(constructor, name)?;
        let prototype = self
            .heap
            .alloc_object(Self::empty_object(typed_array_proto));
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, native), prototype);
        self.set_frozen_prototype(constructor, prototype)?;
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        self.install_typed_array_constants(program, kind, global, (constructor, prototype))?;
        self.set_builtin_value_named(global, name, constructor)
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
        self.install_element_width(program, kind, pair)
    }

    pub(super) fn install_typed_array_kind(
        &mut self,
        program: &ResidualProgram,
        kind: TypedArrayKind,
        native: Native,
        name: Atom,
    ) -> Result<(), JsError> {
        let constructor = self.native_value(native);
        let typed_array = self.native_value(Native::TypedArray);
        self.heap.object_mutation(constructor)
            .expect("typed array constructor")
            .set_prototype(typed_array);
        let proto = self
            .heap
            .alloc_object(Self::empty_object(self.proto.typed_array));
        debug_assert!(
            kind != TypedArrayKind::Uint8,
            "Uint8Array's prototype is installed first (`install_uint8_array`)"
        );
        self.proto.typed_arrays[kind as usize] = proto;
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((self.realm.globals, native), proto);
        self.set_frozen_prototype(constructor, proto)?;
        self.set_builtin_value_named(proto, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        self.set_builtin_function_name(constructor, name)?;
        self.install_element_width(program, kind, (constructor, proto))?;
        self.global(program, name, constructor)
    }
}
