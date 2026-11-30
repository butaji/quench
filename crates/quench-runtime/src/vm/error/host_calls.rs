//! error objects: host calls.

use super::*;

impl Vm {
    pub(in crate::vm) fn box_primitive_object(&mut self, value: Value) -> Result<Value, JsError> {
        if !self.heap.is_string(value)
            && !(self.heap.is_symbol(value) || matches!(self.heap.get(value), Some(Cell::BigInt(_))))
            && value.as_number().is_none() && value.as_bool().is_none()
        { return Ok(self.object()); }
        let prototype = self.primitive_prototype(value).unwrap_or(self.object_proto);
        let object = self.heap.alloc_object(Self::empty_object(prototype));
        // A String wrapper's index properties are its text's (`string_wrapper`).
        // Its length is read without the units: boxing a rope for a sloppy function's `this`
        // left it flat for its life (V8-v7 RegExp's harness check: 491 input variants, 1.6 MB).
        if let Some(units) = self.heap.string(value).map(JsString::len) {
            let length = self.length_atom;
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
        let realm = self.active_native_env().unwrap_or(self.realm.globals);
        let prototype = self
            .realm
            .intrinsics
            .builtin_prototypes
            .get(&(realm, Native::BigInt))
            .copied()
            .or_else(|| self.primitive_prototype(value))
            .unwrap_or(self.object_proto);
        let object = self.heap.alloc_object(Self::empty_object(prototype));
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
        HostContext::new(&mut *self.host).invoke(CapabilityId::Done, text.as_deref());
        Ok(Value::UNDEFINED)
    }

    pub(in crate::vm) fn function_native(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let function_realm = self.realm.globals;
        let mut argument_strings = Vec::with_capacity(args.len());
        for argument in args {
            argument_strings.push(self.to_string(program, *argument)?);
        }
        let source = argument_strings.pop().unwrap_or_default();
        let parameters = argument_strings.join(",");
        let kind = match native {
            Native::AsyncFunction => crate::compile::DynamicFunctionKind::Async,
            Native::GeneratorFunction => crate::compile::DynamicFunctionKind::Generator,
            Native::AsyncGeneratorFunction => crate::compile::DynamicFunctionKind::AsyncGenerator,
            _ => crate::compile::DynamicFunctionKind::Ordinary,
        };
        #[cfg(feature = "native-execution")]
        let native_program = {
            let parts = kind.native_parts(self.specialization_part(), &parameters, &source);
            match self.resolve_native_program(crate::compile::DYNAMIC_FUNCTION_SOURCE_NAME, &parts) {
                Ok(program) => program,
                Err(crate::NativeSourceError::Syntax(message)) => return self.syntax_error_result(program, &message),
                Err(error) => return Err(JsError::validation(error.to_string())),
            }
        };
        #[cfg(feature = "native-execution")]
        let native_program_id = if let Some(native) = native_program {
            let prepared = self.prepare_native_script(native)?;
            Some(self.store_prepared_script(&prepared)?.ok_or_else(|| self.type_error(program, "dynamic program store is full".into()))?)
        } else { None };
        #[cfg(not(feature = "native-execution"))]
        let native_program_id: Option<super::super::program_store::ProgramId> = None;
        let program_id = if let Some(id) = native_program_id { id } else {
            #[cfg(not(feature = "source"))]
            {
                return Err(self.type_error(program, "dynamic source compilation requires the source feature".into()));
            }
            #[cfg(feature = "source")]
            {
            self.require_source_compilation(program)?;
            let dynamic = crate::compile::DynamicFunctionSource::new(&parameters, &source, kind);
            let source_name = crate::compile::DYNAMIC_FUNCTION_SOURCE_NAME;
            // A Function body compiles from its text alone, so its compiled form goes through the
            // host's compile cache (`Host::kept_compiled_program`).
            let kept_key = [self.specialization_part(), dynamic.text.as_str()];
            let kept = self.host.kept_compiled_program(source_name, &kept_key).and_then(|bytes| {
                let text = crate::bytecode::SourceText::Shared(std::sync::Arc::from(dynamic.text.as_str()));
                let specialized = self.specialized;
                self.decode_cached_program(bytes, text, 0, source_name, specialized).ok()
            });
            let compiled = kept.is_none();
            let residual = match kept {
                Some(residual) => residual,
                None => crate::Engine::specialize_function_constructor(&dynamic, source_name, &*self, false)
                    .map_err(|diagnostics| {
                        if diagnostics
                            .iter()
                            .any(crate::compile::Diagnostic::is_stack_exhausted)
                        {
                            return self.stack_exhaustion_error();
                        }
                        let message = diagnostics
                            .first()
                            .map_or_else(|| "invalid Function source".to_owned(), |diagnostic| diagnostic.syntax_message().to_owned());
                        self.syntax_error_result(program, &message)
                            .expect_err("dynamic Function syntax errors must throw")
                    })?,
            };
            let Some(program_id) = self.store_dynamic_program(residual) else {
                return Err(self.type_error(program, "dynamic program store is full".into()));
            };
            if compiled
                && self.dynamic_functions_to_keep > 0
                && let Some(compiled) = self.programs.get(program_id)
                && let Some(bytes) = self.encode_cached_program(&compiled)
            {
                self.host.keep_compiled_program(source_name, &kept_key, &bytes);
                self.dynamic_functions_to_keep -= 1;
            }
            program_id
            }
        };
        let origin = self.capture_eval_origin(program)?;
        self.programs.set_origin(
            program_id,
            super::super::program_store::CompilationOrigin::FunctionConstructor { caller: origin },
        );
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
                .find(|(_, function)| function.header().parent == Some(super::super::ROOT_FUNCTION_ID))
                .map(|(id, _)| id as u32)
                .ok_or_else(|| {
                    self.type_error(program, "dynamic Function body is unavailable".into())
                })?;
            self.closure_in_realm(&residual, function, Value::NULL, function_realm)
        })();
        self.set_active_program(active_program);
        let function = result?;
        self.set_function_name_text(
            function,
            crate::compile::DYNAMIC_FUNCTION_PUBLIC_NAME.to_owned(),
        );
        let function_source = kind.source(&parameters, &source);
        self.set_function_source(function, &function_source)?;
        Ok(function)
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
