//! WebAssembly runtime: value codec.

use super::*;

impl Vm {
    pub(crate) fn wasm_value_matches_type(
        &self,
        value: crate::WasmValue,
        ty: crate::WasmType,
    ) -> bool {
        if !value.fits_type(ty) {
            return false;
        }
        match value {
            crate::WasmValue::FuncRef(value)
            | crate::WasmValue::ExternRef(value)
            | crate::WasmValue::GcRef(value) => self.wasm_reference_valid_in(value, ty, None),
            _ => true,
        }
    }

    #[quench_macros::test_visible]
    pub(crate) fn wasm_external_conversion(
        &mut self,
        conversion: crate::wasm::reference::ExternalConversion,
        value: Value,
    ) -> Value {
        use crate::wasm::reference::ExternalConversion;
        if value.is_null() {
            return value;
        }
        match conversion {
            ExternalConversion::Internalize => {
                if self.core.heap.wasm_gc(value).is_some() {
                    return value;
                }
                // JS host numbers in the signed i31 range have the canonical immediate representation.
                if let Some(int) = value.as_number().and_then(crate::value::exact_int32)
                    && (crate::wasm::i31::SIGNED_MIN..=crate::wasm::i31::SIGNED_MAX).contains(&int)
                {
                    return Value::integer(int & crate::wasm::i31::I31_MASK);
                }
                self.core.heap.alloc(Cell::WasmExtern(value))
            }
            ExternalConversion::Externalize => self.wasm_external_value(value),
        }
    }

    #[quench_macros::test_visible]
    pub(crate) fn wasm_external_value(&self, value: Value) -> Value {
        if let Some(Cell::WasmExtern(payload)) = self.core.heap.get(value) {
            return *payload;
        }
        if let Some(bits) = crate::wasm::i31::bits(value) {
            return Value::integer(crate::wasm::i31::signed(bits));
        }
        value
    }

    pub(in crate::vm) fn encode_wasm_index_size(
        &mut self,
        ty: crate::WasmType,
        size: Option<u64>,
    ) -> Value {
        let value = match ty {
            crate::WasmType::I32 => crate::WasmValue::I32(
                size.map(|v| v as u32 as i32)
                    .unwrap_or(crate::wasm::INDEX_GROW_FAILURE as i32),
            ),
            crate::WasmType::I64 => crate::WasmValue::I64(
                size.map(|v| v as i64)
                    .unwrap_or(crate::wasm::INDEX_GROW_FAILURE),
            ),
            _ => unreachable!("memory/table index type"),
        };
        self.encode_wasm_value(value)
    }

    #[quench_macros::test_visible]
    pub(super) fn decode_wasm_results(
        &self,
        function: &crate::WasmFunction,
        result: Value,
    ) -> Result<Vec<crate::WasmValue>, JsError> {
        self.decode_wasm_result_types(
            &function.signature().results,
            result,
            Some(&function.module.signatures.declarations),
        )
        .map(WasmResults::into_vec)
    }

    /// The decoded results of a call, a single one held inline (`SCALAR_RETURN_ARITY`).
    pub(in crate::vm) fn decode_wasm_result_types(
        &self,
        types: &[crate::WasmType],
        result: Value,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<WasmResults, JsError> {
        match types {
            [] => Ok(WasmResults::new()),
            [ty] => self
                .decode_wasm_value_in(result, *ty, declarations)
                .map(|value| smallvec::smallvec![value]),
            types => {
                let Some(elements) = self.core.heap.array_elements(result) else {
                    return Err(JsError::validation("invalid Wasm result bundle".into()));
                };
                if elements.len() != types.len() {
                    return Err(JsError::validation("Wasm result count mismatch".into()));
                }
                elements
                    .iter()
                    .zip(types)
                    .map(|(value, ty)| self.decode_wasm_value_in(value, *ty, declarations))
                    .collect()
            }
        }
    }

    #[inline]
    pub fn wasm_i64_operand(&self, value: Value) -> Result<i64, JsError> {
        if let Some(bits) = value.bits64() {
            return Ok(bits as i64);
        }
        let crate::WasmValue::I64(value) =
            self.decode_wasm_value_slow(value, crate::WasmType::I64, None)?
        else {
            unreachable!("decoded i64 operand")
        };
        Ok(value)
    }

    pub(in crate::vm) fn wasm_f32_operand(&self, value: Value) -> Result<f32, JsError> {
        let crate::WasmValue::F32(bits) = self.decode_wasm_value(value, crate::WasmType::F32)?
        else {
            unreachable!("decoded f32 operand")
        };
        Ok(f32::from_bits(bits))
    }

    pub(in crate::vm) fn wasm_f64_operand(&self, value: Value) -> Result<f64, JsError> {
        let crate::WasmValue::F64(bits) = self.decode_wasm_value(value, crate::WasmType::F64)?
        else {
            unreachable!("decoded f64 operand")
        };
        Ok(f64::from_bits(bits))
    }

    /// The register value of a raw i64 operation's result: an i64 as its word, which a raw
    /// register holds; anything else (an i32 flag) as `encode_wasm_value`.
    pub(in crate::vm) fn encode_raw_wasm_value(&mut self, value: crate::WasmValue) -> Value {
        match value {
            crate::WasmValue::I64(word) => Value::from_bits(word as u64),
            crate::WasmValue::F64(bits) => Value::from_bits(bits),
            value => self.encode_wasm_value(value),
        }
    }

    pub fn encode_wasm_value(&mut self, value: crate::WasmValue) -> Value {
        if let crate::WasmValue::FuncRef(value)
        | crate::WasmValue::ExternRef(value)
        | crate::WasmValue::GcRef(value) = value
        {
            return value;
        }
        match value.bits().expect("numeric Wasm slot") {
            crate::wasm::ScalarBits::Bits32(bits) => Value::integer(bits as i32),
            crate::wasm::ScalarBits::Bits64(bits) => self.encode_bits64(bits),
            crate::wasm::ScalarBits::Bits128(bits) => self.core.heap.alloc_v128(bits),
        }
    }

    /// A 64-bit Wasm payload as a slot value: in place unless it falls in
    /// the tag space (`Value::from_bits64`).
    #[inline(always)]
    pub fn encode_bits64(&mut self, bits: u64) -> Value {
        Value::from_bits64(bits).unwrap_or_else(|| self.core.heap.alloc(Cell::WasmBits64(bits)))
    }

    /// The 64-bit Wasm payload of a slot value typed i64 or f64.
    #[inline(always)]
    pub fn decode_bits64(&self, value: Value) -> Option<u64> {
        value.bits64().or_else(|| match self.core.heap.get(value) {
            Some(Cell::WasmBits64(bits)) => Some(*bits),
            _ => None,
        })
    }

    pub fn decode_wasm_value(
        &self,
        value: Value,
        ty: crate::WasmType,
    ) -> Result<crate::WasmValue, JsError> {
        self.decode_wasm_value_in(value, ty, None)
    }

    pub(in crate::vm) fn wasm_reference_valid_in(
        &self,
        value: Value,
        ty: crate::WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> bool {
        match ty {
            crate::WasmType::Reference {
                kind: crate::WasmReferenceKind::DeclaredGc { .. },
                nullable,
            } => self.wasm_declared_gc_reference_valid(value, ty, nullable, declarations),
            crate::WasmType::Reference {
                kind: crate::WasmReferenceKind::DeclaredFunction { index, exact },
                nullable,
            } => self.wasm_declared_function_reference_valid(
                value,
                index,
                exact,
                nullable,
                declarations,
            ),
            _ => ty
                .reference_type()
                .is_some_and(|ty| self.wasm_reference_valid(value, ty)),
        }
    }

    /// Whether `value` is a reference of the declared GC type `ty`, a subtype of it in the
    /// declarations `declarations` (`nullable` admits null).
    fn wasm_declared_gc_reference_valid(
        &self,
        value: Value,
        ty: crate::WasmType,
        nullable: bool,
        declarations: Option<&crate::WasmTypes>,
    ) -> bool {
        let Some(target_owner) = declarations else {
            return false;
        };
        if value.is_null() {
            return nullable;
        }
        let Some(record) = self.core.heap.wasm_gc(value) else {
            return false;
        };
        record.declarations().reference_subtype(
            wasmparser::RefType::new(
                false,
                wasmparser::HeapType::Exact(wasmparser::UnpackedIndex::Module(record.ty())),
            )
            .unwrap(),
            target_owner,
            ty.reference_type().unwrap(),
        )
    }

    /// Whether `value` is a function that matches the declared function type `index` (exact when
    /// `exact`) in `declarations`, where `nullable` admits null.
    fn wasm_declared_function_reference_valid(
        &self,
        value: Value,
        index: u32,
        exact: bool,
        nullable: bool,
        declarations: Option<&crate::WasmTypes>,
    ) -> bool {
        let Some(declarations) = declarations else {
            return false;
        };
        if value.is_null() {
            return nullable;
        }
        match self.core.heap.function(value) {
            Some(FunctionRecord {
                kind: FunctionKind::User(program, function),
                ..
            }) => self
                .program_state
                .programs
                .wasm_signatures(*program)
                .is_some_and(|pool| {
                    pool.defined_type_index(*function).is_some_and(|actual| {
                        pool.matches_declaration(actual, declarations, index, exact)
                    })
                }),
            Some(FunctionRecord {
                kind: FunctionKind::Native(Native::WasmHost),
                ..
            }) => self
                .wasm_callable_signature(value)
                .is_some_and(|signature| {
                    declarations.matches_implicit_function(index as usize, signature)
                }),
            _ => false,
        }
    }

    pub fn decode_wasm_value_in(
        &self,
        value: Value,
        ty: crate::WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<crate::WasmValue, JsError> {
        // The commonest operands, 32-bit addresses and the 64-bit effective addresses computed
        // from them, held in place: the scalar decode below reaches the same values after the
        // reference and vector checks (an integer value is tagged, an in-place payload is not).
        match ty {
            crate::WasmType::I32 if let Some(bits) = value.as_int() => {
                return Ok(crate::WasmValue::I32(bits));
            }
            crate::WasmType::I64 if let Some(bits) = value.bits64() => {
                return Ok(crate::WasmValue::I64(bits as i64));
            }
            _ => {}
        }
        self.decode_wasm_value_slow(value, ty, declarations)
    }

    /// `decode_wasm_value_in` without its fast paths, for a caller that has tested them.
    pub(in crate::vm) fn decode_wasm_value_slow(
        &self,
        value: Value,
        ty: crate::WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<crate::WasmValue, JsError> {
        if let crate::WasmType::Reference { kind, .. } = ty {
            return self.decode_wasm_reference_slow(value, ty, kind, declarations);
        }
        // A vector lives only in its cell, which the scalar probes below would miss first.
        if ty == crate::WasmType::V128 {
            return match self.core.heap.v128(value) {
                Some(bits) => Ok(crate::WasmValue::V128(u128::from_le_bytes(bits))),
                _ => Err(JsError::validation(
                    "invalid Wasm scalar representation".into(),
                )),
            };
        }
        let bits = self.scalar_bits_of(value);
        bits.and_then(|bits| ty.decode(bits))
            .ok_or_else(|| JsError::validation("invalid Wasm scalar representation".into()))
    }

    /// The bits a scalar value holds: a tagged 32-bit integer, a 64-bit payload, or a vector's cell.
    fn scalar_bits_of(&self, value: Value) -> Option<crate::wasm::ScalarBits> {
        if let Some(bits) = value.as_int() {
            Some(crate::wasm::ScalarBits::Bits32(bits as u32))
        } else if let Some(bits) = self.decode_bits64(value) {
            Some(crate::wasm::ScalarBits::Bits64(bits))
        } else {
            self.core
                .heap
                .v128(value)
                .map(crate::wasm::ScalarBits::Bits128)
        }
    }

    /// The value of a reference operand of type `ty`, whose representation kind is `kind`: checked
    /// against the declarations, then wrapped as the reference class its kind names.
    fn decode_wasm_reference_slow(
        &self,
        value: Value,
        ty: crate::WasmType,
        kind: crate::WasmReferenceKind,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<crate::WasmValue, JsError> {
        if ty.requires_declarations() && declarations.is_none() {
            return Err(JsError::validation(
                "Wasm reference requires a declaration owner".into(),
            ));
        }
        if !self.wasm_reference_valid_in(value, ty, declarations) {
            let message = match kind {
                crate::WasmReferenceKind::DeclaredGc { .. } => {
                    "unsupported Wasm GC reference representation"
                }
                crate::WasmReferenceKind::DeclaredFunction { .. } => {
                    "Wasm function reference type mismatch"
                }
                _ => "invalid Wasm reference representation",
            };
            return Err(JsError::validation(message.into()));
        }
        Ok(match kind {
            crate::WasmReferenceKind::Function
            | crate::WasmReferenceKind::BottomFunction
            | crate::WasmReferenceKind::DeclaredFunction { .. } => crate::WasmValue::FuncRef(value),
            crate::WasmReferenceKind::External | crate::WasmReferenceKind::BottomExternal => {
                crate::WasmValue::ExternRef(value)
            }
            crate::WasmReferenceKind::Internal(_) | crate::WasmReferenceKind::DeclaredGc { .. } => {
                crate::WasmValue::GcRef(value)
            }
        })
    }
}
