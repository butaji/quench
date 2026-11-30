//! WebAssembly runtime: instantiation.

use super::*;

impl Vm {
    pub(crate) fn instantiate_wasm_module_with_imports(
        &mut self,
        module: &crate::WasmModule,
        imports: &[RootId],
    ) -> Result<crate::WasmInstance, JsError> {
        module.program.validate_unless_proven().map_err(JsError::validation)?;
        if imports.len() != module.imports().len() {
            return Err(JsError::wasm_link("Wasm import count mismatch"));
        }
        let tables = self.link_wasm_table_imports(module, imports)?;
        let memories = self.link_wasm_memory_imports(module, imports)?;
        let imported_globals = self.link_wasm_global_imports(module, imports)?;
        let functions = self.link_wasm_function_imports(module, imports)?;
        let tags = self.link_wasm_tag_imports(module, imports)?;
        let id = self.register_wasm_program(module)?;
        // A host-driven sequence of instantiations need not enter dispatch.
        // Collect only before constructing the new, not-yet-rooted bindings.
        if self.heap.should_collect() {
            self.collect_now(module.residual());
        }
        // The rooted environment precedes initializer evaluation so ref.func
        // captures this instance. Undefined slots are uninitialized bindings,
        // never guest globals; each declaration installs its real cell in order.
        // Each slot in the module's one layout (`WasmLayout`).
        let mut values = Vec::new();
        for binding in module.layout().bindings() {
            values.push(match binding {
                crate::WasmBinding::Global(index) => imported_globals[index].unwrap_or(Value::UNDEFINED),
                crate::WasmBinding::Memory(index) => match memories[index] {
                    Some(value) => value,
                    None => self.alloc_wasm_memory(module.memories[index].ty)?,
                },
                // All segments are available before initialization effects. A later
                // trap can leave functions reachable through an imported table.
                crate::WasmBinding::Data(index) => {
                    let segment = &module.data[index];
                    self.heap.alloc(Cell::ArrayBuffer {
                        object: Box::new(Self::empty_object(Value::NULL)),
                        bytes: segment.bytes.clone().into(),
                        shared: false,
                        detached: false,
                        max_byte_length: segment.bytes.len(),
                        resizable: false,
                        immutable: true,
                    })
                }
                crate::WasmBinding::Table(index) => match tables[index] {
                    Some(value) => value,
                    None => self.alloc_wasm_table(module.tables[index].ty, module.signatures.declarations.clone(), Value::NULL)?,
                },
                crate::WasmBinding::Element(_) => Value::UNDEFINED,
                crate::WasmBinding::Tag(index) => tags[index].unwrap_or_else(|| {
                    let object = Box::new(Self::empty_object(self.wasm_js.tag));
                    self.heap.alloc(Cell::WasmTag { object, declarations: module.signatures.declarations.clone(), ty: module.tags[index].ty })
                }),
                // The instance's record (`install_wasm_instance`) takes the slot before the imported
                // function slots, which end the resource layout; ref.func derives their base.
                crate::WasmBinding::Instance => Value::UNDEFINED,
            });
        }
        values.extend(functions);
        let environment = self.heap.alloc_environment(
            Value::NULL,
            0,
            values.into(),
            crate::heap::EnvironmentScopeRef::new(crate::heap::EnvironmentScope {
                program: Some(id.raw()),
                root_eval_scope: false,
                binding_site_pc: None,
                dynamic_bindings: crate::heap::EnvironmentBindings::Owned(vec![]),
                with_objects: Box::default(),
            }),
        ).0;
        let root = self.root(environment);
        let previous = self.replace_active_program(id);
        let missing = || JsError::validation("invalid Wasm instance environment".into());
        let initialized = self
            .install_wasm_instance(environment, id)
            .ok_or_else(missing)
            .and_then(|()| self.initialize_wasm_globals(module, environment))
            .and_then(|()| self.bind_wasm_instance(environment, id).ok_or_else(missing))
            .and_then(|()| self.initialize_wasm_references(module, environment))
            .and_then(|()| self.initialize_wasm_data(module, environment))
            .and_then(|()| match module.start {
                Some(index) => self
                    .execute_wasm_in_environment(
                        &module.function(index).expect("validated start entry"),
                        &[],
                        environment,
                    )
                    .map(|_| ()),
                None => Ok(()),
            });
        self.set_active_program(previous);
        if let Err(error) = initialized {
            self.release_root(root);
            return Err(error);
        }
        Ok(crate::WasmInstance {
            module: module.clone(),
            environment: root,
        })
    }

    /// Fills each table that has a reference initializer with its value, the tables' slots in
    /// `environment` starting at `table_base`.
    pub(super) fn fill_wasm_reference_tables(&mut self, module: &crate::WasmModule, environment: Value, table_base: usize) -> Result<(), JsError> {
        for (index, definition) in module.tables.iter().enumerate() {
            let crate::WasmTableInitializer::Reference(initializer) = &definition.initializer
            else {
                continue;
            };
            let initial = self.wasm_reference_initializer(module, initializer, environment)?;
            let table = self
                .heap
                .environment_slot(environment, table_base + index)
                .unwrap();
            let target = self.wasm_element_target(initial);
            let Some(Cell::WasmTable { elements, .. }) = self.heap.get_mut(table) else {
                unreachable!("allocated table")
            };
            elements.fill(0..elements.len(), initial, target);
        }
        Ok(())
    }

    pub(super) fn initialize_wasm_references(
        &mut self,
        module: &crate::WasmModule,
        environment: Value,
    ) -> Result<(), JsError> {
        let table_base = module.layout().slot(crate::WasmBinding::Table(0));
        let element_base = module.layout().slot(crate::WasmBinding::Element(0));
        self.fill_wasm_reference_tables(module, environment, table_base)?;
        self.allocate_wasm_element_segments(module, environment, element_base)?;
        for (index, segment) in module.elements.iter().enumerate() {
            if matches!(segment.mode, crate::WasmElementMode::Passive) {
                continue;
            }
            let slot = element_base + index;
            if let crate::WasmElementMode::Active { table, offset } = &segment.mode {
                let elements = self.heap.environment_slot(environment, slot).unwrap();
                let table = self
                    .heap
                    .environment_slot(environment, table_base + *table as usize)
                    .unwrap();
                let offset = self.wasm_initializer_offset(module, offset, environment)?;
                self.wasm_table_init(table, elements, offset, 0, segment.items.len() as u64)?;
            }
            *self.heap.environment_slot_mut(environment, slot).unwrap() = Value::UNDEFINED;
        }
        Ok(())
    }

    pub(super) fn initialize_wasm_data(
        &mut self,
        module: &crate::WasmModule,
        environment: Value,
    ) -> Result<(), JsError> {
        let data_base = module.layout().slot(crate::WasmBinding::Data(0));
        for (index, segment) in module.data.iter().enumerate() {
            let crate::WasmDataMode::Active { memory, offset } = &segment.mode else {
                continue;
            };
            let memory = self
                .heap
                .environment_slot(environment, module.layout().slot(crate::WasmBinding::Memory(*memory as usize)))
                .unwrap();
            let source = self
                .heap
                .environment_slot(environment, data_base + index)
                .unwrap();
            let offset = self.wasm_initializer_offset(module, offset, environment)?;
            self.wasm_copy_bytes(memory, Some(source), offset, 0, segment.bytes.len() as u64)?;
            *self
                .heap
                .environment_slot_mut(environment, data_base + index)
                .unwrap() = Value::UNDEFINED;
        }
        Ok(())
    }

    pub(super) fn initialize_wasm_globals(
        &mut self,
        module: &crate::WasmModule,
        environment: Value,
    ) -> Result<(), JsError> {
        for (index, global) in module.globals.iter().enumerate() {
            let crate::WasmGlobalInitializer::Expression(expression) = &global.initial else {
                continue;
            };
            let value = self.evaluate_wasm_initializer(module, expression, environment)?;
            let value = self.encode_wasm_value(value);
            let binding = self.alloc_wasm_global(
                value,
                expression.value_type(),
                module.signatures.declarations.clone(),
                global.mutable,
            );
            *self.heap.environment_slot_mut(environment, index).unwrap() = binding;
        }
        Ok(())
    }

    pub(crate) fn create_wasm_host_reference(&mut self) -> crate::RootId {
        let value = self
            .heap
            .alloc_object(Self::empty_object(Value::NULL));
        self.root(value)
    }

    pub(super) fn evaluate_wasm_initializer(
        &mut self,
        module: &crate::WasmModule,
        expression: &crate::WasmConstantExpression,
        environment: Value,
    ) -> Result<crate::WasmValue, JsError> {
        let name = "wasm-instance-initializer";
        let mut effect_error = None;
        let value = expression
            .evaluate(
                name,
                Some(&module.signatures.declarations),
                |dependency| match dependency {
                    crate::wasm::WasmInitializerEffect::ExternalConversion {
                        conversion,
                        value,
                    } => {
                        let value = self.encode_wasm_value(value);
                        self.decode_wasm_value(value, conversion.input_type())
                            .map_err(|error| {
                                crate::Diagnostic::unsupported(name, error.to_string())
                            })?;
                        let value = self.wasm_external_conversion(conversion, value);
                        self.decode_wasm_value(value, conversion.output_type(true))
                            .map_err(|error| {
                                crate::Diagnostic::unsupported(name, error.to_string())
                            })
                    }
                    crate::wasm::WasmInitializerEffect::Array {
                        index,
                        initialization,
                    } => {
                        let result = (|| {
                            let initialization = match initialization {
                                crate::wasm::WasmArrayInitializer::Default(count) => {
                                    super::super::wasm_gc::ArrayInitialization::Default(count)
                                }
                                crate::wasm::WasmArrayInitializer::Repeated { count, value } => {
                                    super::super::wasm_gc::ArrayInitialization::Repeated {
                                        count,
                                        value: self.encode_wasm_value(value),
                                    }
                                }
                                crate::wasm::WasmArrayInitializer::Fixed(fields) => {
                                    let mut values = Vec::new();
                                    values.try_reserve_exact(fields.len()).map_err(|_| {
                                        JsError::wasm_trap_error(crate::WasmTrap::ArrayTooLarge)
                                    })?;
                                    for value in fields {
                                        values.push(self.encode_wasm_value(*value));
                                    }
                                    super::super::wasm_gc::ArrayInitialization::Fixed(values)
                                }
                            };
                            self.wasm_array_new(
                                &module.signatures.declarations,
                                index,
                                initialization,
                            )
                            .map(crate::WasmValue::GcRef)
                        })();
                        result.map_err(|error| {
                            let diagnostic =
                                crate::Diagnostic::unsupported(name, error.to_string());
                            effect_error = Some(error);
                            diagnostic
                        })
                    }
                    crate::wasm::WasmInitializerEffect::Struct {
                        index,
                        fields,
                        descriptor,
                    } => {
                        let fields = match fields {
                            Some(fields) => {
                                let mut values = Vec::new();
                                values.try_reserve_exact(fields.len()).map_err(|_| {
                                    crate::Diagnostic::unsupported(
                                        name,
                                        "Wasm struct allocation failed",
                                    )
                                })?;
                                for value in fields {
                                    values.push(self.encode_wasm_value(*value));
                                }
                                Some(values)
                            }
                            None => None,
                        };
                        let descriptor = descriptor.map(|value| self.encode_wasm_value(value));
                        let field = |_: &Self, index: usize| fields.as_ref().map_or(Value::UNDEFINED, |fields| fields[index]);
                        let values = fields.as_ref().map(|fields| (fields.len(), &field as &dyn Fn(&Self, usize) -> Value));
                        self.wasm_struct_new(&module.signatures.declarations, index, values, descriptor)
                        .map(crate::WasmValue::GcRef)
                        .map_err(|error| {
                            let diagnostic =
                                crate::Diagnostic::unsupported(name, error.to_string());
                            effect_error = Some(error);
                            diagnostic
                        })
                    }
                    crate::wasm::WasmInitializerEffect::Function(index) => self
                        .wasm_function_reference(module.residual(), index, environment)
                        .map(crate::WasmValue::FuncRef)
                        .map_err(|error| crate::Diagnostic::unsupported(name, error.to_string())),
                    crate::wasm::WasmInitializerEffect::Global(index) => {
                        let binding = self
                            .heap
                            .environment_slot(environment, index as usize)
                            .ok_or_else(|| {
                                crate::Diagnostic::unsupported(
                                    name,
                                    "missing Wasm initializer global",
                                )
                            })?;
                        self.wasm_global_read(binding).map_err(|error| {
                            crate::Diagnostic::unsupported(name, error.to_string())
                        })
                    }
                },
            )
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

    pub(super) fn wasm_reference_initializer(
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

    pub(super) fn register_wasm_program(&mut self, module: &crate::WasmModule) -> Result<ProgramId, JsError> {
        let program = &module.program;
        if self.programs.len() == 0 {
            self.initialize_shared(program, super::super::builtins::RealmScope::Core)?;
        }
        let found = self.programs.find_shared(program);
        let fresh = found.is_none();
        let id = if let Some(id) = found {
            id
        } else {
            let id = self
                .programs
                .insert_shared(program.clone())
                .ok_or_else(|| JsError::validation("too many residual programs".into()))?;
            self.append_program_cache_layout(id, program);
            self.materialize_program_constants(id, program);
            id
        };
        if !self.programs.attach_wasm_signatures(id, &module.signatures) {
            return Err(JsError::validation(
                "invalid or conflicting Wasm signature authority".into(),
            ));
        }
        // A Wasm module lowers through the one image driver as any program does, planned from its declarations.
        if fresh { crate::vm::engine_types::AheadImages::record_wasm(self, id, program, &module.binding_types()); }
        Ok(id)
    }
}
