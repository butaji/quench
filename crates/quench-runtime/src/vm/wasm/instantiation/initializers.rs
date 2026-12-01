//! WebAssembly runtime: the constant initializers of an instance's bindings, evaluated against its
//! environment: the dependencies a constant expression reads, and the values they give.

use super::*;

impl Vm {
    pub(super) fn evaluate_wasm_initializer(
        &mut self,
        module: &crate::WasmModule,
        expression: &crate::WasmConstantExpression,
        environment: Value,
    ) -> Result<crate::WasmValue, JsError> {
        let name = "wasm-instance-initializer";
        let mut effect_error = None;
        let value = expression
            .evaluate(name, Some(&module.signatures.declarations), |dependency| {
                self.wasm_initializer_effect(
                    module,
                    environment,
                    name,
                    dependency,
                    &mut effect_error,
                )
            })
            .map_err(|error| {
                effect_error.unwrap_or_else(|| JsError::validation(error.to_string()))
            })?;
        if let crate::WasmValue::FuncRef(reference)
        | crate::WasmValue::ExternRef(reference)
        | crate::WasmValue::GcRef(reference) = value
        {
            self.decode_wasm_value_in(
                reference,
                expression.value_type(),
                Some(&module.signatures.declarations),
            )?;
        }
        Ok(value)
    }

    /// The value of one dependency of an initializer expression. A failure of an aggregate's
    /// allocation is kept in `effect_error`, the error the expression reports.
    fn wasm_initializer_effect(
        &mut self,
        module: &crate::WasmModule,
        environment: Value,
        name: &str,
        dependency: crate::wasm::WasmInitializerEffect<'_>,
        effect_error: &mut Option<JsError>,
    ) -> Result<crate::WasmValue, crate::Diagnostic> {
        match dependency {
            crate::wasm::WasmInitializerEffect::ExternalConversion { conversion, value } => {
                self.wasm_external_conversion_effect(name, conversion, value)
            }
            crate::wasm::WasmInitializerEffect::Array {
                index,
                initialization,
            } => self.wasm_array_initializer_effect(
                module,
                name,
                index,
                initialization,
                effect_error,
            ),
            crate::wasm::WasmInitializerEffect::Struct {
                index,
                fields,
                descriptor,
            } => self.wasm_struct_initializer_effect(
                module,
                name,
                index,
                fields,
                descriptor,
                effect_error,
            ),
            crate::wasm::WasmInitializerEffect::Function(index) => self
                .wasm_function_reference(module.residual(), index, environment)
                .map(crate::WasmValue::FuncRef)
                .map_err(|error| crate::Diagnostic::unsupported(name, error.to_string())),
            crate::wasm::WasmInitializerEffect::Global(index) => {
                self.wasm_global_initializer_effect(environment, name, index)
            }
        }
    }

    /// The external value an initializer's conversion effect gives, converted from `value` at
    /// the conversion's input type to its output type.
    fn wasm_external_conversion_effect(
        &mut self,
        name: &str,
        conversion: crate::wasm::reference::ExternalConversion,
        value: crate::WasmValue,
    ) -> Result<crate::WasmValue, crate::Diagnostic> {
        let value = self.encode_wasm_value(value);
        self.decode_wasm_value(value, conversion.input_type())
            .map_err(|error| crate::Diagnostic::unsupported(name, error.to_string()))?;
        let value = self.wasm_external_conversion(conversion, value);
        self.decode_wasm_value(value, conversion.output_type(true))
            .map_err(|error| crate::Diagnostic::unsupported(name, error.to_string()))
    }

    /// The value of the global `index` an initializer reads, from the instance `environment`.
    fn wasm_global_initializer_effect(
        &mut self,
        environment: Value,
        name: &str,
        index: u32,
    ) -> Result<crate::WasmValue, crate::Diagnostic> {
        let binding = self
            .heap
            .environment_slot(environment, index as usize)
            .ok_or_else(|| {
                crate::Diagnostic::unsupported(name, "missing Wasm initializer global")
            })?;
        self.wasm_global_read(binding)
            .map_err(|error| crate::Diagnostic::unsupported(name, error.to_string()))
    }

    /// The array an initializer's `Array` effect allocates, of type `index`.
    fn wasm_array_initializer_effect(
        &mut self,
        module: &crate::WasmModule,
        name: &str,
        index: u32,
        initialization: crate::wasm::WasmArrayInitializer<'_>,
        effect_error: &mut Option<JsError>,
    ) -> Result<crate::WasmValue, crate::Diagnostic> {
        let result = (|| {
            let initialization = self.encode_wasm_array_initialization(initialization)?;
            self.wasm_array_new(&module.signatures.declarations, index, initialization)
                .map(crate::WasmValue::GcRef)
        })();
        result.map_err(|error| {
            let diagnostic = crate::Diagnostic::unsupported(name, error.to_string());
            *effect_error = Some(error);
            diagnostic
        })
    }

    /// The VM form of an array initializer's contents, its values encoded.
    fn encode_wasm_array_initialization(
        &mut self,
        initialization: crate::wasm::WasmArrayInitializer<'_>,
    ) -> Result<crate::vm::wasm_gc::ArrayInitialization, JsError> {
        Ok(match initialization {
            crate::wasm::WasmArrayInitializer::Default(count) => {
                crate::vm::wasm_gc::ArrayInitialization::Default(count)
            }
            crate::wasm::WasmArrayInitializer::Repeated { count, value } => {
                crate::vm::wasm_gc::ArrayInitialization::Repeated {
                    count,
                    value: self.encode_wasm_value(value),
                }
            }
            crate::wasm::WasmArrayInitializer::Fixed(fields) => {
                let mut values = Vec::new();
                values
                    .try_reserve_exact(fields.len())
                    .map_err(|_| JsError::wasm_trap_error(crate::WasmTrap::ArrayTooLarge))?;
                for value in fields {
                    values.push(self.encode_wasm_value(*value));
                }
                crate::vm::wasm_gc::ArrayInitialization::Fixed(values)
            }
        })
    }

    /// The struct an initializer's `Struct` effect allocates, of type `index`, its fields (when
    /// it has them) and its descriptor.
    fn wasm_struct_initializer_effect(
        &mut self,
        module: &crate::WasmModule,
        name: &str,
        index: u32,
        fields: Option<&[crate::WasmValue]>,
        descriptor: Option<crate::WasmValue>,
        effect_error: &mut Option<JsError>,
    ) -> Result<crate::WasmValue, crate::Diagnostic> {
        let fields = match fields {
            Some(fields) => {
                let mut values = Vec::new();
                values.try_reserve_exact(fields.len()).map_err(|_| {
                    crate::Diagnostic::unsupported(name, "Wasm struct allocation failed")
                })?;
                for value in fields {
                    values.push(self.encode_wasm_value(*value));
                }
                Some(values)
            }
            None => None,
        };
        let descriptor = descriptor.map(|value| self.encode_wasm_value(value));
        let field = |_: &Self, index: usize| {
            fields
                .as_ref()
                .map_or(Value::UNDEFINED, |fields| fields[index])
        };
        let values = fields
            .as_ref()
            .map(|fields| (fields.len(), &field as &dyn Fn(&Self, usize) -> Value));
        self.wasm_struct_new(&module.signatures.declarations, index, values, descriptor)
            .map(crate::WasmValue::GcRef)
            .map_err(|error| {
                let diagnostic = crate::Diagnostic::unsupported(name, error.to_string());
                *effect_error = Some(error);
                diagnostic
            })
    }

    pub(super) fn wasm_initializer_offset(
        &mut self,
        module: &crate::WasmModule,
        expression: &crate::WasmConstantExpression,
        environment: Value,
    ) -> Result<u64, JsError> {
        match self.evaluate_wasm_initializer(module, expression, environment)? {
            crate::WasmValue::I32(offset) => Ok(u64::from(offset as u32)),
            crate::WasmValue::I64(offset) => Ok(offset as u64),
            _ => Err(JsError::validation(
                "invalid Wasm segment offset type".into(),
            )),
        }
    }

    pub(in crate::vm::wasm) fn wasm_reference_initializer(
        &mut self,
        module: &crate::WasmModule,
        initializer: &crate::WasmReferenceInitializer,
        environment: Value,
    ) -> Result<Value, JsError> {
        match initializer {
            crate::WasmReferenceInitializer::Expression(expression) => {
                match self.evaluate_wasm_initializer(module, expression, environment)? {
                    crate::WasmValue::FuncRef(value)
                    | crate::WasmValue::ExternRef(value)
                    | crate::WasmValue::GcRef(value) => Ok(value),
                    _ => Err(JsError::validation(
                        "invalid Wasm reference initializer type".into(),
                    )),
                }
            }
            crate::WasmReferenceInitializer::Null => Ok(Value::NULL),
            crate::WasmReferenceInitializer::Function(function) => {
                self.wasm_function_reference(module.residual(), *function, environment)
            }
        }
    }
}
