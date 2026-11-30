//! Typed embedding calls through ordinary native functions and VM root leases.

use super::*;
use crate::{WasmHostValue, WasmSignature, WasmValue};
use crate::wasm::WasmHostSignature;
use super::wasm_js::WASM_INLINE_ARGUMENTS;

#[derive(Clone, Copy)]
enum WasmHostInvocation {
    Host(crate::WasmHostFunctionId),
    Js {
        function: Value,
        memcpy_capture: Option<(Value, usize)>,
    },
}

impl Vm {
    /// A host function of an embedding signature, whose types name no declarations.
    pub(crate) fn create_wasm_host_function(
        &mut self,
        name: &str,
        target: crate::heap::WasmHostTarget,
        signature: WasmSignature,
    ) -> Result<Value, JsError> {
        self.create_owned_wasm_host_function(name, target, signature, None)
    }

    /// A host function whose signature's declared types, if any, resolve in `owner`.
    pub(crate) fn create_owned_wasm_host_function(
        &mut self,
        name: &str,
        target: crate::heap::WasmHostTarget,
        signature: WasmSignature,
        owner: Option<Rc<crate::wasm::WasmSignatures>>,
    ) -> Result<Value, JsError> {
        if owner.is_none()
            && signature
                .params
                .iter()
                .chain(&signature.results)
                .any(|ty| ty.requires_declarations())
        {
            return Err(JsError::validation(
                "embedded Wasm signature requires a declaration owner".into(),
            ));
        }
        if self.programs.len() == 0 {
            type Empty = std::iter::Empty<
                Result<wasmparser::Operator<'static>, wasmparser::BinaryReaderError>,
            >;
            let bootstrap = crate::Engine::lower_wasm_module_definition::<Empty>(
                "wasm-host-bootstrap",
                [],
                &crate::WasmTypes::default(),
                &[],
            )
            .map_err(|error| JsError::validation(error.to_string()))?;
            self.initialize_shared(&bootstrap.program, super::builtins::RealmScope::Core)?;
        }
        let length = signature.params.len();
        let environment = self.heap.alloc(Cell::WasmHostFunction {
            target,
            signature: Rc::new(crate::wasm::WasmHostSignature { signature, owner }),
        });
        let function = self.native_with_env(Native::WasmHost, environment);
        self.set_builtin_function_name(function, name)?;
        let atom = self.length_atom;
        self.set_property_with_attributes(
            function,
            atom,
            Value::number(length as f64),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        )?;
        Ok(function)
    }

    pub(crate) fn invoke_wasm_host_function(
        &mut self,
        root: crate::RootId,
        args: &[WasmValue],
    ) -> Result<Vec<WasmValue>, JsError> {
        let function = self
            .root_value(root)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm host function root"))?;
        let Some(FunctionRecord {
            kind: FunctionKind::Native(Native::WasmHost),
            env,
            ..
        }) = self.heap.function(function)
        else {
            return Err(JsError::wasm_link("not a typed Wasm host function"));
        };
        let Some(Cell::WasmHostFunction { signature, .. }) = self.heap.get(*env) else {
            return Err(JsError::validation("invalid Wasm host binding".into()));
        };
        let signature = signature.clone();
        if args.len() != signature.params.len() {
            return Err(JsError::validation("Wasm argument count mismatch".into()));
        }
        let mut arguments: smallvec::SmallVec<[Value; WASM_INLINE_ARGUMENTS]> =
            smallvec::SmallVec::with_capacity(args.len());
        for (&value, &ty) in args.iter().zip(&signature.params) {
            if !value.fits_type(ty) {
                return Err(JsError::validation("Wasm argument type mismatch".into()));
            }
            let value = self.encode_wasm_value(value);
            self.decode_wasm_value(value, ty)?;
            arguments.push(value);
        }
        let program = self
            .programs
            .get(self.active_program)
            .ok_or_else(|| JsError::validation("missing host caller program".into()))?;
        let result = self.call_value(&program, function, Value::UNDEFINED, &arguments)?;
        self.decode_wasm_result_types(&signature.results, result, signature.declarations())
            .map(super::wasm::WasmResults::into_vec)
    }

    /// The JavaScript callee of the host import `function`, its memcpy capture where it has one,
    /// and its host signature, shared with the cell rather than copied. `None` for a function
    /// that is no host function, or a host-backed import.
    pub fn host_import_js_target(
        &self,
        function: Value,
    ) -> Option<(Value, Option<(Value, usize)>, Rc<WasmHostSignature>)> {
        let Some(FunctionRecord {
            kind: FunctionKind::Native(Native::WasmHost),
            env,
            ..
        }) = self.heap.function(function)
        else {
            return None;
        };
        match self.heap.get(*env) {
            Some(Cell::WasmHostFunction { target, signature }) => match target {
                crate::heap::WasmHostTarget::Js(target) => Some((*target, None, signature.clone())),
                crate::heap::WasmHostTarget::JsEmscriptenMemcpy(target) => Some((
                    target.function,
                    Some((target.view_environment, target.view_slot)),
                    signature.clone(),
                )),
                crate::heap::WasmHostTarget::Host(_) => None,
            },
            _ => None,
        }
    }

    pub(super) fn wasm_callable_signature(&self, function: Value) -> Option<&WasmSignature> {
        match self.heap.function(function)? {
            FunctionRecord {
                kind: FunctionKind::User(program, index),
                ..
            } => self.programs.wasm_function_signature(*program, *index),
            FunctionRecord {
                kind: FunctionKind::Native(Native::WasmHost),
                env,
                ..
            } => {
                let Cell::WasmHostFunction { signature, .. } = self.heap.get(*env)? else {
                    return None;
                };
                Some(signature)
            }
            _ => None,
        }
    }

    pub fn wasm_callable_matches(
        &self,
        function: Value,
        expected: &crate::wasm::WasmSignatures,
        expected_index: u32,
        exact: bool,
    ) -> Option<bool> {
        match self.heap.function(function)? {
            FunctionRecord {
                kind: FunctionKind::User(program, index),
                ..
            } => {
                let actual = self.programs.wasm_signatures(*program)?;
                Some(expected.accepts(
                    expected_index,
                    actual,
                    actual.defined_type_index(*index)?,
                    exact,
                ))
            }
            FunctionRecord {
                kind: FunctionKind::Native(Native::WasmHost),
                ..
            } => Some(
                expected.accepts_embedded(expected_index, self.wasm_callable_signature(function)?),
            ),
            _ => None,
        }
    }

    pub(super) fn call_wasm_host(&mut self, args: &[Value]) -> Result<Value, JsError> {
        let environment = self
            .active_native_env()
            .ok_or_else(|| JsError::validation("missing Wasm host binding".into()))?;
        let (target, signature) = match self.heap.get(environment) {
            Some(Cell::WasmHostFunction { target, signature }) => {
                let target = match target {
                    crate::heap::WasmHostTarget::Host(id) => WasmHostInvocation::Host(*id),
                    crate::heap::WasmHostTarget::Js(function) => WasmHostInvocation::Js {
                        function: *function,
                        memcpy_capture: None,
                    },
                    crate::heap::WasmHostTarget::JsEmscriptenMemcpy(target) => {
                        WasmHostInvocation::Js {
                            function: target.function,
                            memcpy_capture: Some((target.view_environment, target.view_slot)),
                        }
                    }
                };
                (target, signature.clone())
            }
            _ => return Err(JsError::validation("invalid Wasm host binding".into())),
        };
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
        let result = (|| {
            let mut arguments = Vec::with_capacity(args.len());
            for (&value, &ty) in args.iter().zip(&signature.params) {
                let value = self.decode_wasm_value(value, ty)?;
                arguments.push(match value {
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
                });
            }
            let results = self
                .host
                .call_wasm(id, &arguments)
                .map_err(|error| JsError(error.into()))?;
            if results.len() != signature.results.len() {
                return Err(JsError::validation(
                    "Wasm host result count mismatch".into(),
                ));
            }
            let mut values = Vec::with_capacity(results.len());
            for (value, &ty) in results.into_iter().zip(&signature.results) {
                let value = match value {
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
                };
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
        })();
        for root in roots {
            self.release_root(root);
        }
        result
    }

    /// Calls a JS-backed Wasm import from compiled code without dispatching
    /// through its `Native::WasmHost` wrapper. Keep the wrapper's VM boundary
    /// observable state while sharing the ordinary JS import conversion path.
    pub fn call_compiled_js_wasm_import(
        &mut self,
        program: ProgramId,
        p: &ResidualProgram,
        wrapper: Value,
        target: Value,
        memcpy_capture: Option<(Value, usize)>,
        signature: &WasmSignature,
        receiver: Value,
        args: &[Value],
        current_memory: Value,
        memcpy_fast_path_hits: *mut u64,
    ) -> Result<Value, JsError> {
        let call_roots = self.active_call_roots.len();
        self.active_call_roots.extend(
            [wrapper, receiver, current_memory]
                .into_iter()
                .chain(args.iter().copied()),
        );
        self.profile.call_target(0, args.len());

        let realm = match self.heap.function(wrapper) {
            Some(record)
                if self.record_realm(record) == self.realm.globals || !self.is_shared_native(wrapper) =>
            {
                self.record_realm(record)
            }
            _ => self.realm.globals,
        };
        let previous_program = self.replace_active_program(program);
        let previous_global = self.switch_realm_global(realm);
        let native_depth = self.host_frame_count();
        self.push_host_frame(wrapper, Value::UNDEFINED, self.frames.len(), super::activation::NativeCallBoundary::Opaque);

        // The compiled-callout boundary catches Rust panics. Catch here long
        // enough to restore the state this shortcut installs before resuming
        // the panic to that boundary.
        let called = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _stack = self.enter_stack()?;
            self.check_execution_interrupt()?;
            let receiver = self.string_method_receiver(p, Native::WasmHost, receiver)?;
            self.with_call_roots([receiver, current_memory], |vm| {
                vm.call_wasm_js_import(
                    target,
                    memcpy_capture,
                    signature,
                    args,
                    current_memory,
                    memcpy_fast_path_hits,
                )
            })
        }));

        self.truncate_host_frames(native_depth);
        self.switch_realm_global(previous_global);
        self.set_active_program(previous_program);
        self.active_call_roots.truncate(call_roots);
        match called {
            Ok(result) => result,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }
}

#[cfg(test)]
mod tests;
