//! WebAssembly JS API: import resolution.

use super::*;

impl Vm {
    pub(super) fn wasm_import_function(
        &mut self,
        p: &ResidualProgram,
        module: &crate::WasmModule,
        index: usize,
        value: Value,
        name: &crate::WasmImportName,
    ) -> Result<Value, JsError> {
        if !self.is_function(value) {
            return Err(self.wasm_js_error(
                p,
                Native::WasmLinkError,
                format!(
                    "WebAssembly import '{}.{}' must be callable",
                    name.module, name.name
                ),
            ));
        }
        if let Some(closure) = self.wasm_exported_closure(value) {
            return Ok(closure);
        }
        let signature = module
            .signatures
            .get(index)
            .cloned()
            .ok_or_else(|| JsError::validation("invalid Wasm import signature".into()))?;
        let target = self
            .emscripten_memcpy_view_capture(value, &signature)
            .map_or(
                WasmHostTarget::Js(value),
                |(view_environment, view_slot)| {
                    WasmHostTarget::JsEmscriptenMemcpy(Box::new(
                        crate::heap::WasmHostMemcpyTarget {
                            function: value,
                            view_environment,
                            view_slot,
                        },
                    ))
                },
            );
        self.create_owned_wasm_host_function(
            &name.name,
            target,
            signature,
            Some(module.signatures.clone()),
        )
    }

    pub(super) fn wasm_import_global(
        &mut self,
        p: &ResidualProgram,
        module: &crate::WasmModule,
        name: &crate::WasmImportName,
        value: Value,
    ) -> Result<Value, JsError> {
        if matches!(self.heap.get(value), Some(Cell::WasmGlobal { .. })) {
            return Ok(value);
        }
        let (ty, mutable) = module
            .globals
            .iter()
            .find_map(|global| match &global.initial {
                crate::WasmGlobalInitializer::Import { ty, name: import }
                    if import.index == name.index =>
                {
                    Some((*ty, global.mutable))
                }
                _ => None,
            })
            .ok_or_else(|| JsError::validation("invalid Wasm global import".into()))?;
        let numeric =
            value.as_number().is_some() || matches!(self.heap.get(value), Some(Cell::BigInt(_)));
        if mutable || (!numeric && !matches!(ty, WasmType::Reference { .. })) {
            return Err(self.wasm_js_error(
                p,
                Native::WasmLinkError,
                format!(
                    "WebAssembly global import '{}.{}' has the wrong type",
                    name.module, name.name
                ),
            ));
        }
        let declarations = module.signatures.declarations.clone();
        let encoded = self.js_to_wasm(p, value, ty, Some(&declarations))?;
        Ok(self.alloc_wasm_global(encoded, ty, declarations, false))
    }

    pub(super) fn wasm_import_object(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        name: &crate::WasmImportName,
        accepts: impl Fn(&Cell) -> bool,
    ) -> Result<Value, JsError> {
        if self.heap.get(value).is_some_and(accepts) {
            return Ok(value);
        }
        Err(self.wasm_js_error(
            p,
            Native::WasmLinkError,
            format!(
                "WebAssembly import '{}.{}' has the wrong kind",
                name.module, name.name
            ),
        ))
    }

    /// Calls the JavaScript callable behind an imported host function with the encoded
    /// Wasm `args`, returning the encoded result.
    pub(in crate::vm) fn call_wasm_js_import(
        &mut self,
        function: Value,
        memcpy_capture: Option<(Value, usize)>,
        signature: &crate::WasmSignature,
        args: &[Value],
        current_memory: Value,
        memcpy_fast_path_hits: *mut u64,
    ) -> Result<Value, JsError> {
        let program = self
            .programs
            .get(self.active_program)
            .ok_or_else(|| JsError::validation("missing host caller program".into()))?;
        // Only a concrete reference type needs the caller's declarations to convert.
        let declarations = signature
            .params
            .iter()
            .chain(&signature.results)
            .any(|ty| ty.requires_declarations())
            .then(|| self.programs.wasm_signatures(self.active_program))
            .flatten()
            .map(|signatures| signatures.declarations.clone());
        let mut arguments: smallvec::SmallVec<[Value; 8]> = smallvec::SmallVec::new();
        for (&value, &ty) in args.iter().zip(&signature.params) {
            arguments.push(self.wasm_to_js(&program, value, ty, declarations.as_ref())?);
        }
        let result = if let Some((view_environment, view_slot)) = memcpy_capture {
            let view = self
                .heap
                .environment_slot(view_environment, view_slot)
                .unwrap_or(Value::UNDEFINED);
            let copy_within_atom = self.intern_atom("copyWithin");
            let direct_copy = self.try_emscripten_memcpy_same_memory(
                view,
                current_memory,
                signature,
                args,
                copy_within_atom,
            )?;
            if direct_copy {
                note_emscripten_memcpy_fast_path(memcpy_fast_path_hits);
                Value::UNDEFINED
            } else if self.can_inline_emscripten_memcpy(view, copy_within_atom) {
                let _stack = self.enter_stack()?;
                self.check_execution_interrupt()?;
                let end = Value::number(
                    arguments[1].as_number().unwrap_or_default()
                        + arguments[2].as_number().unwrap_or_default(),
                );
                self.typed_array_native(
                    &program,
                    Native::Uint8ArrayCopyWithin,
                    view,
                    &[arguments[0], arguments[1], end],
                )?
            } else {
                self.call_value(&program, function, Value::UNDEFINED, &arguments)?
            }
        } else {
            self.call_value(&program, function, Value::UNDEFINED, &arguments)?
        };
        match signature.results.as_slice() {
            [] => Ok(Value::UNDEFINED),
            [ty] => self.js_to_wasm(&program, result, *ty, declarations.as_ref()),
            types => {
                let roots = self.iterable_to_rooted_list(&program, result)?;
                let converted = (|| {
                    if roots.len() != types.len() {
                        return Err(self.type_error(
                            &program,
                            "Wasm import returned the wrong number of results".into(),
                        ));
                    }
                    let mut values = Vec::with_capacity(types.len());
                    for (&root, &ty) in roots.iter().zip(types) {
                        let value = self.heap.root_value(root).expect("rooted result");
                        values.push(self.js_to_wasm_value(&program, value, ty, declarations.as_ref())?);
                    }
                    Ok(values)
                })();
                for root in roots {
                    self.heap.release_root(root);
                }
                let encoded = converted?
                    .into_iter()
                    .map(|value| self.encode_wasm_value(value))
                    .collect::<Vec<_>>();
                Ok(self.heap.alloc_array(crate::heap::ArrayObject::new(
                        Self::empty_object(Value::NULL),
                        encoded,
                    )))
            }
        }
    }

    /// What a JavaScript-backed import's call yields to its Wasm caller for the callee's
    /// returned `value`: `undefined` for no result, else its encoded ToWebAssemblyValue for the
    /// scalar `result` (`CallCompletion::ToWasm`).
    pub(in crate::vm) fn wasm_import_result(&mut self, p: &ResidualProgram, value: Value, result: Option<WasmType>) -> Result<Value, JsError> {
        match result {
            None => Ok(Value::UNDEFINED),
            Some(ty) => self.js_to_wasm(p, value, ty, None),
        }
    }
}
