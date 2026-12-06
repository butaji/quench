//! error objects: host calls.

use super::*;

impl Vm {
    pub(in crate::vm) fn box_primitive_object(&mut self, value: Value) -> Result<Value, JsError> {
        if !self.core.heap.is_string(value)
            && !(self.core.heap.is_symbol(value)
                || matches!(self.core.heap.get(value), Some(Cell::BigInt(_))))
            && value.as_number().is_none()
            && value.as_bool().is_none()
        {
            return Ok(self.object());
        }
        let prototype = self
            .primitive_prototype(value)
            .unwrap_or(self.prototypes.object_proto);
        let object = self.core.heap.alloc_object(Self::empty_object(prototype));
        // A String wrapper's index properties are its text's (`string_wrapper`).
        // Its length is read without the units: boxing a rope for a sloppy function's `this`
        // left it flat for its life (V8-v7 RegExp's harness check: 491 input variants, 1.6 MB).
        if let Some(units) = self.core.heap.string(value).map(JsString::len) {
            let length = self.atom_state.length_atom;
            self.set_property_with_attributes(
                object,
                length,
                Value::number(units as f64),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            )?;
        }
        self.object_data_mut(object)
            .expect("primitive wrapper")
            .set_boxed_primitive(value);
        Ok(object)
    }

    pub(in crate::vm) fn box_bigint_object(
        &mut self,
        _p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        let realm = self.active_native_env().unwrap_or(self.core.realm.globals);
        let prototype = self
            .realm
            .intrinsics
            .builtin_prototypes
            .get(&(realm, Native::BigInt))
            .copied()
            .or_else(|| self.primitive_prototype(value))
            .unwrap_or(self.prototypes.object_proto);
        let object = self.core.heap.alloc_object(Self::empty_object(prototype));
        self.object_data_mut(object)
            .expect("bigint wrapper")
            .set_boxed_primitive(value);
        Ok(object)
    }

    pub(in crate::vm) fn call_host_done(
        &mut self,
        program: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let text = args
            .first()
            .copied()
            .filter(|value| !value.is_undefined())
            .map(|value| self.to_string(program, value))
            .transpose()?;
        HostContext::new(&mut *self.core.host).invoke(CapabilityId::Done, text.as_deref());
        Ok(Value::UNDEFINED)
    }

    pub(in crate::vm) fn function_native(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let function_realm = self.core.realm.globals;
        let (parameters, source) = self.dynamic_function_text(program, args)?;
        let kind = dynamic_function_kind(native);
        #[cfg(feature = "native-execution")]
        let native_program_id =
            self.native_function_program(program, kind, &parameters, &source)?;
        #[cfg(not(feature = "native-execution"))]
        let native_program_id: Option<super::super::program_store::ProgramId> = None;
        let program_id = match native_program_id {
            Some(id) => id,
            None => self.compile_dynamic_function(program, kind, &parameters, &source)?,
        };
        let origin = self.capture_eval_origin(program)?;
        self.program_state.programs.set_origin(
            program_id,
            super::super::program_store::CompilationOrigin::FunctionConstructor { caller: origin },
        );
        let function = self.run_dynamic_function(program, program_id, function_realm)?;
        self.finish_dynamic_function(function, kind, &parameters, &source)?;
        Ok(function)
    }

    /// The stored program of a dynamic function that native execution compiles, if it does; a
    /// syntax error it reports throws.
    #[cfg(feature = "native-execution")]
    fn native_function_program(
        &mut self,
        program: &ResidualProgram,
        kind: crate::compile::DynamicFunctionKind,
        parameters: &str,
        source: &str,
    ) -> Result<Option<super::super::program_store::ProgramId>, JsError> {
        let parts = kind.native_parts(self.specialization_part(), parameters, source);
        let native = match self
            .resolve_native_program(crate::compile::DYNAMIC_FUNCTION_SOURCE_NAME, &parts)
        {
            Ok(native) => native,
            Err(crate::NativeSourceError::Syntax(message)) => {
                return Err(self
                    .syntax_error_result(program, &message)
                    .expect_err("dynamic Function syntax errors must throw"));
            }
            Err(error) => return Err(JsError::validation(error.to_string())),
        };
        let Some(native) = native else {
            return Ok(None);
        };
        let prepared = self.prepare_native_script(native)?;
        let id = self
            .store_prepared_script(&prepared)?
            .ok_or_else(|| self.type_error(program, "dynamic program store is full".into()))?;
        Ok(Some(id))
    }

    /// Names the dynamic function `function` `anonymous` and gives it its source text.
    fn finish_dynamic_function(
        &mut self,
        function: Value,
        kind: crate::compile::DynamicFunctionKind,
        parameters: &str,
        source: &str,
    ) -> Result<(), JsError> {
        self.set_function_name_text(
            function,
            crate::compile::DYNAMIC_FUNCTION_PUBLIC_NAME.to_owned(),
        );
        let function_source = kind.source(parameters, source);
        self.set_function_source(function, &function_source)
    }

    /// The parameters and body text of a dynamic function from its arguments: every argument but
    /// the last is a parameter, and the last is the body.
    fn dynamic_function_text(
        &mut self,
        program: &ResidualProgram,
        args: &[Value],
    ) -> Result<(String, String), JsError> {
        let mut argument_strings = Vec::with_capacity(args.len());
        for argument in args {
            argument_strings.push(self.to_string(program, *argument)?);
        }
        let source = argument_strings.pop().unwrap_or_default();
        let parameters = argument_strings.join(",");
        Ok((parameters, source))
    }

    /// Compiles the dynamic function `kind` with `parameters` and `source` (through the host's
    /// compile cache when it keeps the program) and stores the program, returning its id.
    fn compile_dynamic_function(
        &mut self,
        program: &ResidualProgram,
        kind: crate::compile::DynamicFunctionKind,
        parameters: &str,
        source: &str,
    ) -> Result<super::super::program_store::ProgramId, JsError> {
        #[cfg(not(feature = "jit"))]
        {
            let _ = (kind, parameters, source);
            return Err(self.type_error(
                program,
                "dynamic source compilation requires the jit feature".into(),
            ));
        }
        #[cfg(feature = "jit")]
        {
            self.require_source_compilation(program)?;
            let dynamic = crate::compile::DynamicFunctionSource::new(parameters, source, kind);
            self.store_dynamic_function_program(program, &dynamic)
        }
    }

    /// Stores the program of a dynamic function source, reusing its kept compiled form when the
    /// host has one and keeping the form it compiles otherwise.
    #[cfg(feature = "jit")]
    fn store_dynamic_function_program(
        &mut self,
        program: &ResidualProgram,
        dynamic: &crate::compile::DynamicFunctionSource,
    ) -> Result<super::super::program_store::ProgramId, JsError> {
        let source_name = crate::compile::DYNAMIC_FUNCTION_SOURCE_NAME;
        // A Function body compiles from its text alone, so its compiled form goes through the
        // host's compile cache (`Host::kept_compiled_program`).
        let kept_key = [self.specialization_part(), dynamic.text.as_str()];
        let kept = self
            .host
            .kept_compiled_program(source_name, &kept_key)
            .and_then(|bytes| {
                let text = crate::bytecode::SourceText::Shared(std::sync::Arc::from(
                    dynamic.text.as_str(),
                ));
                let specialized = self.core.specialized;
                self.decode_cached_program(bytes, text, 0, source_name, specialized)
                    .ok()
            });
        let compiled = kept.is_none();
        let residual = match kept {
            Some(residual) => residual,
            None => self.specialize_dynamic_function(program, dynamic, source_name)?,
        };
        let Some(program_id) = self.store_dynamic_program(residual) else {
            return Err(self.type_error(program, "dynamic program store is full".into()));
        };
        if compiled {
            self.keep_compiled_dynamic_program(source_name, &kept_key, program_id);
        }
        Ok(program_id)
    }

    /// Specializes a dynamic function's source text, a syntax error or stack exhaustion throwing.
    fn specialize_dynamic_function(
        &mut self,
        program: &ResidualProgram,
        dynamic: &crate::compile::DynamicFunctionSource,
        source_name: &str,
    ) -> Result<ResidualProgram, JsError> {
        crate::Engine::specialize_function_constructor(dynamic, source_name, &*self, false).map_err(
            |diagnostics| {
                if diagnostics
                    .iter()
                    .any(crate::compile::Diagnostic::is_stack_exhausted)
                {
                    return self.stack_exhaustion_error();
                }
                let message = diagnostics.first().map_or_else(
                    || "invalid Function source".to_owned(),
                    |diagnostic| diagnostic.syntax_message().to_owned(),
                );
                self.syntax_error_result(program, &message)
                    .expect_err("dynamic Function syntax errors must throw")
            },
        )
    }

    /// Keeps the compiled form of the dynamic program `program_id` in the host's compile cache,
    /// while the cache's budget of kept dynamic functions lasts.
    fn keep_compiled_dynamic_program(
        &mut self,
        source_name: &str,
        kept_key: &[&str; 2],
        program_id: super::super::program_store::ProgramId,
    ) {
        if self.program_state.dynamic_functions_to_keep > 0
            && let Some(compiled) = self.program_state.programs.get(program_id)
            && let Some(bytes) = self.encode_cached_program(&compiled)
        {
            self.core
                .host
                .keep_compiled_program(source_name, kept_key, &bytes);
            self.program_state.dynamic_functions_to_keep -= 1;
        }
    }

    /// Creates the closure of the dynamic function program `program_id` in `function_realm`.
    fn run_dynamic_function(
        &mut self,
        program: &ResidualProgram,
        program_id: super::super::program_store::ProgramId,
        function_realm: Value,
    ) -> Result<Value, JsError> {
        let residual = self
            .programs
            .get(program_id)
            .ok_or_else(|| self.type_error(program, "dynamic program is unavailable".into()))?;
        let active_program = self.replace_active_program(program_id);
        let result = (|| {
            let function = residual
                .functions
                .iter()
                .enumerate()
                .find(|(_, function)| {
                    function.header().parent == Some(super::super::ROOT_FUNCTION_ID)
                })
                .map(|(id, _)| id as u32)
                .ok_or_else(|| {
                    self.type_error(program, "dynamic Function body is unavailable".into())
                })?;
            self.closure_in_realm(&residual, function, Value::NULL, function_realm)
        })();
        self.set_active_program(active_program);
        result
    }

    pub(in crate::vm) fn call_host(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if native == Native::HostDone {
            self.call_host_done(program, args)
        } else if native == Native::CreateRealm {
            self.create_realm(program)
        } else if native == Native::Boolean {
            Ok(
                if args
                    .first()
                    .copied()
                    .is_some_and(|value| self.truthy(value))
                {
                    Value::TRUE
                } else {
                    Value::FALSE
                },
            )
        } else if native == Native::BigInt {
            self.bigint_constructor(program, args.first().copied())
        } else {
            self.function_native(program, native, args)
        }
    }
}

/// The kind of the dynamic function a constructor native creates.
fn dynamic_function_kind(native: Native) -> crate::compile::DynamicFunctionKind {
    match native {
        Native::AsyncFunction => crate::compile::DynamicFunctionKind::Async,
        Native::GeneratorFunction => crate::compile::DynamicFunctionKind::Generator,
        Native::AsyncGeneratorFunction => crate::compile::DynamicFunctionKind::AsyncGenerator,
        _ => crate::compile::DynamicFunctionKind::Ordinary,
    }
}
