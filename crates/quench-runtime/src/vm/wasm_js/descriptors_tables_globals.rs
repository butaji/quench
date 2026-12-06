//! WebAssembly JS API: descriptors tables globals.

use super::*;

impl Vm {
    pub(super) fn wasm_descriptor(
        &mut self,
        p: &ResidualProgram,
        fields: &[(&str, &str)],
    ) -> Result<Value, JsError> {
        let descriptor = self.object();
        for &(name, text) in fields {
            let value = self.core.heap.alloc_string(JsString::from_str(text));
            self.set_named(p, descriptor, name, value)?;
        }
        Ok(descriptor)
    }

    pub(super) fn wasm_descriptor_object(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        if self.is_object_like(value) {
            Ok(value)
        } else {
            Err(self.type_error(p, "WebAssembly descriptor must be an object".into()))
        }
    }

    pub(super) fn wasm_descriptor_member(
        &mut self,
        p: &ResidualProgram,
        descriptor: Value,
        name: &str,
    ) -> Result<Value, JsError> {
        let atom = self.intern_atom(name);
        self.get_property(p, descriptor, atom)
    }

    /// A WebIDL `[EnforceRange] unsigned long`.
    pub(super) fn wasm_descriptor_u32(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        name: &str,
    ) -> Result<u32, JsError> {
        let number = self.to_number(p, value)?;
        let integer = number.trunc();
        if !number.is_finite() || !(0.0..=DESCRIPTOR_LIMIT).contains(&integer) {
            return Err(self.type_error(
                p,
                format!("WebAssembly '{name}' must be an unsigned 32-bit integer"),
            ));
        }
        Ok(integer as u32)
    }

    pub(super) fn wasm_memory_receiver(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<(), JsError> {
        match self.core.heap.get(this) {
            Some(Cell::WasmMemory { .. }) => Ok(()),
            _ => Err(self.type_error(p, "receiver is not a WebAssembly.Memory".into())),
        }
    }

    /// The length of table receiver `this`.
    pub(super) fn wasm_table_receiver(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<usize, JsError> {
        match self.core.heap.get(this) {
            Some(Cell::WasmTable { elements, .. }) => Ok(elements.len()),
            _ => Err(self.type_error(p, "receiver is not a WebAssembly.Table".into())),
        }
    }

    pub(super) fn wasm_js_table_index(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        length: usize,
    ) -> Result<usize, JsError> {
        let index = self.wasm_descriptor_u32(p, value, "index")? as usize;
        if index >= length {
            return Err(self.range_error(p, "WebAssembly.Table index is out of bounds".into()));
        }
        Ok(index)
    }

    /// The declarations of the module that defined `table`'s element type.
    pub(super) fn wasm_table_declarations(&self, table: Value) -> Option<crate::WasmTypes> {
        match self.core.heap.get(table) {
            Some(Cell::WasmTable { declarations, .. }) => Some(declarations.clone()),
            _ => None,
        }
    }

    /// The declarations of the module that defined `global`'s type.
    pub(super) fn wasm_global_declarations(&self, global: Value) -> Option<crate::WasmTypes> {
        match self.core.heap.get(global) {
            Some(Cell::WasmGlobal { header, .. }) => Some(header.declarations.clone()),
            _ => None,
        }
    }

    pub(super) fn wasm_table_element_type(&self, table: Value) -> WasmType {
        match self.core.heap.get(table) {
            Some(Cell::WasmTable {
                element_type,
                declarations,
                ..
            }) => reference_value_type_in(*element_type, declarations),
            _ => unreachable!("checked table receiver"),
        }
    }

    /// The value a table slot takes when no initial value is given (DefaultValue).
    pub(super) fn wasm_table_default(&self, ty: WasmType) -> Value {
        match ty {
            WasmType::Reference {
                kind: crate::WasmReferenceKind::External,
                ..
            } => Value::UNDEFINED,
            _ => Value::NULL,
        }
    }

    /// The zero value a global takes when no initial value is given.
    pub(super) fn wasm_global_default(&mut self, ty: WasmType) -> Value {
        match ty {
            WasmType::I32 => self.encode_wasm_value(WasmValue::I32(0)),
            WasmType::I64 => self.encode_wasm_value(WasmValue::I64(0)),
            WasmType::F32 => self.encode_wasm_value(WasmValue::F32(0)),
            WasmType::F64 => self.encode_wasm_value(WasmValue::F64(0)),
            other => self.wasm_table_default(other),
        }
    }

    pub(super) fn construct_wasm_global(
        &mut self,
        p: &ResidualProgram,
        descriptor: Value,
        value: Value,
    ) -> Result<Value, JsError> {
        let descriptor = self.wasm_descriptor_object(p, descriptor)?;
        let mutable = self.wasm_descriptor_member(p, descriptor, "mutable")?;
        let mutable = self.truthy(mutable);
        let ty = self.wasm_descriptor_member(p, descriptor, "value")?;
        let ty = self.to_string(p, ty)?;
        let Some(ty) = descriptor_value_type(&ty) else {
            return Err(self.type_error(p, "WebAssembly.Global(): invalid value type".into()));
        };
        let value = match value.is_undefined() {
            false => self.js_to_wasm(p, value, ty, None)?,
            true => self.wasm_global_default(ty),
        };
        Ok(self.alloc_wasm_global(value, ty, crate::WasmTypes::default(), mutable))
    }

    pub(super) fn wasm_global_receiver(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<(WasmType, bool), JsError> {
        match self.core.heap.get(this) {
            Some(Cell::WasmGlobal { ty, mutable, .. }) => Ok((*ty, *mutable)),
            _ => Err(self.type_error(p, "receiver is not a WebAssembly.Global".into())),
        }
    }
}
