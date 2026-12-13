//! The imported calls of the Wasm offers: an import's shape, callee, arguments and result, and the
//! compiled body a defined import runs (`CompiledVm5`, re-exported by `wasm_offers`).

use super::*;

#[quench_macros::ext(CompiledVm5)]
impl Vm {
    /// Call imported `function` of `program` in instance `env` with the Wasm
    /// bits at `args`, storing its result's bits at `out`.
    ///
    /// # Safety
    /// `args` holds a word per parameter of the import and `out` one word.
    unsafe fn call_import(
        &mut self,
        program: ProgramId,
        env: Value,
        function: u32,
        current_memory: Value,
        memcpy_fast_path_hits: *mut u64,
        args: *const u64,
        out: *mut u64,
    ) -> Result<(), JsError> {
        let code = self.programs.get(program).ok_or_else(missing_program)?;
        let (params, result_type) = self.import_shape(program, function)?;
        let (callee, receiver) = self.import_endpoints(program, &code, env, function)?;
        // Allocation never collects, so the encoded arguments stay live.
        // SAFETY: the caller passes a word per parameter.
        let values = unsafe { self.import_values(&params, args) };
        if let Some(bits) = self.run_defined_import(program, env, function, &values, result_type)? {
            // SAFETY: the caller passes a result word.
            unsafe { *out = bits };
            return Ok(());
        }
        let result = self.call_import_callee(
            program,
            &code,
            callee,
            receiver,
            &values,
            current_memory,
            memcpy_fast_path_hits,
        )?;
        // SAFETY: the caller passes a result word.
        unsafe { self.store_import_result(program, result, result_type, out) }
    }

    /// Stores the bits of `result`, if the import has a result, at `out`.
    ///
    /// # Safety
    /// `out` is a result word the caller passes.
    unsafe fn store_import_result(
        &self,
        program: ProgramId,
        result: Value,
        result_type: Option<quench_runtime::WasmType>,
        out: *mut u64,
    ) -> Result<(), JsError> {
        if result_type.is_some() {
            let bits = wasm_call_vm::result_bits(self, program, result, result_type)?;
            // SAFETY: the caller passes a result word.
            unsafe { *out = bits };
        }
        Ok(())
    }

    /// The parameter types of imported `function` of `program`, and its result type.
    fn import_shape(
        &self,
        program: ProgramId,
        function: u32,
    ) -> Result<
        (
            smallvec::SmallVec<[quench_runtime::WasmType; 8]>,
            Option<quench_runtime::WasmType>,
        ),
        JsError,
    > {
        let signature = self
            .programs
            .wasm_signatures(program)
            .and_then(|signatures| signatures.get(function as usize))
            .ok_or_else(|| JsError::validation("missing Wasm import signature".into()))?;
        Ok((
            signature
                .params
                .iter()
                .copied()
                .collect::<smallvec::SmallVec<[quench_runtime::WasmType; 8]>>(),
            signature.results.first().copied(),
        ))
    }

    /// The function reference of imported `function` in instance `env`, resolved with
    /// `program` active.
    fn import_callee(
        &mut self,
        program: ProgramId,
        code: &ResidualProgram,
        env: Value,
        function: u32,
    ) -> Result<Value, JsError> {
        let active_program = self.replace_active_program(program);
        let callee = self.wasm_function_reference(code, function, env);
        self.set_active_program(active_program);
        callee
    }

    /// The function reference of imported `function` and the `this` value of its call.
    fn import_endpoints(
        &mut self,
        program: ProgramId,
        code: &ResidualProgram,
        env: Value,
        function: u32,
    ) -> Result<(Value, Value), JsError> {
        let callee = self.import_callee(program, code, env, function)?;
        Ok((callee, self.void_receiver(program)?))
    }

    /// The `this` value of an import call: the void constant of `program`.
    fn void_receiver(&self, program: ProgramId) -> Result<Value, JsError> {
        self.programs
            .constant(program, VOID_RESULT_CONSTANT)
            .ok_or_else(|| JsError::validation("missing Wasm void constant".into()))
    }

    /// The values of the Wasm `params` words at `args`, for a callout's arguments.
    ///
    /// # Safety
    /// `args` holds a word per parameter.
    unsafe fn import_values(
        &mut self,
        params: &[quench_runtime::WasmType],
        args: *const u64,
    ) -> smallvec::SmallVec<[Value; 8]> {
        let mut values: smallvec::SmallVec<[Value; 8]> = smallvec::SmallVec::new();
        for (offset, ty) in params.iter().enumerate() {
            // SAFETY: the caller passes a word per parameter.
            let bits = unsafe { *args.add(offset) };
            values.push(wasm_word_value(self, *ty, bits));
        }
        values
    }

    /// Runs the compiled body of defined import `defined` of `program` on `values`, giving its
    /// result bits, or `None` when there is no compiled body to run.
    fn run_defined_import(
        &mut self,
        program: ProgramId,
        env: Value,
        function: u32,
        values: &[Value],
        result_type: Option<quench_runtime::WasmType>,
    ) -> Result<Option<u64>, JsError> {
        let defined = self
            .programs
            .wasm_signatures(program)
            .and_then(|signatures| signatures.defined_index(function));
        let Some(defined) = defined else {
            return Ok(None);
        };
        let active_program = self.replace_active_program(program);
        let compiled = self.run_compiled(program, env, defined, values);
        self.set_active_program(active_program);
        if let Some(compiled) = compiled {
            let result = compiled?;
            let bits = wasm_call_vm::result_bits(self, program, result, result_type)?;
            return Ok(Some(bits));
        }
        Ok(None)
    }

    /// Calls `callee` with `receiver` as `this`: a host import of a JavaScript function runs
    /// as a compiled wrapper call, else the ordinary call.
    fn call_import_callee(
        &mut self,
        program: ProgramId,
        code: &ResidualProgram,
        callee: Value,
        receiver: Value,
        values: &[Value],
        current_memory: Value,
        memcpy_fast_path_hits: *mut u64,
    ) -> Result<Value, JsError> {
        let js_import = self
            .host_import_js_target(callee)
            .filter(|(_, _, signature)| values.len() == signature.params.len());
        if let Some((target, memcpy_capture, signature)) = js_import {
            self.call_compiled_js_wasm_import(
                program,
                code,
                callee,
                target,
                memcpy_capture,
                &signature,
                receiver,
                values,
                current_memory,
                memcpy_fast_path_hits,
            )
        } else {
            self.call_value(code, callee, receiver, values)
        }
    }
}

/// The error of an import whose program has no compiled code.
fn missing_program() -> JsError {
    JsError::validation("missing compiled Wasm program".into())
}
