//! DataView builtins: installation.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_data_view(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let constructor = self.native_value(Native::DataView);
        self.set_builtin_function_name(constructor, "DataView")?;
        self.prototypes.data_view_proto = self
            .heap
            .alloc_object(Self::empty_object(self.prototypes.object_proto));
        let prototype = self.prototypes.data_view_proto;
        self.install_data_view_for_realm(program, self.core.realm.globals, constructor, prototype)?;
        self.seal_initialized_intrinsic(constructor);
        self.seal_initialized_intrinsic(prototype);
        Ok(())
    }

    pub(in crate::vm) fn install_data_view_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::DataView), prototype);
        self.set_builtin_function_name(constructor, "DataView")?;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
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
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_realm_native_rows(prototype, Holder::DataViewPrototype, global)?;
        self.install_data_view_accessors(global, prototype)?;
        if self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .is_some()
        {
            self.install_builtin_to_string_tag(prototype, "DataView")?;
        }
        self.install_data_view_global(program, global, constructor)
    }

    /// Installs `buffer`, `byteLength` and `byteOffset` as accessors of `prototype`.
    fn install_data_view_accessors(
        &mut self,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in DATA_VIEW_ACCESSORS {
            let getter = self.native_with_realm(*native, global, global);
            self.set_builtin_function_name(getter, &format!("get {name}"))?;
            let atom = self.intern_atom(name);
            self.set_property_with_attributes(
                prototype,
                atom,
                getter,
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

    /// Binds the `DataView` constructor in `global`: through the realm's global object for the
    /// main realm, as a plain writable property otherwise.
    fn install_data_view_global(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        if global == self.core.realm.globals {
            return self.global(program, "DataView", constructor);
        }
        let atom = self.intern_atom("DataView");
        self.set_property_with_attributes(
            global,
            atom,
            constructor,
            PropertyAttributes {
                writable: true,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        )?;
        Ok(())
    }

    /// The prototype a new DataView takes: the realm's `DataView.prototype` when it has one.
    fn data_view_prototype(&self) -> Value {
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .get(&(self.core.realm.globals, Native::DataView))
            .copied()
            .unwrap_or(self.prototypes.data_view_proto)
    }

    pub(in crate::vm) fn construct_data_view_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let buffer = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !matches!(self.core.heap.get(buffer), Some(Cell::ArrayBuffer { .. })) {
            return Err(self.type_error(p, "DataView buffer is invalid".into()));
        }
        let offset = self.data_view_index(p, args.get(1).copied())?;
        self.require_attached_buffer(p, buffer)?;
        let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.get(buffer) else {
            unreachable!("validated DataView buffer")
        };
        let buffer_length = bytes.len();
        if offset > buffer_length {
            return Err(self.range_error(p, "DataView byte offset is out of range".into()));
        }
        let requested_length = args
            .get(BYTE_LENGTH_ARGUMENT)
            .copied()
            .filter(|value| !value.is_undefined());
        let length = match requested_length {
            Some(value) => self.data_view_index(p, Some(value))?,
            None => buffer_length - offset,
        };
        self.require_attached_buffer(p, buffer)?;
        if offset.saturating_add(length) > buffer_length {
            return Err(self.range_error(p, "DataView length is out of range".into()));
        }
        Ok(self.alloc_data_view(buffer, offset, length, requested_length.is_none()))
    }

    /// Allocates a DataView over `buffer` from `offset` for `length` bytes. An automatic length
    /// tracks a resizable buffer.
    fn alloc_data_view(
        &mut self,
        buffer: Value,
        offset: usize,
        length: usize,
        automatic_length: bool,
    ) -> Value {
        let prototype = self.data_view_prototype();
        self.core.heap.alloc(Cell::DataView {
            object: Box::new(crate::heap::BufferViewObject {
                native: Default::default(),
                object: Self::empty_object(prototype),
                offset,
            }),
            buffer,
            length: crate::heap::ViewLength::new(
                length,
                self.array_buffer_resizable(buffer) && automatic_length,
            ),
        })
    }
}
