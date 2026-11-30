//! The embedding API's WebAssembly surface: executing and instantiating modules, host functions, exports and references.

use super::*;

impl<H: Host> Runtime<H> {
    /// Invoke a typed Wasm entry in the existing VM, preserving host roots.
    /// The first invocation initializes the VM; `execute` still starts a fresh execution.
    pub fn execute_wasm(
        &mut self,
        function: &crate::WasmFunction,
        args: &[crate::WasmValue],
    ) -> Result<Option<crate::WasmValue>, JsError> {
        self.vm.execute_wasm(function, args)
    }

    /// Invoke a typed Wasm function with its complete result vector.
    pub fn execute_wasm_values(
        &mut self,
        function: &crate::WasmFunction,
        args: &[crate::WasmValue],
    ) -> Result<Vec<crate::WasmValue>, JsError> {
        self.vm.execute_wasm_values(function, args)
    }

    /// Check a live value against an ownerless embedding type without coercion.
    /// Concrete declaration types require their module owner and return false here.
    /// Reference handles follow the usual Runtime rooting contract.
    pub fn wasm_value_matches_type(&self, value: crate::WasmValue, ty: crate::WasmType) -> bool {
        self.vm.wasm_value_matches_type(value, ty)
    }

    /// Allocate a rooted opaque host identity without starting a new guest execution.
    pub fn create_wasm_host_reference(&mut self) -> RootId {
        self.vm.create_wasm_host_reference()
    }

    /// Convert a live host value to the internal anyref hierarchy.
    pub fn internalize_wasm_reference(
        &mut self,
        value: Value,
    ) -> Result<crate::WasmValue, JsError> {
        self.vm
            .decode_wasm_value(value, crate::WasmType::EXTERNREF)?;
        Ok(crate::WasmValue::GcRef(self.vm.wasm_external_conversion(
            crate::wasm::reference::ExternalConversion::Internalize,
            value,
        )))
    }

    /// Recover the original external payload without allocation or identity changes.
    pub fn externalize_wasm_reference(&self, value: crate::WasmValue) -> Result<Value, JsError> {
        let crate::WasmValue::GcRef(value) = value else {
            return Err(JsError::validation(
                "expected internal Wasm reference".into(),
            ));
        };
        self.vm.decode_wasm_value(
            value,
            crate::wasm::reference::ExternalConversion::Externalize.input_type(),
        )?;
        Ok(self.vm.wasm_external_value(value))
    }

    pub fn execute_wasm_i32(
        &mut self,
        function: &crate::WasmI32Function,
        args: &[i32],
    ) -> Result<Option<i32>, JsError> {
        self.vm.execute_wasm_i32(function, args)
    }

    /// Instantiate independent scalar bindings in this runtime's shared heap.
    pub fn instantiate_wasm(
        &mut self,
        function: &crate::WasmFunction,
    ) -> Result<crate::WasmInstance, JsError> {
        self.vm.instantiate_wasm(function)
    }

    /// Instantiate a validated module, including modules with only globals.
    pub fn instantiate_wasm_module(
        &mut self,
        module: &crate::WasmModule,
    ) -> Result<crate::WasmInstance, JsError> {
        self.vm.instantiate_wasm_module(module)
    }

    /// Imports are rooted handles in `module.imports()` declaration order.
    /// The instance retains each original resource; release import roots afterward.
    pub fn instantiate_wasm_module_with_imports(
        &mut self,
        module: &crate::WasmModule,
        imports: &[RootId],
    ) -> Result<crate::WasmInstance, JsError> {
        self.vm
            .instantiate_wasm_module_with_imports(module, imports)
    }

    /// Project a memory's ordinary heap identity. Root it before subsequent VM work.
    pub fn wasm_memory(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        self.vm.wasm_memory(instance, index)
    }

    /// Project the original tag identity. Root it before subsequent VM work.
    pub fn wasm_tag(&self, instance: &crate::WasmInstance, index: u32) -> Result<Value, JsError> {
        self.vm.wasm_tag(instance, index)
    }

    /// Project a table's ordinary heap identity. Root it before subsequent VM work.
    pub fn wasm_table(&self, instance: &crate::WasmInstance, index: u32) -> Result<Value, JsError> {
        self.vm.wasm_table(instance, index)
    }

    /// Project the original function identity. Root it before subsequent VM work.
    /// Create a typed native callable owned by this runtime and embedding.
    pub fn wasm_host_function(
        &mut self,
        name: &str,
        id: crate::WasmHostFunctionId,
        signature: crate::WasmSignature,
    ) -> Result<RootId, JsError> {
        let function = self.vm.create_wasm_host_function(
            name,
            crate::heap::WasmHostTarget::Host(id),
            signature,
        )?;
        Ok(self.root(function))
    }

    pub fn invoke_wasm_host_function(
        &mut self,
        root: RootId,
        args: &[crate::WasmValue],
    ) -> Result<Vec<crate::WasmValue>, JsError> {
        self.vm.invoke_wasm_host_function(root, args)
    }

    pub fn wasm_function(
        &mut self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        self.vm.wasm_function(instance, index)
    }

    pub fn invoke_wasm(
        &mut self,
        instance: &crate::WasmInstance,
        index: u32,
        args: &[crate::WasmValue],
    ) -> Result<Option<crate::WasmValue>, JsError> {
        self.vm.invoke_wasm(instance, index, args)
    }

    pub fn invoke_wasm_values(
        &mut self,
        instance: &crate::WasmInstance,
        index: u32,
        args: &[crate::WasmValue],
    ) -> Result<Vec<crate::WasmValue>, JsError> {
        self.vm.invoke_wasm_values(instance, index, args)
    }

    pub fn wasm_global(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<crate::WasmValue, JsError> {
        self.vm.wasm_global(instance, index)
    }

    /// Project the global identity for rooted imports and re-exports.
    pub fn wasm_global_binding(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        self.vm.wasm_global_binding(instance, index)
    }

    pub fn release_wasm(&mut self, instance: crate::WasmInstance) -> bool {
        self.release_root(instance.environment)
    }
}
