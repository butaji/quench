//! WebAssembly JS API: import resolution.

use super::emscripten_memcpy::EMSCRIPTEN_MEMCPY_COUNT_ARGUMENT;
use super::*;

/// What an Emscripten `memcpy` call's capture needs of the call it makes: the Wasm signature and
/// arguments, the converted JavaScript arguments, the memory it copies within, and the counter
/// of its fast-path hits.
struct EmscriptenMemcpyCall<'a> {
    signature: &'a crate::WasmSignature,
    args: &'a [Value],
    arguments: &'a [Value],
    current_memory: Value,
    fast_path_hits: *mut u64,
}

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
        let target = self.wasm_import_host_target(value, &signature);
        self.create_owned_wasm_host_function(
            &name.name,
            target,
            signature,
            Some(module.signatures.clone()),
        )
    }

    /// The host target of the JavaScript function `value` imported at `signature`: the function
    /// itself, or its Emscripten `memcpy` with the view it captures.
    fn wasm_import_host_target(
        &mut self,
        value: Value,
        signature: &crate::WasmSignature,
    ) -> WasmHostTarget {
        self.emscripten_memcpy_view_capture(value, signature)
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
            )
    }

    pub(super) fn wasm_import_global(
        &mut self,
        p: &ResidualProgram,
        module: &crate::WasmModule,
        name: &crate::WasmImportName,
        value: Value,
    ) -> Result<Value, JsError> {
        if matches!(self.core.heap.get(value), Some(Cell::WasmGlobal { .. })) {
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
        let numeric = value.as_number().is_some()
            || matches!(self.core.heap.get(value), Some(Cell::BigInt(_)));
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
        if self.core.heap.get(value).is_some_and(accepts) {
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
            .get(self.program_state.active_program)
            .ok_or_else(|| JsError::validation("missing host caller program".into()))?;
        let declarations = self.wasm_import_declarations(signature);
        let arguments =
            self.wasm_import_js_arguments(&program, args, signature, declarations.as_ref())?;
        let result = match memcpy_capture {
            Some(capture) => {
                let call = EmscriptenMemcpyCall {
                    signature,
                    args,
                    arguments: &arguments,
                    current_memory,
                    fast_path_hits: memcpy_fast_path_hits,
                };
                self.call_emscripten_memcpy_import(&program, function, capture, call)?
            }
            None => self.call_value(&program, function, Value::UNDEFINED, &arguments)?,
        };
        match signature.results.as_slice() {
            [] => Ok(Value::UNDEFINED),
            [ty] => self.js_to_wasm(&program, result, *ty, declarations.as_ref()),
            types => {
                self.encode_wasm_import_results(&program, result, types, declarations.as_ref())
            }
        }
    }

    /// The declarations of the caller's program that a host import's signature converts with: only
    /// a concrete reference type needs them.
    fn wasm_import_declarations(
        &self,
        signature: &crate::WasmSignature,
    ) -> Option<crate::WasmTypes> {
        signature
            .params
            .iter()
            .chain(&signature.results)
            .any(|ty| ty.requires_declarations())
            .then(|| {
                self.program_state
                    .programs
                    .wasm_signatures(self.program_state.active_program)
            })
            .flatten()
            .map(|signatures| signatures.declarations.clone())
    }

    /// The JavaScript values of the encoded Wasm `args`, each converted at its parameter type.
    fn wasm_import_js_arguments(
        &mut self,
        program: &ResidualProgram,
        args: &[Value],
        signature: &crate::WasmSignature,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<smallvec::SmallVec<[Value; 8]>, JsError> {
        let mut arguments: smallvec::SmallVec<[Value; 8]> = smallvec::SmallVec::new();
        for (&value, &ty) in args.iter().zip(&signature.params) {
            arguments.push(self.wasm_to_js(program, value, ty, declarations)?);
        }
        Ok(arguments)
    }

    /// Calls the JavaScript `function` of an Emscripten `memcpy` import, whose view is the
    /// capture's: a copy within the same memory runs directly, an inlinable view copies in place,
    /// and any other call goes to `function` itself.
    fn call_emscripten_memcpy_import(
        &mut self,
        program: &ResidualProgram,
        function: Value,
        (view_environment, view_slot): (Value, usize),
        call: EmscriptenMemcpyCall<'_>,
    ) -> Result<Value, JsError> {
        let view = self
            .heap
            .environment_slot(view_environment, view_slot)
            .unwrap_or(Value::UNDEFINED);
        let copy_within_atom = self.atom_state.runtime_atoms.copy_within;
        let direct_copy = self.try_emscripten_memcpy_same_memory(
            view,
            call.current_memory,
            call.signature,
            call.args,
            copy_within_atom,
        )?;
        if direct_copy {
            note_emscripten_memcpy_fast_path(call.fast_path_hits);
            Ok(Value::UNDEFINED)
        } else if self.can_inline_emscripten_memcpy(view, copy_within_atom) {
            self.copy_emscripten_memcpy_inline(program, view, call.arguments)
        } else {
            self.call_value(program, function, Value::UNDEFINED, call.arguments)
        }
    }

    /// The copy of an Emscripten `memcpy` made in place on `view`, as `copyWithin` of its
    /// destination, source and end, the end being the source plus the byte count.
    fn copy_emscripten_memcpy_inline(
        &mut self,
        program: &ResidualProgram,
        view: Value,
        arguments: &[Value],
    ) -> Result<Value, JsError> {
        let _stack = self.enter_stack()?;
        self.check_execution_interrupt()?;
        let end = Value::number(
            arguments[1].as_number().unwrap_or_default()
                + arguments[EMSCRIPTEN_MEMCPY_COUNT_ARGUMENT]
                    .as_number()
                    .unwrap_or_default(),
        );
        self.typed_array_native(
            program,
            Native::Uint8ArrayCopyWithin,
            view,
            &[arguments[0], arguments[1], end],
        )
    }

    /// The encoded Wasm results of a JavaScript import that returns several values: the iterable
    /// `result` gives one value per type of `types`, converted at its type and packed as an array.
    fn encode_wasm_import_results(
        &mut self,
        program: &ResidualProgram,
        result: Value,
        types: &[WasmType],
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<Value, JsError> {
        let roots = self.iterable_to_rooted_list(program, result)?;
        let converted = (|| {
            if roots.len() != types.len() {
                return Err(self.type_error(
                    program,
                    "Wasm import returned the wrong number of results".into(),
                ));
            }
            let mut values = Vec::with_capacity(types.len());
            for (&root, &ty) in roots.iter().zip(types) {
                let value = self.core.heap.root_value(root).expect("rooted result");
                values.push(self.js_to_wasm_value(program, value, ty, declarations)?);
            }
            Ok(values)
        })();
        for root in roots {
            self.core.heap.release_root(root);
        }
        let encoded = converted?
            .into_iter()
            .map(|value| self.encode_wasm_value(value))
            .collect::<Vec<_>>();
        Ok(self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(Value::NULL),
            encoded,
        )))
    }

    /// What a JavaScript-backed import's call yields to its Wasm caller for the callee's
    /// returned `value`: `undefined` for no result, else its encoded ToWebAssemblyValue for the
    /// scalar `result` (`CallCompletion::ToWasm`).
    pub(in crate::vm) fn wasm_import_result(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        result: Option<WasmType>,
    ) -> Result<Value, JsError> {
        match result {
            None => Ok(Value::UNDEFINED),
            Some(ty) => self.js_to_wasm(p, value, ty, None),
        }
    }
}
