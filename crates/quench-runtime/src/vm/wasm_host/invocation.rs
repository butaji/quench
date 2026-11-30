//! The host side of a call to a typed Wasm host function: its target, its arguments rooted for
//! the call, and the results it returns as Wasm values.

use super::*;

#[derive(Clone, Copy)]
enum WasmHostInvocation {
    Host(crate::WasmHostFunctionId),
    Js {
        function: Value,
        memcpy_capture: Option<(Value, usize)>,
    },
}

/// The invocation a host function's target names.
fn wasm_host_invocation(target: &crate::heap::WasmHostTarget) -> WasmHostInvocation {
    match target {
        crate::heap::WasmHostTarget::Host(id) => WasmHostInvocation::Host(*id),
        crate::heap::WasmHostTarget::Js(function) => WasmHostInvocation::Js {
            function: *function,
            memcpy_capture: None,
        },
        crate::heap::WasmHostTarget::JsEmscriptenMemcpy(target) => WasmHostInvocation::Js {
            function: target.function,
            memcpy_capture: Some((target.view_environment, target.view_slot)),
        },
    }
}

/// The host value of a reference of type `ty` held by `root` (`None` for a null reference).
fn wasm_host_reference(ty: crate::WasmType, root: Option<crate::RootId>) -> WasmHostValue {
    if matches!(
        ty,
        crate::WasmType::Reference {
            kind: crate::WasmReferenceKind::Internal(_)
                | crate::WasmReferenceKind::DeclaredGc { .. },
            ..
        }
    ) {
        WasmHostValue::GcRef(root)
    } else if matches!(
        ty,
        crate::WasmType::Reference {
            kind: crate::WasmReferenceKind::Function
                | crate::WasmReferenceKind::BottomFunction
                | crate::WasmReferenceKind::DeclaredFunction { .. },
            ..
        }
    ) {
        WasmHostValue::FuncRef(root)
    } else {
        WasmHostValue::ExternRef(root)
    }
}

impl Vm {
    pub(in crate::vm) fn call_wasm_host(&mut self, args: &[Value]) -> Result<Value, JsError> {
        let (target, signature) = self.wasm_host_target()?;
        if args.len() != signature.params.len() {
            return Err(JsError::validation(
                "Wasm host argument count mismatch".into(),
            ));
        }
        let id = match target {
            WasmHostInvocation::Host(id) => id,
            WasmHostInvocation::Js {
                function,
                memcpy_capture,
            } => {
                return self.call_wasm_js_import(
                    function,
                    memcpy_capture,
                    &signature,
                    args,
                    Value::UNDEFINED,
                    std::ptr::null_mut(),
                );
            }
        };
        let mut roots = Vec::new();
        let result = self.call_wasm_host_rooted(id, args, &signature, &mut roots);
        for root in roots {
            self.release_root(root);
        }
        result
    }

    /// The invocation a host function's environment names, and its signature.
    fn wasm_host_target(&self) -> Result<(WasmHostInvocation, Rc<WasmHostSignature>), JsError> {
        let environment = self
            .active_native_env()
            .ok_or_else(|| JsError::validation("missing Wasm host binding".into()))?;
        match self.heap.get(environment) {
            Some(Cell::WasmHostFunction { target, signature }) => {
                Ok((wasm_host_invocation(target), signature.clone()))
            }
            _ => Err(JsError::validation("invalid Wasm host binding".into())),
        }
    }

    /// Calls the embedding host function `id` with `args`, whose GC and function references are
    /// rooted in `roots` for the duration of the call; the result is the Wasm call's value.
    fn call_wasm_host_rooted(
        &mut self,
        id: crate::WasmHostFunctionId,
        args: &[Value],
        signature: &WasmHostSignature,
        roots: &mut Vec<crate::RootId>,
    ) -> Result<Value, JsError> {
        let arguments = self.wasm_host_arguments(args, signature, roots)?;
        let results = self
            .host
            .call_wasm(id, &arguments)
            .map_err(|error| JsError(error.into()))?;
        if results.len() != signature.results.len() {
            return Err(JsError::validation(
                "Wasm host result count mismatch".into(),
            ));
        }
        self.wasm_host_result(results, &signature.results)
    }

    /// The embedding values of the Wasm `args`, each decoded at its parameter type in `signature`.
    fn wasm_host_arguments(
        &mut self,
        args: &[Value],
        signature: &WasmHostSignature,
        roots: &mut Vec<crate::RootId>,
    ) -> Result<Vec<WasmHostValue>, JsError> {
        let mut arguments = Vec::with_capacity(args.len());
        for (&value, &ty) in args.iter().zip(&signature.params) {
            let value = self.decode_wasm_value(value, ty)?;
            arguments.push(self.wasm_host_argument(value, ty, roots));
        }
        Ok(arguments)
    }

    /// The embedding value of one decoded argument of type `ty`; a reference is rooted in `roots`.
    fn wasm_host_argument(
        &mut self,
        value: WasmValue,
        ty: crate::WasmType,
        roots: &mut Vec<crate::RootId>,
    ) -> WasmHostValue {
        match value {
            WasmValue::I32(value) => WasmHostValue::I32(value),
            WasmValue::I64(value) => WasmHostValue::I64(value),
            WasmValue::F32(value) => WasmHostValue::F32(value),
            WasmValue::F64(value) => WasmHostValue::F64(value),
            WasmValue::V128(value) => WasmHostValue::V128(value),
            WasmValue::FuncRef(value)
            | WasmValue::ExternRef(value)
            | WasmValue::GcRef(value) => {
                let root = (!value.is_null()).then(|| self.root(value));
                roots.extend(root);
                wasm_host_reference(ty, root)
            }
        }
    }

    /// The Wasm value of the host's `results`, each checked and decoded at its result type in
    /// `types`, as the call's single value: none, the one value, or an array of them.
    fn wasm_host_result(
        &mut self,
        results: Vec<WasmHostValue>,
        types: &[crate::WasmType],
    ) -> Result<Value, JsError> {
        let mut values = Vec::with_capacity(results.len());
        for (value, &ty) in results.into_iter().zip(types) {
            let value = self.wasm_host_result_value(value)?;
            if !value.fits_type(ty) {
                return Err(JsError::validation("Wasm host result type mismatch".into()));
            }
            let value = self.encode_wasm_value(value);
            self.decode_wasm_value(value, ty)?;
            values.push(value);
        }
        Ok(match values.as_slice() {
            [] => Value::UNDEFINED,
            [value] => *value,
            _ => self.heap.alloc_array(crate::heap::ArrayObject::new(
                    Self::empty_object(Value::NULL),
                    values,
                )),
        })
    }

    /// The Wasm value of one host result: a reference's root is read back to its value.
    fn wasm_host_result_value(&self, value: WasmHostValue) -> Result<WasmValue, JsError> {
        Ok(match value {
            WasmHostValue::I32(value) => WasmValue::I32(value),
            WasmHostValue::I64(value) => WasmValue::I64(value),
            WasmHostValue::F32(value) => WasmValue::F32(value),
            WasmHostValue::F64(value) => WasmValue::F64(value),
            WasmHostValue::V128(value) => WasmValue::V128(value),
            WasmHostValue::FuncRef(root)
            | WasmHostValue::ExternRef(root)
            | WasmHostValue::GcRef(root) => {
                let reference = match root {
                    Some(root) => self.root_value(root).ok_or_else(|| {
                        JsError::validation("invalid Wasm host result root".into())
                    })?,
                    None => Value::NULL,
                };
                if matches!(value, WasmHostValue::FuncRef(_)) {
                    WasmValue::FuncRef(reference)
                } else if matches!(value, WasmHostValue::GcRef(_)) {
                    WasmValue::GcRef(reference)
                } else {
                    WasmValue::ExternRef(reference)
                }
            }
        })
    }
}
