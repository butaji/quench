//! WebAssembly JS API: export objects.

use super::*;

/// The most parameters an exported function's frame call takes: one bit per parameter of the
/// `f32_params` mask.
const FRAME_CALL_MAX_PARAMS: usize = u16::BITS as usize;

impl Vm {
    /// The frozen, null-prototype exports object of a fresh instance.
    pub(super) fn wasm_exports_object(
        &mut self,
        p: &ResidualProgram,
        instance: &crate::WasmInstance,
    ) -> Result<Value, JsError> {
        let exports = self.core.heap.alloc_object(Self::empty_object(Value::NULL));
        let exports_root = self.core.heap.root(exports);
        let outcome = (|| {
            for export in instance.module.exports().to_vec() {
                let value = match export.kind {
                    ExternalKind::Func | ExternalKind::FuncExact => {
                        let function = self.wasm_function(instance, export.index)?;
                        self.wasm_js_function(function, Some(export.index))?
                    }
                    ExternalKind::Table => self.wasm_table(instance, export.index)?,
                    ExternalKind::Memory => self.wasm_memory(instance, export.index)?,
                    ExternalKind::Global => self.wasm_global_binding(instance, export.index)?,
                    ExternalKind::Tag => self.wasm_tag(instance, export.index)?,
                };
                let exports = self
                    .core
                    .heap
                    .root_value(exports_root)
                    .expect("rooted exports");
                let key = self
                    .core
                    .heap
                    .alloc_string(JsString::from_str(&export.name));
                let key = self.to_property_key(p, key)?;
                let record =
                    super::super::object_descriptors::PropertyDescriptorRecord::data(value);
                self.define_own_property_record(p, exports, key, record)?;
            }
            let exports = self
                .core
                .heap
                .root_value(exports_root)
                .expect("rooted exports");
            self.set_integrity_level(p, exports, true)
        })();
        self.core.heap.release_root(exports_root);
        outcome
    }

    /// The JavaScript value of an exported function's encoded `result` of scalar type `ty`
    /// (`CallCompletion::WasmExport`), whose decoding allocates nothing; `undefined` for none.
    #[cfg(feature = "wasm")]
    pub fn wasm_export_result(&self, result: Value, ty: Option<WasmType>) -> Value {
        let Some(ty) = ty else {
            return Value::UNDEFINED;
        };
        match self.decode_wasm_value_in(result, ty, None) {
            Ok(WasmValue::I32(value)) => Value::number(f64::from(value)),
            Ok(WasmValue::F32(bits)) => Value::number(f64::from(f32::from_bits(bits))),
            Ok(WasmValue::F64(bits)) => Value::number(f64::from_bits(bits)),
            _ => unreachable!("a pushed export's result is a validated scalar"),
        }
    }

    /// Without the WebAssembly frontend (`wasm` off) no export completes: its value stands.
    #[cfg(not(feature = "wasm"))]
    pub fn wasm_export_result(&self, value: Value, _ty: Option<WasmType>) -> Value {
        value
    }

    /// The exported function `callee` names, when a JavaScript call can push its frame in place
    /// (`dispatch_fast::lane_wasm_export_frame`): an interpreted function of a Wasm program
    /// whose parameters encode without allocating (`i32`, `f32`) from the Numbers `args` holds,
    /// so converting them runs no JavaScript, and whose result decodes without allocating.
    /// Its program, function, instance environment, encoded arguments and result type.
    pub fn wasm_export_frame_call(
        &mut self,
        callee: Value,
        args: &[Value],
    ) -> Option<(
        crate::vm::ProgramId,
        u32,
        Value,
        smallvec::SmallVec<[Value; WASM_INLINE_ARGUMENTS]>,
        Option<WasmType>,
    )> {
        let call = match self.lanes.lane_stack.callees.wasm_export {
            Some(call) if call.callee == callee => call,
            _ => {
                let call = self.resolve_wasm_export_call(callee)?;
                self.lanes.lane_stack.callees.wasm_export = Some(call);
                call
            }
        };
        let encoded = self.encode_wasm_frame_arguments(call, args)?;
        Some((call.program, call.index, call.env, encoded, call.result))
    }

    /// The Numbers of `args` encoded at the parameter types of `call`; `None` when an argument the
    /// call reads is not a Number.
    fn encode_wasm_frame_arguments(
        &mut self,
        call: WasmExportCall,
        args: &[Value],
    ) -> Option<smallvec::SmallVec<[Value; WASM_INLINE_ARGUMENTS]>> {
        let mut encoded = smallvec::SmallVec::new();
        for position in 0..usize::from(call.params) {
            let number = args
                .get(position)
                .copied()
                .unwrap_or(Value::UNDEFINED)
                .as_number()?;
            encoded.push(
                self.encode_wasm_value(if call.f32_params & (1 << position) != 0 {
                    WasmValue::F32((number as f32).to_bits())
                } else {
                    WasmValue::I32(Self::uint32_from_value(number) as i32)
                }),
            );
        }
        Some(encoded)
    }

    /// What `wasm_export_frame_call` reads of `callee` before encoding its arguments: the
    /// interpreted function behind the wrapper, its instance, and a signature it admits.
    pub(super) fn resolve_wasm_export_call(&self, callee: Value) -> Option<WasmExportCall> {
        let closure = self.wasm_exported_closure(callee)?;
        let &FunctionRecord {
            kind: FunctionKind::User(program, index),
            env,
            ..
        } = self.core.heap.function(closure)?
        else {
            return None;
        };
        let signatures = self
            .program_state
            .programs
            .wasm_signatures_shared(program)?;
        let signature = signatures.defined_signature(index)?;
        let result = match signature.results.as_slice() {
            [] => None,
            &[ty @ (WasmType::I32 | WasmType::F32 | WasmType::F64)] => Some(ty),
            _ => return None,
        };
        if signature.params.len() > FRAME_CALL_MAX_PARAMS {
            return None;
        }
        let mut f32_params = 0u16;
        for (position, &ty) in signature.params.iter().enumerate() {
            match ty {
                WasmType::I32 => {}
                WasmType::F32 => f32_params |= 1 << position,
                _ => return None,
            }
        }
        Some(WasmExportCall {
            callee,
            program,
            index,
            env,
            params: signature.params.len() as u8,
            f32_params,
            result,
        })
    }

    /// The Wasm closure behind an exported-function wrapper.
    pub(super) fn wasm_exported_closure(&self, value: Value) -> Option<Value> {
        match self.core.heap.function(value)? {
            FunctionRecord {
                kind: FunctionKind::Native(Native::WasmExportedFunction),
                env,
                ..
            } => Some(*env),
            _ => None,
        }
    }

    /// Drops wrappers the last collection reclaimed.
    pub(in crate::vm) fn prune_wasm_exported_functions(&mut self) {
        let heap = &self.core.heap;
        self.object_tables
            .wasm_exported_functions
            .retain(|_, handle| heap.weak_value(*handle).is_some());
    }

    #[inline(never)]
    pub(in crate::vm) fn call_wasm_exported_function(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let function = self
            .active_native_env()
            .ok_or_else(|| JsError::validation("missing Wasm exported function".into()))?;
        let Some(&FunctionRecord {
            kind: FunctionKind::User(program, index),
            env: environment,
            ..
        }) = self.core.heap.function(function)
        else {
            return self.call_wasm_host_export(p, function, args);
        };
        // The pool is shared, so the signature and declarations stay borrowed across the
        // call instead of being copied per call (JetStream richards-wasm calls a short export
        // two million times an iteration).
        let signatures = self
            .programs
            .wasm_signatures_shared(program)
            .ok_or_else(|| JsError::validation("missing Wasm function signature".into()))?;
        let signature = signatures
            .defined_signature(index)
            .ok_or_else(|| JsError::validation("missing Wasm function signature".into()))?;
        let declarations = Some(&signatures.declarations);
        let encoded = self.encode_wasm_export_arguments(p, args, signature, declarations)?;
        let result = self.run_wasm_export(p, program, environment, index, &encoded)?;
        self.decode_wasm_export_results(p, &signature.results, result, declarations)
    }

    /// The arguments of an export call as encoded VM values, one per parameter of `signature`
    /// (`undefined` past the end of `args`).
    fn encode_wasm_export_arguments(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        signature: &crate::WasmSignature,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<smallvec::SmallVec<[Value; WASM_INLINE_ARGUMENTS]>, JsError> {
        let mut encoded: smallvec::SmallVec<[Value; WASM_INLINE_ARGUMENTS]> =
            smallvec::SmallVec::with_capacity(signature.params.len());
        if signature.params.iter().any(|ty| encoding_allocates(*ty)) {
            // Every argument converts before any encodes: a conversion can run JavaScript,
            // and an allocated encoding is not rooted.
            let mut values: smallvec::SmallVec<[WasmValue; WASM_INLINE_ARGUMENTS]> =
                smallvec::SmallVec::with_capacity(signature.params.len());
            for (position, &ty) in signature.params.iter().enumerate() {
                let value = args.get(position).copied().unwrap_or(Value::UNDEFINED);
                values.push(self.js_to_wasm_value(p, value, ty, declarations)?);
            }
            encoded.extend(
                values
                    .into_iter()
                    .map(|value| self.encode_wasm_value(value)),
            );
        } else {
            for (position, &ty) in signature.params.iter().enumerate() {
                let value = args.get(position).copied().unwrap_or(Value::UNDEFINED);
                let value = self.js_to_wasm_value(p, value, ty, declarations)?;
                encoded.push(self.encode_wasm_value(value));
            }
        }
        Ok(encoded)
    }

    /// Runs the export function `index` of `program` in `environment` on the encoded `encoded`
    /// arguments, compiled where it can be, else interpreted. The encoded result, or the trap.
    fn run_wasm_export(
        &mut self,
        p: &ResidualProgram,
        program: ProgramId,
        environment: Value,
        index: u32,
        encoded: &[Value],
    ) -> Result<Value, JsError> {
        let previous = self.replace_active_program(program);
        let result = match self.run_compiled(program, environment, index, encoded) {
            Some(result) => result,
            None => match self.program_state.programs.get(program) {
                Some(residual) => {
                    // The interpreted call pushes a frame, which observes the frame stack: a
                    // lane's deferred activations become frames first, from their caller's
                    // program, as a call of guest code makes them (`runs_beside_activations`).
                    if self.lanes.lane_deferred.is_some() {
                        self.set_active_program(previous);
                        self.materialize_deferred_lane();
                        self.replace_active_program(program);
                    }
                    self.call_user(
                        &residual,
                        index,
                        environment,
                        Value::UNDEFINED,
                        encoded,
                        CallContext::Internal,
                    )
                }
                None => Err(JsError::validation("missing Wasm program".into())),
            },
        };
        self.set_active_program(previous);
        result.map_err(|error| self.trap_raised_in_javascript(p, error))
    }

    /// The JavaScript value of an export call's encoded `result`, of the result types `types`.
    fn decode_wasm_export_results(
        &mut self,
        p: &ResidualProgram,
        types: &[WasmType],
        result: Value,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<Value, JsError> {
        match types {
            [] => Ok(Value::UNDEFINED),
            &[ty] => {
                let value = self.decode_wasm_value_in(result, ty, declarations)?;
                self.wasm_value_to_js(p, value, ty)
            }
            types => {
                let results = self.decode_wasm_result_types(types, result, declarations)?;
                self.wasm_results_to_js(p, &results, types)
            }
        }
    }

    /// `call_wasm_exported_function` for an exported host function, which converts and
    /// checks its own values.
    pub(super) fn call_wasm_host_export(
        &mut self,
        p: &ResidualProgram,
        function: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        // The types are copied out, so the signature's borrow ends before the conversions run JavaScript.
        let (params, types) = {
            let signature = self
                .wasm_callable_signature(function)
                .ok_or_else(|| JsError::validation("missing Wasm function signature".into()))?;
            (
                signature
                    .params
                    .iter()
                    .copied()
                    .collect::<smallvec::SmallVec<[WasmType; WASM_INLINE_ARGUMENTS]>>(),
                signature
                    .results
                    .iter()
                    .copied()
                    .collect::<smallvec::SmallVec<[WasmType; crate::wasm::SCALAR_RETURN_ARITY]>>(),
            )
        };
        let mut values: smallvec::SmallVec<[WasmValue; WASM_INLINE_ARGUMENTS]> =
            smallvec::SmallVec::with_capacity(params.len());
        for (position, &ty) in params.iter().enumerate() {
            let value = args.get(position).copied().unwrap_or(Value::UNDEFINED);
            values.push(self.js_to_wasm_value(p, value, ty, None)?);
        }
        let encoded: smallvec::SmallVec<[Value; WASM_INLINE_ARGUMENTS]> = values
            .into_iter()
            .map(|value| self.encode_wasm_value(value))
            .collect();
        let result = self.call_value(p, function, Value::UNDEFINED, &encoded)?;
        let results = self.decode_wasm_result_types(&types, result, None)?;
        self.wasm_results_to_js(p, &results, &types)
    }
}
