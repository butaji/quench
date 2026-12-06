//! WebAssembly runtime: execution.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(crate) fn wasm_function(
        &mut self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm instance root"))?;
        let id = self.register_wasm_program(&instance.module)?;
        let previous = self.replace_active_program(id);
        let result = self.wasm_function_reference(instance.module.residual(), index, environment);
        self.set_active_program(previous);
        result
    }

    #[quench_macros::test_visible]
    pub(crate) fn wasm_tag(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        if index as usize >= instance.module.tags.len() {
            return Err(JsError::validation("Wasm tag index out of bounds".into()));
        }
        let module = &instance.module;
        let base = module.globals.len()
            + module.memories.len()
            + module.data.len()
            + module.tables.len()
            + module.elements.len();
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::validation("released Wasm instance".into()))?;
        self.core
            .heap
            .environment_slot(environment, base + index as usize)
            .filter(|value| matches!(self.core.heap.get(*value), Some(Cell::WasmTag { .. })))
            .ok_or_else(|| JsError::validation("invalid Wasm tag binding".into()))
    }

    #[quench_macros::test_visible]
    pub(crate) fn wasm_table(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        instance
            .module
            .tables
            .get(index as usize)
            .ok_or_else(|| JsError::wasm_link("unknown Wasm table export"))?;
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm instance root"))?;
        let slot = instance.module.globals.len()
            + instance.module.memories.len()
            + instance.module.data.len()
            + index as usize;
        self.core
            .heap
            .environment_slot(environment, slot)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm table export binding"))
    }

    #[quench_macros::test_visible]
    pub(crate) fn wasm_global(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<crate::WasmValue, JsError> {
        self.wasm_global_read(self.wasm_global_binding(instance, index)?)
    }

    #[quench_macros::test_visible]
    pub(crate) fn wasm_global_binding(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        instance
            .module
            .globals
            .get(index as usize)
            .ok_or_else(|| JsError::wasm_link("Wasm global index out of bounds"))?;
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm instance root"))?;
        self.core
            .heap
            .environment_slot(environment, index as usize)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm global binding"))
    }

    pub(super) fn require_single_wasm_result(
        function: &crate::WasmFunction,
    ) -> Result<(), JsError> {
        if function.signature().results.len() > crate::wasm::SCALAR_RETURN_ARITY {
            return Err(JsError::validation(
                "function requires the multi-result Wasm boundary".into(),
            ));
        }
        Ok(())
    }

    #[quench_macros::test_visible]
    pub(super) fn execute_wasm_in_environment(
        &mut self,
        function: &crate::WasmFunction,
        args: &[crate::WasmValue],
        environment: Value,
    ) -> Result<Value, JsError> {
        let program = &function.module.program;
        program
            .validate_unless_proven()
            .map_err(JsError::validation)?;
        self.check_wasm_entry_arguments(function, args)?;
        let id = self.register_wasm_program(&function.module)?;
        let defined = function.module.signatures.defined_index(function.entry);
        let imported = defined
            .is_none()
            .then(|| self.imported_wasm_reference(function, id, environment))
            .transpose()?;
        let args = self.encode_wasm_entry_arguments(args);
        let previous = self.replace_active_program(id);
        let compiled = defined.and_then(|index| self.run_compiled(id, environment, index, &args));
        let result = match (defined, imported) {
            _ if compiled.is_some() => compiled.expect("checked"),
            (Some(index), _) => self.call_user(
                program,
                index,
                environment,
                Value::UNDEFINED,
                &args,
                CallContext::Internal,
            ),
            (_, Some(callee)) => self.call_value(program, callee, Value::UNDEFINED, &args),
            _ => unreachable!("validated Wasm function target"),
        };
        self.set_active_program(previous);
        #[cfg(feature = "profile-aggregate")]
        self.report_wasm_entry_profile(id);
        result
    }

    /// Reports the dispatch profile of program `id` after an entry call, unless the census
    /// already reported it.
    #[cfg(feature = "profile-aggregate")]
    fn report_wasm_entry_profile(&mut self, id: ProgramId) {
        if !self
            .core
            .profile
            .report_dispatch_census_if_enabled(id.raw())
            && let Some(code) = self.program_state.programs.get(id)
        {
            self.core.profile.report(&self.core.heap, id.raw(), &code);
        }
    }

    /// Checks the arguments of a call to `function` against its signature, and decodes each
    /// reference argument at its parameter type.
    fn check_wasm_entry_arguments(
        &mut self,
        function: &crate::WasmFunction,
        args: &[crate::WasmValue],
    ) -> Result<(), JsError> {
        if args.len() != function.signature().params.len() {
            return Err(JsError::validation("Wasm argument count mismatch".into()));
        }
        if args
            .iter()
            .zip(&function.signature().params)
            .any(|(value, ty)| !value.fits_type(*ty))
        {
            return Err(JsError::validation("Wasm argument type mismatch".into()));
        }
        for (&value, &ty) in args.iter().zip(&function.signature().params) {
            if let crate::WasmValue::FuncRef(reference)
            | crate::WasmValue::ExternRef(reference)
            | crate::WasmValue::GcRef(reference) = value
            {
                self.decode_wasm_value_in(
                    reference,
                    ty,
                    Some(&function.module.signatures.declarations),
                )?;
            }
        }
        Ok(())
    }

    /// The reference of an imported entry function, made in the instance program `id`.
    fn imported_wasm_reference(
        &mut self,
        function: &crate::WasmFunction,
        id: ProgramId,
        environment: Value,
    ) -> Result<Value, JsError> {
        let previous = self.replace_active_program(id);
        let result =
            self.wasm_function_reference(&function.module.program, function.entry, environment);
        self.set_active_program(previous);
        result
    }

    /// The entry call's arguments as VM values.
    fn encode_wasm_entry_arguments(
        &mut self,
        args: &[crate::WasmValue],
    ) -> smallvec::SmallVec<[Value; super::super::wasm_js::WASM_INLINE_ARGUMENTS]> {
        args.iter()
            .copied()
            .map(|value| self.encode_wasm_value(value))
            .collect()
    }
}
