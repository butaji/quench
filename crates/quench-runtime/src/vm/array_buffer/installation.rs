//! ArrayBuffer builtins: installation.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_array_buffer(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let (array_buffer, prototype) = self.install_array_buffer_for_realm(
            program,
            self.core.realm.globals,
            self.prototypes.object_proto,
        )?;
        self.prototypes.array_buffer_proto = prototype;
        self.global(program, "ArrayBuffer", array_buffer)?;
        let (shared_array_buffer, prototype) = self.install_shared_array_buffer_for_realm(
            program,
            self.core.realm.globals,
            self.prototypes.object_proto,
        )?;
        self.prototypes.shared_array_buffer_proto = prototype;
        self.global(program, "SharedArrayBuffer", shared_array_buffer)
    }

    pub(in crate::vm) fn install_array_buffer_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(Value, Value), JsError> {
        let current_realm = global == self.core.realm.globals;
        let array_buffer = self.realm_native_value(Native::ArrayBuffer, global, current_realm);
        let prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::ArrayBuffer), prototype);
        self.set_named(program, array_buffer, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.hide_prototype_attribute(array_buffer, prototype_atom);
        self.set_named(program, prototype, "constructor", array_buffer)?;
        self.set_non_enumerable_property(prototype, "constructor", true);
        self.install_array_buffer_methods(program, prototype, global, current_realm)?;
        self.set_builtin_function_name(array_buffer, "ArrayBuffer")?;
        let is_view = self.realm_native_value(Native::ArrayBufferIsView, global, current_realm);
        self.set_named(program, array_buffer, "isView", is_view)?;
        self.set_non_enumerable_property(array_buffer, "isView", true);
        self.set_builtin_function_name(is_view, "isView")?;
        self.install_array_buffer_getters(prototype, global, current_realm)?;
        self.install_buffer_species(array_buffer, prototype, global, "ArrayBuffer")?;
        Ok((array_buffer, prototype))
    }

    pub(in crate::vm) fn install_shared_array_buffer_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(Value, Value), JsError> {
        let current_realm = global == self.core.realm.globals;
        let constructor = self.realm_native_value(Native::SharedArrayBuffer, global, current_realm);
        if current_realm {
            self.set_native_name(program, Native::SharedArrayBuffer, "SharedArrayBuffer")?;
        } else {
            self.set_builtin_function_name(constructor, "SharedArrayBuffer")?;
        }
        let prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::SharedArrayBuffer), prototype);
        let prototype_atom = self.prototype_atom();
        self.set_named(program, constructor, "prototype", prototype)?;
        self.hide_prototype_attribute(constructor, prototype_atom);
        self.set_named(program, prototype, "constructor", constructor)?;
        self.set_non_enumerable_property(prototype, "constructor", true);
        self.install_shared_array_buffer_methods(program, prototype, global, current_realm)?;
        self.install_shared_array_buffer_getters(program, prototype, global, current_realm)?;
        self.install_buffer_species(constructor, prototype, global, "SharedArrayBuffer")?;
        Ok((constructor, prototype))
    }

    pub(super) fn install_shared_array_buffer_getters(
        &mut self,
        program: &ResidualProgram,
        prototype: Value,
        global: Value,
        current_realm: bool,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("byteLength", Native::SharedArrayBufferByteLengthGetter),
            (
                "maxByteLength",
                Native::SharedArrayBufferMaxByteLengthGetter,
            ),
            ("growable", Native::SharedArrayBufferGrowableGetter),
        ] {
            let getter = self.realm_native_value(native, global, current_realm);
            if current_realm {
                self.set_native_name(program, native, &format!("get {name}"))?;
            } else {
                self.set_builtin_function_name(getter, &format!("get {name}"))?;
            }
            let atom = self.intern_atom(name);
            self.set_property_with_attributes(
                prototype,
                atom,
                Value::UNDEFINED,
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: true,
                    getter: Some(getter),
                    setter: None,
                },
            )?;
        }
        Ok(())
    }

    pub(super) fn install_array_buffer_getters(
        &mut self,
        prototype: Value,
        global: Value,
        current_realm: bool,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("byteLength", Native::ArrayBufferByteLengthGetter),
            ("detached", Native::ArrayBufferDetachedGetter),
            ("immutable", Native::ArrayBufferImmutableGetter),
            ("maxByteLength", Native::ArrayBufferMaxByteLengthGetter),
            ("resizable", Native::ArrayBufferResizableGetter),
        ] {
            let getter = self.realm_native_value(native, global, current_realm);
            self.set_builtin_function_name(getter, &format!("get {name}"))?;
            let atom = self.intern_atom(name);
            self.set_property_with_attributes(
                prototype,
                atom,
                Value::UNDEFINED,
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: true,
                    getter: Some(getter),
                    setter: None,
                },
            )?;
        }
        Ok(())
    }

    pub(super) fn set_native_name(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        name: &str,
    ) -> Result<(), JsError> {
        let function = self.native_value(native);
        let name_atom = self.intern_atom("name");
        let name_value = self.core.heap.alloc_string(name.into());
        self.set_named(program, function, "name", name_value)?;
        self.set_property_attributes(
            function,
            PropertyKey::string(name_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        Ok(())
    }

    pub(super) fn set_non_enumerable_property(
        &mut self,
        object: Value,
        name: &str,
        writable: bool,
    ) {
        let atom = self.intern_atom(name);
        self.set_property_attributes(
            object,
            PropertyKey::string(atom),
            PropertyAttributes {
                writable,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
    }

    pub(in crate::vm) fn install_array_buffer_species(&mut self) -> Result<(), JsError> {
        for (native, prototype, tag) in [
            (
                Native::ArrayBuffer,
                self.prototypes.array_buffer_proto,
                "ArrayBuffer",
            ),
            (
                Native::SharedArrayBuffer,
                self.prototypes.shared_array_buffer_proto,
                "SharedArrayBuffer",
            ),
        ] {
            let native_function = self.native_value(native);
            self.install_buffer_species(native_function, prototype, self.core.realm.globals, tag)?;
        }
        Ok(())
    }

    pub(super) fn install_buffer_species(
        &mut self,
        constructor: Value,
        prototype: Value,
        global: Value,
        tag: &str,
    ) -> Result<(), JsError> {
        if self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .is_some()
        {
            self.install_builtin_to_string_tag(prototype, tag)?;
        }
        self.install_species(constructor, |vm| {
            vm.native_with_realm(Native::ArrayBufferSpecies, Value::NULL, global)
        })
    }

    /// Makes the `prototype` property of a buffer constructor read-only, non-enumerable and non-configurable.
    fn hide_prototype_attribute(&mut self, owner: Value, prototype_atom: Atom) {
        self.set_property_attributes(
            owner,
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

    /// Defines the methods of `ArrayBuffer.prototype` in the realm of `global`.
    fn install_array_buffer_methods(
        &mut self,
        program: &ResidualProgram,
        prototype: Value,
        global: Value,
        current_realm: bool,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("slice", Native::ArrayBufferSlice),
            ("sliceToImmutable", Native::ArrayBufferSliceToImmutable),
            ("transfer", Native::ArrayBufferTransfer),
            (
                "transferToFixedLength",
                Native::ArrayBufferTransferToFixedLength,
            ),
            (
                "transferToImmutable",
                Native::ArrayBufferTransferToImmutable,
            ),
            ("resize", Native::ArrayBufferResize),
        ] {
            let method = self.realm_native_value(native, global, current_realm);
            self.set_named(program, prototype, name, method)?;
            self.set_non_enumerable_property(prototype, name, true);
            self.set_builtin_function_name(method, name)?;
        }
        Ok(())
    }

    /// Defines the methods of `SharedArrayBuffer.prototype` in the realm of `global`.
    fn install_shared_array_buffer_methods(
        &mut self,
        program: &ResidualProgram,
        prototype: Value,
        global: Value,
        current_realm: bool,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("grow", Native::SharedArrayBufferGrow),
            ("slice", Native::SharedArrayBufferSlice),
        ] {
            let method = self.realm_native_value(native, global, current_realm);
            if current_realm {
                self.set_native_name(program, native, name)?;
            } else {
                self.set_builtin_function_name(method, name)?;
            }
            self.set_builtin_value_named(prototype, name, method)?;
            self.set_non_enumerable_property(prototype, name, true);
        }
        Ok(())
    }
}
