//! WebAssembly JS API: value conversion.

use super::*;

impl Vm {
    /// Looks up an own data property through ordinary object prototypes without
    /// invoking accessors. A proxy or any accessor makes the result unknown.
    pub(super) fn data_property_without_getter(
        &self,
        object: Value,
        atom: crate::bytecode::Atom,
    ) -> Option<Value> {
        let key = PropertyKey::string(atom);
        let mut holder = object;
        loop {
            if matches!(self.core.heap.get(holder), Some(Cell::Proxy { .. })) {
                return None;
            }
            if let Some(attributes) = self.property_attributes(holder, key) {
                if attributes.accessor {
                    return None;
                }
                return self.own_property(holder, atom);
            }
            holder = self.object_data(holder)?.proto();
            if holder.is_null() {
                return None;
            }
        }
    }

    /// Whether `value` is a Wasm GC object (a struct or array reference) in JavaScript: an
    /// exotic object with a null prototype and no properties, which every mutation refuses.
    pub fn is_wasm_gc_object(&self, value: Value) -> bool {
        self.core.heap.wasm_gc(value).is_some()
    }

    /// The TypeError of a mutation of a Wasm GC object (V8: "WebAssembly objects are opaque").
    pub(in crate::vm) fn wasm_gc_opaque_error(&mut self, p: &ResidualProgram) -> JsError {
        self.type_error(p, "WebAssembly objects are opaque".into())
    }

    /// ToJSValue of an encoded Wasm value of type `ty`.
    pub(super) fn wasm_to_js(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        ty: WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<Value, JsError> {
        let value = self.decode_wasm_value_in(value, ty, declarations)?;
        self.wasm_value_to_js(p, value, ty)
    }

    /// ToJSValue of `value`, of type `ty`. An internal reference leaves Wasm as `extern.convert_any`
    /// would: null, an `i31` as its signed number, an internalized host value as itself. An
    /// exception reference has no JavaScript representation.
    pub(super) fn wasm_value_to_js(
        &mut self,
        p: &ResidualProgram,
        value: WasmValue,
        ty: WasmType,
    ) -> Result<Value, JsError> {
        Ok(match value {
            WasmValue::I32(value) => Value::number(f64::from(value)),
            WasmValue::I64(value) => self.core.heap.alloc(Cell::bigint(value.into())),
            WasmValue::F32(bits) => Value::number(f64::from(f32::from_bits(bits))),
            WasmValue::F64(bits) => Value::number(f64::from_bits(bits)),
            WasmValue::FuncRef(function) => self.wasm_js_function(function, None)?,
            WasmValue::ExternRef(value) => self.wasm_external_value(value),
            WasmValue::GcRef(value) if !ty.is_exception_reference() => {
                self.wasm_external_value(value)
            }
            WasmValue::V128(_) | WasmValue::GcRef(_) => {
                return Err(self.type_error(
                    p,
                    "this Wasm value type has no JavaScript representation".into(),
                ));
            }
        })
    }

    /// ToWebAssemblyValue of `value` for type `ty`, encoded.
    pub(super) fn js_to_wasm(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        ty: WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<Value, JsError> {
        let value = self.js_to_wasm_value(p, value, ty, declarations)?;
        Ok(self.encode_wasm_value(value))
    }

    /// ToWebAssemblyValue of `value` for type `ty`; `declarations` own a concrete GC type.
    pub(super) fn js_to_wasm_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        ty: WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<WasmValue, JsError> {
        Ok(match ty {
            WasmType::I32 | WasmType::F32 | WasmType::F64 => {
                let number = self.to_number(p, value)?;
                crate::staged::wasm_activation::import_result(ty, number)
                    .expect("a scalar of a Number")
            }
            WasmType::I64 => self.js_to_wasm_i64(p, value)?,
            WasmType::Reference { .. } => self.js_to_wasm_reference(p, value, ty, declarations)?,
            _ => return Err(self.no_javascript_conversion_error(p)),
        })
    }

    /// ToWebAssemblyValue of `value` for the reference type `ty`; a type without a JavaScript
    /// conversion is an error.
    fn js_to_wasm_reference(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        ty: WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<WasmValue, JsError> {
        match ty {
            // A function reference is null or an exported Wasm function's closure, of the type.
            WasmType::Reference {
                kind:
                    crate::WasmReferenceKind::Function
                    | crate::WasmReferenceKind::DeclaredFunction { .. }
                    | crate::WasmReferenceKind::BottomFunction,
                ..
            } => self.js_to_wasm_function_reference(p, value, ty, declarations),
            WasmType::Reference {
                kind: crate::WasmReferenceKind::External | crate::WasmReferenceKind::BottomExternal,
                ..
            } => self.js_to_wasm_external_reference(p, value, ty, declarations),
            // An internal reference enters as `any.convert_extern` would take it (null, an
            // i31-range integer, a Wasm GC object as itself, any other value boxed), and
            // must then have the type.
            WasmType::Reference {
                kind:
                    crate::WasmReferenceKind::Internal(_) | crate::WasmReferenceKind::DeclaredGc { .. },
                ..
            } if !ty.is_exception_reference() => {
                self.js_to_wasm_internal_reference(p, value, ty, declarations)
            }
            _ => Err(self.no_javascript_conversion_error(p)),
        }
    }

    /// The TypeError of a Wasm value type that has no JavaScript conversion.
    fn no_javascript_conversion_error(&mut self, p: &ResidualProgram) -> JsError {
        self.type_error(
            p,
            "this Wasm value type has no JavaScript conversion".into(),
        )
    }

    /// ToWebAssemblyValue of a BigInt for an `i64`: its two's-complement low 64 bits.
    fn js_to_wasm_i64(&mut self, p: &ResidualProgram, value: Value) -> Result<WasmValue, JsError> {
        let value = self.to_bigint(p, value)?;
        let mut bytes = [if value.sign() == num_bigint::Sign::Minus {
            u8::MAX
        } else {
            0
        }; size_of::<i64>()];
        for (target, source) in bytes.iter_mut().zip(value.to_signed_bytes_le()) {
            *target = source;
        }
        Ok(WasmValue::I64(i64::from_le_bytes(bytes)))
    }

    /// ToWebAssemblyValue of a function reference of type `ty`: null, or an exported Wasm function
    /// whose closure is of the type.
    fn js_to_wasm_function_reference(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        ty: WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<WasmValue, JsError> {
        let closure = if value.is_null() {
            Some(Value::NULL)
        } else {
            self.wasm_exported_closure(value)
        };
        match closure {
            Some(closure) if self.wasm_reference_valid_in(closure, ty, declarations) => {
                Ok(WasmValue::FuncRef(closure))
            }
            _ => Err(self.type_error(
                p,
                "value must be null or an exported WebAssembly function of the type".into(),
            )),
        }
    }

    /// ToWebAssemblyValue of an external reference of type `ty`: the value itself, which must have
    /// the type.
    fn js_to_wasm_external_reference(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        ty: WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<WasmValue, JsError> {
        if !self.wasm_reference_valid_in(value, ty, declarations) {
            return Err(self.type_error(p, "value does not have the Wasm reference type".into()));
        }
        Ok(WasmValue::ExternRef(value))
    }

    /// ToWebAssemblyValue of an internal reference of type `ty`: the value as `any.convert_extern`
    /// internalizes it, which must have the type.
    fn js_to_wasm_internal_reference(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        ty: WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<WasmValue, JsError> {
        let internal = self.wasm_external_conversion(
            crate::wasm::reference::ExternalConversion::Internalize,
            value,
        );
        if !self.wasm_reference_valid_in(internal, ty, declarations) {
            return Err(self.type_error(p, "value does not have the Wasm reference type".into()));
        }
        Ok(WasmValue::GcRef(internal))
    }
}
