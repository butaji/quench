//! Typed embedding calls through ordinary native functions and VM root leases.

use super::wasm_js::WASM_INLINE_ARGUMENTS;
use super::*;
use crate::wasm::WasmHostSignature;
use crate::{WasmHostValue, WasmSignature, WasmValue};

mod invocation;

impl Vm {
    /// A host function of an embedding signature, whose types name no declarations.
    #[quench_macros::test_visible]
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
        self.ensure_wasm_host_bootstrap()?;
        let length = signature.params.len();
        let environment = self.core.heap.alloc(Cell::WasmHostFunction {
            target,
            signature: Rc::new(crate::wasm::WasmHostSignature { signature, owner }),
        });
        let function = self.native_with_env(Native::WasmHost, environment);
        self.set_builtin_function_name(function, name)?;
        self.set_wasm_host_function_length(function, length)?;
        Ok(function)
    }

    /// Lowers the bootstrap program that hosts Wasm functions run in, when no program exists yet.
    fn ensure_wasm_host_bootstrap(&mut self) -> Result<(), JsError> {
        if self.program_state.programs.len() == 0 {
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
        Ok(())
    }

    /// Defines the `length` of a host function: its parameter count, read-only and configurable.
    fn set_wasm_host_function_length(
        &mut self,
        function: Value,
        length: usize,
    ) -> Result<(), JsError> {
        let atom = self.atom_state.length_atom;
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
        )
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
        }) = self.core.heap.function(function)
        else {
            return Err(JsError::wasm_link("not a typed Wasm host function"));
        };
        let Some(Cell::WasmHostFunction { signature, .. }) = self.core.heap.get(*env) else {
            return Err(JsError::validation("invalid Wasm host binding".into()));
        };
        let signature = signature.clone();
        if args.len() != signature.params.len() {
            return Err(JsError::validation("Wasm argument count mismatch".into()));
        }
        let arguments = self.encode_wasm_host_arguments(args, &signature)?;
        let program = self
            .programs
            .get(self.program_state.active_program)
            .ok_or_else(|| JsError::validation("missing host caller program".into()))?;
        let result = self.call_value(&program, function, Value::UNDEFINED, &arguments)?;
        self.decode_wasm_result_types(&signature.results, result, signature.declarations())
            .map(super::wasm::WasmResults::into_vec)
    }

    /// The VM values of the host call's `args`, each checked against its parameter type in `signature`.
    fn encode_wasm_host_arguments(
        &mut self,
        args: &[WasmValue],
        signature: &WasmHostSignature,
    ) -> Result<smallvec::SmallVec<[Value; WASM_INLINE_ARGUMENTS]>, JsError> {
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
        Ok(arguments)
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
        }) = self.core.heap.function(function)
        else {
            return None;
        };
        match self.core.heap.get(*env) {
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
        match self.core.heap.function(function)? {
            FunctionRecord {
                kind: FunctionKind::User(program, index),
                ..
            } => self
                .program_state
                .programs
                .wasm_function_signature(*program, *index),
            FunctionRecord {
                kind: FunctionKind::Native(Native::WasmHost),
                env,
                ..
            } => {
                let Cell::WasmHostFunction { signature, .. } = self.core.heap.get(*env)? else {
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
        match self.core.heap.function(function)? {
            FunctionRecord {
                kind: FunctionKind::User(program, index),
                ..
            } => {
                let actual = self.program_state.programs.wasm_signatures(*program)?;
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
        let call_roots = self.call_stack.active_call_roots.len();
        self.call_stack.active_call_roots.extend(
            [wrapper, receiver, current_memory]
                .into_iter()
                .chain(args.iter().copied()),
        );
        self.core.profile.call_target(0, args.len());
        let import = WasmJsImport {
            target,
            memcpy_capture,
            signature,
            args,
            current_memory,
            memcpy_fast_path_hits,
        };
        let called = self.call_wasm_js_import_for_wrapper(program, p, wrapper, receiver, import);
        self.call_stack.active_call_roots.truncate(call_roots);
        match called {
            Ok(result) => result,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    /// Runs `import` for the host `wrapper` in the wrapper's realm and in program `program`, inside a
    /// host frame of the wrapper; the realm, program and frames are restored when it returns.
    fn call_wasm_js_import_for_wrapper(
        &mut self,
        program: ProgramId,
        p: &ResidualProgram,
        wrapper: Value,
        receiver: Value,
        import: WasmJsImport<'_>,
    ) -> std::thread::Result<Result<Value, JsError>> {
        let realm = self.wasm_host_wrapper_realm(wrapper);
        let previous_program = self.replace_active_program(program);
        let previous_global = self.switch_realm_global(realm);
        let native_depth = self.host_frame_count();
        self.push_host_frame(
            wrapper,
            Value::UNDEFINED,
            self.call_stack.frames.len(),
            super::activation::NativeCallBoundary::Opaque,
        );
        let called = self.call_wasm_js_import_in_host_frame(p, receiver, import);

        self.truncate_host_frames(native_depth);
        self.switch_realm_global(previous_global);
        self.set_active_program(previous_program);
        called
    }

    /// The realm a host wrapper's JS-backed import runs in: the wrapper's own realm when it is the
    /// current one or the wrapper is not shared, else the current realm's global.
    fn wasm_host_wrapper_realm(&self, wrapper: Value) -> Value {
        match self.core.heap.function(wrapper) {
            Some(record)
                if self.record_realm(record) == self.core.realm.globals
                    || !self.is_shared_native(wrapper) =>
            {
                self.record_realm(record)
            }
            _ => self.core.realm.globals,
        }
    }

    /// Runs the JS-backed import `import` for `receiver` inside the host frame its wrapper pushed.
    /// The compiled-callout boundary catches Rust panics. Catch here long
    /// enough to restore the state this shortcut installs before resuming
    /// the panic to that boundary.
    fn call_wasm_js_import_in_host_frame(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        import: WasmJsImport<'_>,
    ) -> std::thread::Result<Result<Value, JsError>> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _stack = self.enter_stack()?;
            self.check_execution_interrupt()?;
            let receiver = self.string_method_receiver(p, Native::WasmHost, receiver)?;
            self.with_call_roots([receiver, import.current_memory], |vm| {
                vm.call_wasm_js_import(
                    import.target,
                    import.memcpy_capture,
                    import.signature,
                    import.args,
                    import.current_memory,
                    import.memcpy_fast_path_hits,
                )
            })
        }))
    }
}

/// The arguments of a JS-backed Wasm import called from compiled code, past its receiver.
struct WasmJsImport<'a> {
    target: Value,
    memcpy_capture: Option<(Value, usize)>,
    signature: &'a WasmSignature,
    args: &'a [Value],
    current_memory: Value,
    memcpy_fast_path_hits: *mut u64,
}
