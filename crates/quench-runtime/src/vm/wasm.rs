use super::*;

mod allocation;
pub mod command;
mod execution;
mod instantiation;
mod memory_access;
mod value_codec;

mod imports;

/// The decoded results of a Wasm call. One result is held inline (`SCALAR_RETURN_ARITY`),
/// so a scalar call returns without a heap allocation.
pub(super) type WasmResults =
    smallvec::SmallVec<[crate::WasmValue; crate::wasm::SCALAR_RETURN_ARITY]>;

impl Vm {
    #[quench_macros::test_visible]
    pub(crate) fn execute_wasm_i32(
        &mut self,
        function: &crate::WasmI32Function,
        args: &[i32],
    ) -> Result<Option<i32>, JsError> {
        if function
            .signature()
            .params
            .iter()
            .any(|ty| *ty != crate::WasmType::I32)
            || function
                .signature()
                .results
                .iter()
                .any(|ty| *ty != crate::WasmType::I32)
        {
            return Err(JsError::validation(
                "function requires the typed Wasm boundary".into(),
            ));
        }
        let args: smallvec::SmallVec<[crate::WasmValue; super::call_arguments::INLINE_ARGUMENTS]> =
            args.iter().copied().map(crate::WasmValue::I32).collect();
        self.execute_wasm(function, &args).map(|result| {
            result.map(|value| {
                let crate::WasmValue::I32(value) = value else {
                    unreachable!("checked i32 signature")
                };
                value
            })
        })
    }

    #[quench_macros::test_visible]
    pub(crate) fn execute_wasm(
        &mut self,
        function: &crate::WasmFunction,
        args: &[crate::WasmValue],
    ) -> Result<Option<crate::WasmValue>, JsError> {
        Self::require_single_wasm_result(function)?;
        let result = self.execute_wasm_unbound(function, args)?;
        function
            .signature()
            .results
            .first()
            .map(|ty| {
                self.decode_wasm_value_in(
                    result,
                    *ty,
                    Some(&function.module.signatures.declarations),
                )
            })
            .transpose()
    }

    pub(crate) fn execute_wasm_values(
        &mut self,
        function: &crate::WasmFunction,
        args: &[crate::WasmValue],
    ) -> Result<Vec<crate::WasmValue>, JsError> {
        let result = self.execute_wasm_unbound(function, args)?;
        self.decode_wasm_results(function, result)
    }

    fn execute_wasm_unbound(
        &mut self,
        function: &crate::WasmFunction,
        args: &[crate::WasmValue],
    ) -> Result<Value, JsError> {
        if !function.module.signatures.imports().is_empty()
            || !function.module.globals.is_empty()
            || !function.module.memories.is_empty()
            || !function.module.data.is_empty()
            || !function.module.tables.is_empty()
            || !function.module.elements.is_empty()
            || !function.module.tags.is_empty()
            || function.module.start.is_some()
        {
            return Err(JsError::validation(
                "Wasm state requires a rooted instance".into(),
            ));
        }
        // A stateless function still runs in an instance (its record is what compiled code enters).
        let instance = self.instantiate_wasm_module(&function.module)?;
        let result = match self.root_value(instance.environment) {
            Some(environment) => self.execute_wasm_in_environment(function, args, environment),
            None => Err(JsError::validation("invalid Wasm instance root".into())),
        };
        self.heap.release_root(instance.environment);
        result
    }

    #[quench_macros::test_visible]
    pub(crate) fn instantiate_wasm(
        &mut self,
        function: &crate::WasmFunction,
    ) -> Result<crate::WasmInstance, JsError> {
        self.instantiate_wasm_module(&function.module)
    }

    #[quench_macros::test_visible]
    pub(crate) fn instantiate_wasm_module(
        &mut self,
        module: &crate::WasmModule,
    ) -> Result<crate::WasmInstance, JsError> {
        self.instantiate_wasm_module_with_imports(module, &[])
    }

    #[quench_macros::test_visible]
    pub(crate) fn invoke_wasm(
        &mut self,
        instance: &crate::WasmInstance,
        index: u32,
        args: &[crate::WasmValue],
    ) -> Result<Option<crate::WasmValue>, JsError> {
        let function = instance
            .module
            .function(index)
            .ok_or_else(|| JsError::validation("Wasm function index out of bounds".into()))?;
        Self::require_single_wasm_result(&function)?;
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::validation("invalid Wasm instance root".into()))?;
        let result = self.execute_wasm_in_environment(&function, args, environment)?;
        function
            .signature()
            .results
            .first()
            .map(|ty| {
                self.decode_wasm_value_in(
                    result,
                    *ty,
                    Some(&function.module.signatures.declarations),
                )
            })
            .transpose()
    }

    #[quench_macros::test_visible]
    pub(crate) fn invoke_wasm_values(
        &mut self,
        instance: &crate::WasmInstance,
        index: u32,
        args: &[crate::WasmValue],
    ) -> Result<Vec<crate::WasmValue>, JsError> {
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::validation("invalid Wasm instance root".into()))?;
        let function = instance
            .module
            .function(index)
            .ok_or_else(|| JsError::validation("Wasm function index out of bounds".into()))?;
        let result = self.execute_wasm_in_environment(&function, args, environment)?;
        self.decode_wasm_results(&function, result)
    }
}
