//! WebAssembly JS API: module compile.

use super::*;
use crate::heap::BufferState;

impl Vm {
    /// `WebAssembly.Module.exports(module)`: a descriptor array of the module's exports.
    pub(super) fn wasm_module_export_descriptors(
        &mut self,
        p: &ResidualProgram,
        module: Value,
    ) -> Result<Value, JsError> {
        let module = self.wasm_module_of(p, module)?;
        let descriptors = module
            .exports()
            .iter()
            .map(|export| (export.name.clone(), export.kind))
            .collect::<Vec<_>>();
        let mut values = Vec::with_capacity(descriptors.len());
        for (name, kind) in descriptors {
            values.push(self.wasm_descriptor(
                p,
                &[
                    (crate::vm::static_atoms::static_atom!("name"), &name),
                    (crate::vm::static_atoms::static_atom!("kind"), crate::WasmExternKind::from(kind).name()),
                ],
            )?);
        }
        Ok(self.new_array(values))
    }

    /// `WebAssembly.Module.customSections(module, sectionName)`: a buffer per custom section of that name.
    pub(super) fn wasm_module_custom_sections(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let arg = |index: usize| args.get(index).copied().unwrap_or(Value::UNDEFINED);
        let module = self.wasm_module_of(p, arg(0))?;
        // `sectionName` is a required DOMString.
        let Some(&name) = args.get(1) else {
            return Err(self.type_error(
                p,
                "WebAssembly.Module.customSections(): Argument 1 must be a string".into(),
            ));
        };
        let name = self.to_string(p, name)?;
        let sections = module
            .custom_sections_named(&name)
            .map(<[u8]>::to_vec)
            .collect::<Vec<_>>();
        let mut values = Vec::with_capacity(sections.len());
        for bytes in sections {
            values.push(self.new_array_buffer_cell(bytes.into(), BufferState::Fixed));
        }
        Ok(self.new_array(values))
    }

    /// A promise settled with `result`: fulfilled with its value or rejected with the
    /// thrown value of its error.
    pub(super) fn settled_promise(
        &mut self,
        p: &ResidualProgram,
        result: Result<Value, JsError>,
    ) -> Result<Value, JsError> {
        let payload = match &result {
            Ok(value) => *value,
            Err(error) => error.thrown_value().unwrap_or(Value::UNDEFINED),
        };
        let promise = self.with_call_roots([payload], |vm| vm.promise_object())?;
        match result {
            Ok(value) => self.promise_resolve_value(p, promise, value)?,
            Err(error) => {
                let reason = self.thrown_value_for(p, error);
                self.promise_settle(p, promise, PromiseState::Rejected, reason)?;
            }
        }
        Ok(promise)
    }

    /// Run `f` with the host over a Wasm source's bytes, borrowed in place (a module binary
    /// is megabytes; copying it doubles the compile's peak). Detached sources read empty.
    pub(super) fn with_wasm_source<T>(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        consumer: Native,
        f: impl FnOnce(&mut dyn Host, &[u8]) -> T,
    ) -> Result<T, JsError> {
        let Some((buffer, range)) = self.wasm_source_range(source) else {
            return Err(self.wasm_source_argument_error(p, consumer));
        };
        let Some(Cell::ArrayBuffer { bytes, state, .. }) = self.heap.get(buffer) else {
            return Ok(f(&mut *self.host, &[]));
        };
        let read = bytes.read();
        Ok(f(
            &mut *self.host,
            if state.detached() {
                &[]
            } else {
                read.get(range).unwrap_or_default()
            },
        ))
    }

    /// The buffer and byte range a buffer source covers; `None` for any other value.
    fn wasm_source_range(&self, source: Value) -> Option<(Value, std::ops::Range<usize>)> {
        match self.heap.get(source) {
            Some(Cell::ArrayBuffer { state, .. }) if state.shared() => None,
            Some(Cell::ArrayBuffer { .. } | Cell::TypedArray { .. }) => {
                self.embedding_buffer_range(source)
            }
            _ => None,
        }
    }

    /// The TypeError of a `consumer` whose source is not a buffer source.
    fn wasm_source_argument_error(&mut self, p: &ResidualProgram, consumer: Native) -> JsError {
        let name = wasm_source_consumer_name(consumer);
        let required = if consumer == Native::WebAssemblyInstantiate {
            "a buffer source or a WebAssembly.Module object"
        } else {
            "a buffer source"
        };
        self.type_error(
            p,
            format!("WebAssembly.{name}(): Argument 0 must be {required}"),
        )
    }

    pub(super) fn wasm_compile_module(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        consumer: Native,
    ) -> Result<Value, JsError> {
        let mode = self.execution.mode();
        let compiled = self.with_wasm_source(p, source, consumer, |host, bytes| {
            (!bytes.is_empty()).then(|| host.compile_wasm(bytes, mode))
        })?;
        let Some(compiled) = compiled else {
            let name = wasm_source_consumer_name(consumer);
            return Err(self.wasm_js_error(
                p,
                Native::WasmCompileError,
                format!("WebAssembly.{name}(): BufferSource argument is empty"),
            ));
        };
        let module =
            compiled.map_err(|message| self.wasm_js_error(p, Native::WasmCompileError, message))?;
        Ok(self.heap.alloc(Cell::WasmObject {
            object: Box::new(Self::empty_object(self.module.wasm_js.module)),
            slot: WasmObjectSlot::Module(Box::new(module)),
        }))
    }

    /// `WebAssembly.instantiate`: a module source instantiates to its instance alone;
    /// bytes compile and instantiate to a `{ module, instance }` result.
    pub(super) fn wasm_instantiate_source(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        imports: Value,
    ) -> Result<Value, JsError> {
        if let Some(Cell::WasmObject {
            slot: WasmObjectSlot::Module(module),
            ..
        }) = self.heap.get(source)
        {
            let module = (**module).clone();
            return self.wasm_instantiate(p, &module, imports);
        }
        let module_object = self.wasm_compile_module(p, source, Native::WebAssemblyInstantiate)?;
        let module_root = self.heap.root(module_object);
        let module = self.wasm_module_of(p, module_object)?;
        let instance = self.wasm_instantiate(p, &module, imports);
        let module_object = self.heap.root_value(module_root).expect("rooted module");
        self.heap.release_root(module_root);
        let instance = instance?;
        let result = self.object();
        self.set_named(p, result, crate::vm::static_atoms::static_atom!("module"), module_object)?;
        self.set_named(p, result, crate::vm::static_atoms::static_atom!("instance"), instance)?;
        Ok(result)
    }

    pub(super) fn wasm_module_of(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<crate::WasmModule, JsError> {
        match self.heap.get(value) {
            Some(Cell::WasmObject {
                slot: WasmObjectSlot::Module(module),
                ..
            }) => Ok((**module).clone()),
            _ => Err(self.type_error(p, "argument must be a WebAssembly.Module".into())),
        }
    }

    /// The value an import names in the `imports` object: its field `name.name` of the module
    /// namespace `name.module`, which must be an object.
    fn wasm_import_field(
        &mut self,
        p: &ResidualProgram,
        imports: Value,
        name: &crate::WasmImportName,
    ) -> Result<Value, JsError> {
        let module_atom = self.intern_atom(&name.module);
        let namespace = self.get_property(p, imports, module_atom)?;
        if !self.is_object_like(namespace) {
            return Err(self.type_error(
                p,
                format!(
                    "WebAssembly import module '{}' must be an object",
                    name.module
                ),
            ));
        }
        let field_atom = self.intern_atom(&name.name);
        self.get_property(p, namespace, field_atom)
    }

    /// Resolves each import of `module` (`import_kinds`, in order) from the `imports` object to a
    /// value of its kind, rooted in `roots` in import order.
    fn resolve_wasm_import_values(
        &mut self,
        p: &ResidualProgram,
        module: &crate::WasmModule,
        imports: Value,
        import_kinds: &[(crate::WasmImportName, ExternalKind)],
        roots: &mut Vec<RootId>,
    ) -> Result<(), JsError> {
        let mut function_index = 0;
        for (name, kind) in import_kinds {
            let value = self.wasm_import_field(p, imports, name)?;
            let value = match kind {
                ExternalKind::Func | ExternalKind::FuncExact => {
                    let index = function_index;
                    function_index += 1;
                    self.wasm_import_function(p, module, index, value, name)?
                }
                ExternalKind::Global => self.wasm_import_global(p, module, name, value)?,
                ExternalKind::Memory => self.wasm_import_object(p, value, name, |cell| {
                    matches!(cell, Cell::WasmMemory { .. })
                })?,
                ExternalKind::Table => self.wasm_import_object(p, value, name, |cell| {
                    matches!(cell, Cell::WasmTable { .. })
                })?,
                ExternalKind::Tag => self.wasm_import_object(p, value, name, |cell| {
                    matches!(cell, Cell::WasmTag { .. })
                })?,
            };
            roots.push(self.root(value));
        }
        Ok(())
    }

    /// Resolves each import from `imports`, instantiates `module` and returns its
    /// `WebAssembly.Instance`.
    pub(super) fn wasm_instantiate(
        &mut self,
        p: &ResidualProgram,
        module: &crate::WasmModule,
        imports: Value,
    ) -> Result<Value, JsError> {
        let import_kinds = module
            .import_kinds()
            .into_iter()
            .map(|(name, kind)| (name.clone(), kind))
            .collect::<Vec<_>>();
        if !imports.is_undefined() && !self.is_object_like(imports) {
            return Err(self.type_error(p, "WebAssembly imports argument must be an object".into()));
        }
        if !import_kinds.is_empty() && imports.is_undefined() {
            return Err(self.type_error(p, "WebAssembly module requires an imports object".into()));
        }
        let mut roots = Vec::with_capacity(import_kinds.len());
        let resolved = self
            .resolve_wasm_import_values(p, module, imports, &import_kinds, &mut roots)
            .and_then(|()| self.instantiate_wasm_module_with_imports(module, &roots));
        for root in roots {
            self.release_root(root);
        }
        let instance = resolved?;
        let exports = self.wasm_exports_object(p, &instance);
        self.release_root(instance.environment);
        let exports = exports?;
        Ok(self.heap.alloc(Cell::WasmObject {
            object: Box::new(Self::empty_object(self.module.wasm_js.instance)),
            slot: WasmObjectSlot::Instance { exports },
        }))
    }
}
