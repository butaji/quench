use super::*;

mod imports;

/// The decoded results of a Wasm call. One result is held inline (`SCALAR_RETURN_ARITY`),
/// so a scalar call returns without a heap allocation.
pub(super) type WasmResults = smallvec::SmallVec<[crate::WasmValue; crate::wasm::SCALAR_RETURN_ARITY]>;

impl Vm {
    pub(crate) fn wasm_value_matches_type(
        &self,
        value: crate::WasmValue,
        ty: crate::WasmType,
    ) -> bool {
        if !value.fits_type(ty) {
            return false;
        }
        match value {
            crate::WasmValue::FuncRef(value)
            | crate::WasmValue::ExternRef(value)
            | crate::WasmValue::GcRef(value) => self.wasm_reference_valid_in(value, ty, None),
            _ => true,
        }
    }

    pub(crate) fn execute_wasm_i32(
        &mut self,
        function: &crate::WasmI32Function,
        args: &[i32],
    ) -> Result<Option<i32>, JsError> {
        if function
            .signature()
            .params
            .iter()
            .any(|ty| *ty != crate::WasmType::I32)
            || function
                .signature()
                .results
                .iter()
                .any(|ty| *ty != crate::WasmType::I32)
        {
            return Err(JsError::validation(
                "function requires the typed Wasm boundary".into(),
            ));
        }
        let args: smallvec::SmallVec<[crate::WasmValue; super::wasm_js::WASM_INLINE_ARGUMENTS]> =
            args.iter().copied().map(crate::WasmValue::I32).collect();
        self.execute_wasm(function, &args).map(|result| {
            result.map(|value| {
                let crate::WasmValue::I32(value) = value else {
                    unreachable!("checked i32 signature")
                };
                value
            })
        })
    }

    pub(crate) fn execute_wasm(
        &mut self,
        function: &crate::WasmFunction,
        args: &[crate::WasmValue],
    ) -> Result<Option<crate::WasmValue>, JsError> {
        Self::require_single_wasm_result(function)?;
        let result = self.execute_wasm_unbound(function, args)?;
        function
            .signature()
            .results
            .first()
            .map(|ty| {
                self.decode_wasm_value_in(
                    result,
                    *ty,
                    Some(&function.module.signatures.declarations),
                )
            })
            .transpose()
    }

    pub(crate) fn execute_wasm_values(
        &mut self,
        function: &crate::WasmFunction,
        args: &[crate::WasmValue],
    ) -> Result<Vec<crate::WasmValue>, JsError> {
        let result = self.execute_wasm_unbound(function, args)?;
        self.decode_wasm_results(function, result)
    }

    fn execute_wasm_unbound(
        &mut self,
        function: &crate::WasmFunction,
        args: &[crate::WasmValue],
    ) -> Result<Value, JsError> {
        if !function.module.signatures.imports().is_empty()
            || !function.module.globals.is_empty()
            || !function.module.memories.is_empty()
            || !function.module.data.is_empty()
            || !function.module.tables.is_empty()
            || !function.module.elements.is_empty()
            || !function.module.tags.is_empty()
            || function.module.start.is_some()
        {
            return Err(JsError::validation(
                "Wasm state requires a rooted instance".into(),
            ));
        }
        // A stateless function still runs in an instance (its record is what compiled code enters).
        let instance = self.instantiate_wasm_module(&function.module)?;
        let result = match self.root_value(instance.environment) {
            Some(environment) => self.execute_wasm_in_environment(function, args, environment),
            None => Err(JsError::validation("invalid Wasm instance root".into())),
        };
        self.heap.release_root(instance.environment);
        result
    }

    pub(crate) fn instantiate_wasm(
        &mut self,
        function: &crate::WasmFunction,
    ) -> Result<crate::WasmInstance, JsError> {
        self.instantiate_wasm_module(&function.module)
    }

    #[quench_macros::test_visible]
    pub(crate) fn instantiate_wasm_module(
        &mut self,
        module: &crate::WasmModule,
    ) -> Result<crate::WasmInstance, JsError> {
        self.instantiate_wasm_module_with_imports(module, &[])
    }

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

    /// A new zeroed memory of type `ty`, which is also its `WebAssembly.Memory` object.
    pub(super) fn alloc_wasm_memory(
        &mut self,
        ty: wasmparser::MemoryType,
    ) -> Result<Value, JsError> {
        let length = crate::WasmMemory { ty, import: None }
            .byte_length()
            .ok_or_else(|| {
                JsError::validation("Wasm memory allocation exceeds host address space".into())
            })?;
        // An unshared memory32 lives in a guarded reservation in both
        // modes: its pages commit as they are first touched, and growth
        // never copies. Compiled code relies on the guard in place of
        // bounds checks, which covers exactly the bytes past the memory's
        // length only when every length is a whole number of host pages.
        let guarded = (!ty.memory64
            && (ty.page_size() as usize).is_multiple_of(crate::wasm::memory::HOST_PAGE))
        .then(|| crate::wasm::memory::LinearBytes::reserved(length))
        .flatten();
        let bytes = match guarded {
            Some(bytes) => bytes,
            None => {
                let bytes = super::array_buffer::zeroed_byte_vec(length)
                    .ok_or_else(|| JsError::validation("Wasm memory allocation failed".into()))?;
                crate::wasm::memory::LinearBytes::heap(bytes)
            }
        };
        Ok(self.heap.alloc(Cell::WasmMemory {
            header: Box::new(crate::heap::WasmMemoryHeader {
                object: Self::empty_object(self.wasm_js.memory),
                ty,
            }),
            bytes: std::rc::Rc::new(crate::wasm::memory::MemoryStorage::new(bytes, ty.shared)),
            buffer: Value::UNDEFINED,
        }))
    }

    /// A new table of type `ty` with every element `initial`, which is also its
    /// `WebAssembly.Table` object.
    pub(super) fn alloc_wasm_table(
        &mut self,
        ty: wasmparser::TableType,
        declarations: crate::WasmTypes,
        initial: Value,
    ) -> Result<Value, JsError> {
        let length = usize::try_from(ty.initial).map_err(|_| {
            JsError::validation("Wasm table size exceeds host address space".into())
        })?;
        let target = self.wasm_element_target(initial);
        let elements =
            crate::heap::WasmTableElements::filled(length, ty.maximum, initial, target)
                .ok_or_else(|| JsError::validation("Wasm table allocation failed".into()))?;
        Ok(self.heap.alloc(Cell::WasmTable {
            object: Box::new(Self::empty_object(self.wasm_js.table)),
            table64: ty.table64,
            elements: Box::new(elements),
            element_type: ty.element_type,
            declarations,
        }))
    }

    /// A new global holding the encoded `value`, which is also its `WebAssembly.Global`
    /// object.
    pub(super) fn alloc_wasm_global(
        &mut self,
        value: Value,
        ty: crate::WasmType,
        declarations: crate::WasmTypes,
        mutable: bool,
    ) -> Value {
        let bits = self.wasm_global_bits(ty, value);
        self.heap.alloc(Cell::WasmGlobal {
            header: Box::new(crate::heap::WasmGlobalHeader {
                object: Self::empty_object(self.wasm_js.global),
                declarations,
            }),
            bits,
            ty,
            mutable,
        })
    }

    /// Fills each table that has a reference initializer with its value, the tables' slots in
    /// `environment` starting at `table_base`.
    fn fill_wasm_reference_tables(&mut self, module: &crate::WasmModule, environment: Value, table_base: usize) -> Result<(), JsError> {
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

    /// Materializes each element segment's references into an elements cell, the segments' slots in
    /// `environment` starting at `element_base`.
    fn allocate_wasm_element_segments(&mut self, module: &crate::WasmModule, environment: Value, element_base: usize) -> Result<(), JsError> {
        for (index, segment) in module.elements.iter().enumerate() {
            let mut values = Vec::new();
            values
                .try_reserve_exact(segment.items.len())
                .map_err(|_| JsError::validation("Wasm element allocation failed".into()))?;
            for value in segment.items.iter() {
                values.push(self.wasm_reference_initializer(module, &value, environment)?);
            }
            // Materializing references can allocate. The instance root owns each
            // completed segment until it is installed in a table or kept passive.
            let elements = self.heap.alloc(Cell::WasmElements(values));
            *self
                .heap
                .environment_slot_mut(environment, element_base + index)
                .unwrap() = elements;
        }
        Ok(())
    }

    fn initialize_wasm_references(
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

    fn initialize_wasm_data(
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

    fn initialize_wasm_globals(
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

    pub(crate) fn wasm_external_conversion(
        &mut self,
        conversion: crate::wasm::reference::ExternalConversion,
        value: Value,
    ) -> Value {
        use crate::wasm::reference::ExternalConversion;
        if value.is_null() {
            return value;
        }
        match conversion {
            ExternalConversion::Internalize => {
                if self.heap.wasm_gc(value).is_some() {
                    return value;
                }
                // JS host numbers in the signed i31 range have the canonical immediate representation.
                if let Some(int) = value.as_number().and_then(crate::value::exact_int32)
                    && (crate::wasm::i31::SIGNED_MIN..=crate::wasm::i31::SIGNED_MAX).contains(&int)
                    {
                        return Value::integer(int & crate::wasm::i31::I31_MASK);
                    }
                self.heap.alloc(Cell::WasmExtern(value))
            }
            ExternalConversion::Externalize => self.wasm_external_value(value),
        }
    }

    pub(crate) fn wasm_external_value(&self, value: Value) -> Value {
        if let Some(Cell::WasmExtern(payload)) = self.heap.get(value) {
            return *payload;
        }
        if let Some(bits) = crate::wasm::i31::bits(value) {
            return Value::integer(crate::wasm::i31::signed(bits));
        }
        value
    }

    fn evaluate_wasm_initializer(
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
                                    super::wasm_gc::ArrayInitialization::Default(count)
                                }
                                crate::wasm::WasmArrayInitializer::Repeated { count, value } => {
                                    super::wasm_gc::ArrayInitialization::Repeated {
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
                                    super::wasm_gc::ArrayInitialization::Fixed(values)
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

    fn wasm_initializer_offset(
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

    fn wasm_reference_initializer(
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

    #[quench_macros::test_visible]
    pub(crate) fn invoke_wasm(
        &mut self,
        instance: &crate::WasmInstance,
        index: u32,
        args: &[crate::WasmValue],
    ) -> Result<Option<crate::WasmValue>, JsError> {
        let function = instance
            .module
            .function(index)
            .ok_or_else(|| JsError::validation("Wasm function index out of bounds".into()))?;
        Self::require_single_wasm_result(&function)?;
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::validation("invalid Wasm instance root".into()))?;
        let result = self.execute_wasm_in_environment(&function, args, environment)?;
        function
            .signature()
            .results
            .first()
            .map(|ty| {
                self.decode_wasm_value_in(
                    result,
                    *ty,
                    Some(&function.module.signatures.declarations),
                )
            })
            .transpose()
    }

    pub(crate) fn invoke_wasm_values(
        &mut self,
        instance: &crate::WasmInstance,
        index: u32,
        args: &[crate::WasmValue],
    ) -> Result<Vec<crate::WasmValue>, JsError> {
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::validation("invalid Wasm instance root".into()))?;
        let function = instance
            .module
            .function(index)
            .ok_or_else(|| JsError::validation("Wasm function index out of bounds".into()))?;
        let result = self.execute_wasm_in_environment(&function, args, environment)?;
        self.decode_wasm_results(&function, result)
    }

    pub(crate) fn wasm_function(
        &mut self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm instance root"))?;
        let id = self.register_wasm_program(&instance.module)?;
        let previous = self.replace_active_program(id);
        let result = self.wasm_function_reference(instance.module.residual(), index, environment);
        self.set_active_program(previous);
        result
    }

    pub(crate) fn wasm_memory(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        instance
            .module
            .memories
            .get(index as usize)
            .ok_or_else(|| JsError::wasm_link("unknown Wasm memory export"))?;
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm instance root"))?;
        self.heap
            .environment_slot(environment, instance.module.layout().slot(crate::WasmBinding::Memory(index as usize)))
            .ok_or_else(|| JsError::wasm_link("invalid Wasm memory export binding"))
    }

    pub(crate) fn wasm_tag(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        if index as usize >= instance.module.tags.len() {
            return Err(JsError::validation("Wasm tag index out of bounds".into()));
        }
        let module = &instance.module;
        let base = module.globals.len()
            + module.memories.len()
            + module.data.len()
            + module.tables.len()
            + module.elements.len();
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::validation("released Wasm instance".into()))?;
        self.heap
            .environment_slot(environment, base + index as usize)
            .filter(|value| matches!(self.heap.get(*value), Some(Cell::WasmTag { .. })))
            .ok_or_else(|| JsError::validation("invalid Wasm tag binding".into()))
    }

    pub(crate) fn wasm_table(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        instance
            .module
            .tables
            .get(index as usize)
            .ok_or_else(|| JsError::wasm_link("unknown Wasm table export"))?;
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm instance root"))?;
        let slot = instance.module.globals.len()
            + instance.module.memories.len()
            + instance.module.data.len()
            + index as usize;
        self.heap
            .environment_slot(environment, slot)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm table export binding"))
    }

    #[quench_macros::test_visible]
    pub(crate) fn wasm_global(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<crate::WasmValue, JsError> {
        self.wasm_global_read(self.wasm_global_binding(instance, index)?)
    }

    pub(crate) fn wasm_global_binding(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        instance
            .module
            .globals
            .get(index as usize)
            .ok_or_else(|| JsError::wasm_link("Wasm global index out of bounds"))?;
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm instance root"))?;
        self.heap
            .environment_slot(environment, index as usize)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm global binding"))
    }

    pub fn wasm_memory_bytes(
        &self,
        memory: Value,
    ) -> Result<crate::wasm::memory::MemoryRead<'_>, JsError> {
        match self.heap.get(memory) {
            Some(Cell::WasmMemory { bytes, .. }) => {
                Ok(crate::wasm::memory::MemoryRead::Memory(bytes.lock()))
            }
            Some(Cell::ArrayBuffer {
                bytes,
                detached: false,
                ..
            }) => Ok(crate::wasm::memory::MemoryRead::Buffer(bytes.read())),
            _ => Err(JsError::validation("invalid Wasm memory binding".into())),
        }
    }

    pub(super) fn wasm_memory_type(
        &self,
        memory: Value,
    ) -> Result<wasmparser::MemoryType, JsError> {
        match self.heap.get(memory) {
            Some(Cell::WasmMemory { header, .. }) => Ok(header.ty),
            _ => Err(JsError::validation("invalid Wasm memory binding".into())),
        }
    }

    /// Runs a staged read rule over the bytes of the linear memory `memory`, on the
    /// interpreter's `ConcreteBytes` stage.
    pub(super) fn wasm_memory_read<R>(
        &self,
        memory: Value,
        rule: impl FnOnce(&mut crate::staged::wasm_machine::ConcreteBytes<'_>) -> R,
    ) -> Result<R, JsError> {
        let Some(Cell::WasmMemory { bytes, .. }) = self.heap.get(memory) else {
            return Err(JsError::validation("invalid Wasm memory binding".into()));
        };
        let guard = bytes.lock();
        Ok(rule(&mut crate::staged::wasm_machine::ConcreteBytes { memory: &guard }))
    }

    /// The log2 of the page size of the Wasm memory `memory`, which `memory.size` counts in;
    /// `None` for a value that is no Wasm memory.
    pub fn wasm_memory_page_bits(&self, memory: Value) -> Option<u32> {
        self.wasm_memory_type(memory).ok().map(|ty| ty.page_size_log2())
    }

    #[inline] pub fn wasm_memory_index_type(&self, memory: Value) -> Result<crate::WasmType, JsError> {
        let Some(Cell::WasmMemory { header, .. }) = self.heap.get(memory) else {
            return Err(JsError::validation("invalid Wasm memory binding".into()));
        };
        crate::WasmType::from_wasm(header.ty.index_type()).ok_or_else(|| JsError::validation("invalid Wasm memory index type".into()))
    }

    pub fn wasm_memory_index(&self, memory: Value, value: Value) -> Result<u64, JsError> {
        self.wasm_index_operand(value, self.wasm_memory_index_type(memory)?)
    }

    pub(super) fn encode_wasm_index_size(
        &mut self,
        ty: crate::WasmType,
        size: Option<u64>,
    ) -> Value {
        let value = match ty {
            crate::WasmType::I32 => crate::WasmValue::I32(
                size.map(|v| v as u32 as i32)
                    .unwrap_or(crate::wasm::INDEX_GROW_FAILURE as i32),
            ),
            crate::WasmType::I64 => crate::WasmValue::I64(
                size.map(|v| v as i64)
                    .unwrap_or(crate::wasm::INDEX_GROW_FAILURE),
            ),
            _ => unreachable!("memory/table index type"),
        };
        self.encode_wasm_value(value)
    }

    pub(super) fn wasm_memory_mut(
        &self,
        memory: Value,
    ) -> Result<crate::wasm::memory::MemoryGuard<'_>, JsError> {
        match self.heap.get(memory) {
            Some(Cell::WasmMemory { bytes, .. }) => Ok(bytes.lock()),
            _ => Err(JsError::validation(
                "invalid mutable Wasm memory binding".into(),
            )),
        }
    }

    /// Take a Wasm conditional jump. Backward edges are collection safepoints,
    /// like the unconditional `Jump` that closes every loop iteration.
    #[inline(always)]
    pub(super) fn wasm_jump(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: crate::bytecode::WideInstruction,
        pc: &mut usize,
        taken: bool,
    ) {
        if taken {
            let target = i.jump_target() as usize;
            let backward = target < *pc;
            *pc = target;
            if backward {
                self.frames[f].pc = target;
                self.maybe_collect(p);
            }
        }
    }

    /// Memory32 effective address of a direct access: the i32 operand plus
    /// the static offset, computed without overflow in the 64-bit domain.
    #[inline(always)]
    fn wasm_direct_address(
        &self,
        f: usize,
        i: crate::bytecode::WideInstruction,
    ) -> Result<u64, JsError> {
        let address = Self::wasm_u32_operand(self.read(f, i.register_c()))?;
        Ok(u64::from(address) + u64::from(i.imm()))
    }

    /// A scalar load of `access` (its width, its type and its sign) at the address of the
    /// instruction: the memory in `b`, the 32-bit address in `c`, the static offset in `imm`.
    /// Out of bounds traps before any value is written.
    #[inline(always)]
    pub(super) fn wasm_direct_load(
        &mut self,
        f: usize,
        i: crate::bytecode::WideInstruction,
        access: crate::staged::wasm_memory::Access,
    ) -> Result<(), JsError> {
        let address = self.wasm_direct_address(f, i)?;
        let memory = self.read(f, i.register_b());
        let value = access
            .read(&self.wasm_memory_bytes(memory)?, address)
            .map_err(JsError::wasm_trap_error)?;
        let value = self.encode_wasm_value(value);
        self.write(f, i.result_register(), value);
        Ok(())
    }

    /// A scalar store of `access` of the value in `a` at the address of the instruction. The
    /// value decodes to the access's type; out of bounds traps before any byte changes.
    #[inline(always)]
    pub(super) fn wasm_direct_store(
        &mut self,
        f: usize,
        i: crate::bytecode::WideInstruction,
        access: crate::staged::wasm_memory::Access,
    ) -> Result<(), JsError> {
        let address = self.wasm_direct_address(f, i)?;
        let memory = self.read(f, i.register_b());
        let value = self.decode_wasm_value(self.read(f, i.register_a()), access.ty)?;
        access
            .write(&mut self.wasm_memory_mut(memory)?, address, value)
            .map_err(JsError::wasm_trap_error)
    }

    pub(super) fn wasm_u32_operand(value: Value) -> Result<u32, JsError> {
        value
            .as_int()
            .map(|value| value as u32)
            .ok_or_else(|| JsError::validation("invalid Wasm i32 operand".into()))
    }

    /// Copy memory or immutable data bytes; None is the dropped segment state.
    /// Check both ranges before mutation, including zero-length boundary cases.
    pub fn wasm_copy_bytes(
        &mut self,
        destination: Value,
        source: Option<Value>,
        output: u64,
        input: u64,
        length: u64,
    ) -> Result<(), JsError> {
        if let Some(source) = source
            && let (Some(Cell::WasmMemory { bytes: destination_bytes, .. }), Some(Cell::WasmMemory { bytes: source_bytes, .. })) =
                (self.heap.get(destination), self.heap.get(source))
        {
            let mut stage = crate::staged::wasm_machine::ConcretePair {
                destination: destination_bytes,
                source: source_bytes,
            };
            return crate::staged::wasm_memory::copy_across(&mut stage, output, input, length)
                .map_err(JsError::wasm_trap_error);
        }
        let length = usize::try_from(length)
            .map_err(|_| JsError::wasm_trap_error(crate::WasmTrap::OutOfBoundsMemory))?;
        let available = source
            .map(|source| self.wasm_memory_bytes(source).map(|bytes| bytes.len()))
            .transpose()?
            .unwrap_or(0);
        let input = crate::wasm::memory::checked_range(input, length, available)
            .map_err(JsError::wasm_trap_error)?;
        let output = crate::wasm::memory::checked_range(
            output,
            length,
            self.wasm_memory_bytes(destination)?.len(),
        )
        .map_err(JsError::wasm_trap_error)?;
        if output.is_empty() {
            return Ok(());
        }
        let source = source.expect("nonempty source range");
        let Some(Cell::WasmMemory {
            bytes: destination, ..
        }) = self.heap.get(destination)
        else {
            unreachable!("validated destination binding")
        };
        match self.heap.get(source) {
            Some(Cell::ArrayBuffer { bytes: source, .. }) => {
                if source.is_wasm_view_of(destination) {
                    destination.lock().copy_within(input, output.start);
                } else if let (crate::wasm::memory::MemoryStorage::Shared(destination), Some(source)) = (&**destination, source.shared_backing()) {
                    destination.0.copy_from(&source, input, output);
                } else {
                    destination.lock()[output].copy_from_slice(&source.read()[input]);
                }
            }
            _ => unreachable!("validated source binding"),
        }
        Ok(())
    }

    pub fn wasm_memory_grow(
        &mut self,
        memory: Value,
        delta: u64,
    ) -> Result<Option<u64>, JsError> {
        let _order = crate::shared_backing::memory_order();
        let ty = self.wasm_memory_type(memory)?;
        let (page_size, max_byte_length) = (ty.page_size() as usize, crate::wasm::memory::maximum_bytes(&ty));
        let mut bytes = self.wasm_memory_mut(memory)?;
        let before = bytes.capacity();
        let Some(old_pages) = bytes.grow_pages(delta, page_size, max_byte_length) else {
            return Ok(None);
        };
        let after = bytes.capacity();
        drop(bytes);
        self.heap.adjust_external_bytes(before, after);
        self.refresh_wasm_memory_buffer(memory);
        Ok(Some(old_pages))
    }

    /// The buffer viewing the memory's bytes, created on first request. Shared
    /// buffers preserve their accessible prefix when another agent grows the memory.
    pub(super) fn wasm_memory_buffer(&mut self, memory: Value) -> Option<Value> {
        let Some(Cell::WasmMemory { bytes, buffer, .. }) = self.heap.get(memory) else {
            return None;
        };
        let shared = matches!(&**bytes, crate::wasm::memory::MemoryStorage::Shared(_));
        if !buffer.is_undefined() && (!shared || matches!(self.heap.get(*buffer),
            Some(Cell::ArrayBuffer { bytes: view, .. }) if view.len() == bytes.len())) {
            return Some(*buffer);
        }
        let view = crate::heap::BufferBytes::wasm_view(bytes)?;
        let byte_length = view.len();
        let buffer = self.heap.alloc(Cell::ArrayBuffer {
            object: Box::new(Self::empty_object(if shared { self.shared_array_buffer_proto } else { self.array_buffer_proto })),
            bytes: view,
            shared,
            detached: false,
            max_byte_length: byte_length,
            resizable: false,
            immutable: false,
        });
        if let Some(Cell::WasmMemory {
            buffer: current, ..
        }) = self.heap.get_mut(memory)
        {
            *current = buffer;
        }
        Some(buffer)
    }

    /// After growth: detaches the buffer viewing the old bytes, so the next request makes
    /// a buffer of the new length.
    fn refresh_wasm_memory_buffer(&mut self, memory: Value) {
        let Some(Cell::WasmMemory { buffer, .. }) = self.heap.get_mut(memory) else {
            return;
        };
        let previous = std::mem::replace(buffer, Value::UNDEFINED);
        if matches!(self.heap.get(previous), Some(Cell::ArrayBuffer { shared: false, .. })) {
            self.detach_array_buffer(previous);
        }
    }

    fn register_wasm_program(&mut self, module: &crate::WasmModule) -> Result<ProgramId, JsError> {
        let program = &module.program;
        if self.programs.len() == 0 {
            self.initialize_shared(program, super::builtins::RealmScope::Core)?;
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

    fn require_single_wasm_result(function: &crate::WasmFunction) -> Result<(), JsError> {
        if function.signature().results.len() > crate::wasm::SCALAR_RETURN_ARITY {
            return Err(JsError::validation(
                "function requires the multi-result Wasm boundary".into(),
            ));
        }
        Ok(())
    }

    fn execute_wasm_in_environment(
        &mut self,
        function: &crate::WasmFunction,
        args: &[crate::WasmValue],
        environment: Value,
    ) -> Result<Value, JsError> {
        let program = &function.module.program;
        program.validate_unless_proven().map_err(JsError::validation)?;
        if args.len() != function.signature().params.len() {
            return Err(JsError::validation("Wasm argument count mismatch".into()));
        }
        if args
            .iter()
            .zip(&function.signature().params)
            .any(|(value, ty)| !value.fits_type(*ty))
        {
            return Err(JsError::validation("Wasm argument type mismatch".into()));
        }
        for (&value, &ty) in args.iter().zip(&function.signature().params) {
            if let crate::WasmValue::FuncRef(reference)
            | crate::WasmValue::ExternRef(reference)
            | crate::WasmValue::GcRef(reference) = value
            {
                self.decode_wasm_value_in(
                    reference,
                    ty,
                    Some(&function.module.signatures.declarations),
                )?;
            }
        }
        let id = self.register_wasm_program(&function.module)?;
        let defined = function.module.signatures.defined_index(function.entry);
        let imported = if defined.is_none() {
            let previous = self.replace_active_program(id);
            let result = self.wasm_function_reference(program, function.entry, environment);
            self.set_active_program(previous);
            Some(result?)
        } else {
            None
        };
        let args: smallvec::SmallVec<[Value; super::wasm_js::WASM_INLINE_ARGUMENTS]> = args
            .iter()
            .copied()
            .map(|value| self.encode_wasm_value(value))
            .collect();
        let previous = self.replace_active_program(id);
        let compiled = defined.and_then(|index| self.run_compiled(id, environment, index, &args));
        let result = match (defined, imported) {
            _ if compiled.is_some() => compiled.expect("checked"),
            (Some(index), _) => self.call_user(
                program,
                index,
                environment,
                Value::UNDEFINED,
                &args,
                CallContext::Internal,
            ),
            (_, Some(callee)) => self.call_value(program, callee, Value::UNDEFINED, &args),
            _ => unreachable!("validated Wasm function target"),
        };
        self.set_active_program(previous);
        #[cfg(feature = "profile-aggregate")]
        if !self.profile.report_dispatch_census_if_enabled(id.raw())
            && let Some(code) = self.programs.get(id)
        {
            self.profile.report(&self.heap, id.raw(), &code);
        }
        result
    }

    fn decode_wasm_results(
        &self,
        function: &crate::WasmFunction,
        result: Value,
    ) -> Result<Vec<crate::WasmValue>, JsError> {
        self.decode_wasm_result_types(
            &function.signature().results,
            result,
            Some(&function.module.signatures.declarations),
        )
        .map(WasmResults::into_vec)
    }

    /// The decoded results of a call, a single one held inline (`SCALAR_RETURN_ARITY`).
    pub(super) fn decode_wasm_result_types(
        &self,
        types: &[crate::WasmType],
        result: Value,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<WasmResults, JsError> {
        match types {
            [] => Ok(WasmResults::new()),
            [ty] => self
                .decode_wasm_value_in(result, *ty, declarations)
                .map(|value| smallvec::smallvec![value]),
            types => {
                let Some(elements) = self.heap.array_elements(result) else {
                    return Err(JsError::validation("invalid Wasm result bundle".into()));
                };
                if elements.len() != types.len() {
                    return Err(JsError::validation("Wasm result count mismatch".into()));
                }
                elements
                    .iter()
                    .zip(types)
                    .map(|(value, ty)| self.decode_wasm_value_in(value, *ty, declarations))
                    .collect()
            }
        }
    }

    #[inline] pub fn wasm_i64_operand(&self, value: Value) -> Result<i64, JsError> {
        if let Some(bits) = value.bits64() { return Ok(bits as i64); }
        let crate::WasmValue::I64(value) = self.decode_wasm_value_slow(value, crate::WasmType::I64, None)? else { unreachable!("decoded i64 operand") };
        Ok(value)
    }

    pub(super) fn wasm_f32_operand(&self, value: Value) -> Result<f32, JsError> {
        let crate::WasmValue::F32(bits) = self.decode_wasm_value(value, crate::WasmType::F32)?
        else {
            unreachable!("decoded f32 operand")
        };
        Ok(f32::from_bits(bits))
    }

    pub(super) fn wasm_f64_operand(&self, value: Value) -> Result<f64, JsError> {
        let crate::WasmValue::F64(bits) = self.decode_wasm_value(value, crate::WasmType::F64)?
        else {
            unreachable!("decoded f64 operand")
        };
        Ok(f64::from_bits(bits))
    }

    /// The register value of a raw i64 operation's result: an i64 as its word, which a raw
    /// register holds; anything else (an i32 flag) as `encode_wasm_value`.
    pub(super) fn encode_raw_wasm_value(&mut self, value: crate::WasmValue) -> Value {
        match value {
            crate::WasmValue::I64(word) => Value::from_bits(word as u64),
            crate::WasmValue::F64(bits) => Value::from_bits(bits),
            value => self.encode_wasm_value(value),
        }
    }

    pub fn encode_wasm_value(&mut self, value: crate::WasmValue) -> Value {
        if let crate::WasmValue::FuncRef(value)
        | crate::WasmValue::ExternRef(value)
        | crate::WasmValue::GcRef(value) = value
        {
            return value;
        }
        match value.bits().expect("numeric Wasm slot") {
            crate::wasm::ScalarBits::Bits32(bits) => Value::integer(bits as i32),
            crate::wasm::ScalarBits::Bits64(bits) => self.encode_bits64(bits),
            crate::wasm::ScalarBits::Bits128(bits) => self.heap.alloc_v128(bits),
        }
    }

    /// A 64-bit Wasm payload as a slot value: in place unless it falls in
    /// the tag space (`Value::from_bits64`).
    #[inline(always)]
    pub fn encode_bits64(&mut self, bits: u64) -> Value {
        Value::from_bits64(bits).unwrap_or_else(|| self.heap.alloc(Cell::WasmBits64(bits)))
    }

    /// The 64-bit Wasm payload of a slot value typed i64 or f64.
    #[inline(always)]
    pub fn decode_bits64(&self, value: Value) -> Option<u64> {
        value.bits64().or_else(|| match self.heap.get(value) {
            Some(Cell::WasmBits64(bits)) => Some(*bits),
            _ => None,
        })
    }

    pub fn decode_wasm_value(
        &self,
        value: Value,
        ty: crate::WasmType,
    ) -> Result<crate::WasmValue, JsError> {
        self.decode_wasm_value_in(value, ty, None)
    }

    pub(super) fn wasm_reference_valid_in(
        &self,
        value: Value,
        ty: crate::WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> bool {
        match ty {
            crate::WasmType::Reference {
                kind: crate::WasmReferenceKind::DeclaredGc { .. },
                nullable,
            } => {
                let Some(target_owner) = declarations else {
                    return false;
                };
                if value.is_null() {
                    return nullable;
                }
                let Some(record) = self.heap.wasm_gc(value) else {
                    return false;
                };
                record.declarations().reference_subtype(
                    wasmparser::RefType::new(
                        false,
                        wasmparser::HeapType::Exact(wasmparser::UnpackedIndex::Module(record.ty())),
                    )
                    .unwrap(),
                    target_owner,
                    ty.reference_type().unwrap(),
                )
            }
            crate::WasmType::Reference {
                kind: crate::WasmReferenceKind::DeclaredFunction { index, exact },
                nullable,
            } => {
                let Some(declarations) = declarations else {
                    return false;
                };
                if value.is_null() {
                    return nullable;
                }
                match self.heap.function(value) {
                    Some(FunctionRecord {
                        kind: FunctionKind::User(program, function),
                        ..
                    }) => self.programs.wasm_signatures(*program).is_some_and(|pool| {
                        pool.defined_type_index(*function).is_some_and(|actual| {
                            pool.matches_declaration(actual, declarations, index, exact)
                        })
                    }),
                    Some(FunctionRecord {
                        kind: FunctionKind::Native(Native::WasmHost),
                        ..
                    }) => self
                        .wasm_callable_signature(value)
                        .is_some_and(|signature| {
                            declarations.matches_implicit_function(index as usize, signature)
                        }),
                    _ => false,
                }
            }
            _ => ty
                .reference_type()
                .is_some_and(|ty| self.wasm_reference_valid(value, ty)),
        }
    }

    pub fn decode_wasm_value_in(
        &self,
        value: Value,
        ty: crate::WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<crate::WasmValue, JsError> {
        // The commonest operands, 32-bit addresses and the 64-bit effective addresses computed
        // from them, held in place: the scalar decode below reaches the same values after the
        // reference and vector checks (an integer value is tagged, an in-place payload is not).
        match ty {
            crate::WasmType::I32 if let Some(bits) = value.as_int() => {
                return Ok(crate::WasmValue::I32(bits));
            }
            crate::WasmType::I64 if let Some(bits) = value.bits64() => {
                return Ok(crate::WasmValue::I64(bits as i64));
            }
            _ => {}
        }
        self.decode_wasm_value_slow(value, ty, declarations)
    }

    /// `decode_wasm_value_in` without its fast paths, for a caller that has tested them.
    pub(super) fn decode_wasm_value_slow(
        &self,
        value: Value,
        ty: crate::WasmType,
        declarations: Option<&crate::WasmTypes>,
    ) -> Result<crate::WasmValue, JsError> {
        if let crate::WasmType::Reference { kind, .. } = ty {
            if ty.requires_declarations() && declarations.is_none() {
                return Err(JsError::validation(
                    "Wasm reference requires a declaration owner".into(),
                ));
            }
            if !self.wasm_reference_valid_in(value, ty, declarations) {
                let message = match kind {
                    crate::WasmReferenceKind::DeclaredGc { .. } => {
                        "unsupported Wasm GC reference representation"
                    }
                    crate::WasmReferenceKind::DeclaredFunction { .. } => {
                        "Wasm function reference type mismatch"
                    }
                    _ => "invalid Wasm reference representation",
                };
                return Err(JsError::validation(message.into()));
            }
            return Ok(match kind {
                crate::WasmReferenceKind::Function
                | crate::WasmReferenceKind::BottomFunction
                | crate::WasmReferenceKind::DeclaredFunction { .. } => {
                    crate::WasmValue::FuncRef(value)
                }
                crate::WasmReferenceKind::External | crate::WasmReferenceKind::BottomExternal => {
                    crate::WasmValue::ExternRef(value)
                }
                crate::WasmReferenceKind::Internal(_)
                | crate::WasmReferenceKind::DeclaredGc { .. } => crate::WasmValue::GcRef(value),
            });
        }
        // A vector lives only in its cell, which the scalar probes below would miss first.
        if ty == crate::WasmType::V128 {
            return match self.heap.v128(value) {
                Some(bits) => Ok(crate::WasmValue::V128(u128::from_le_bytes(bits))),
                _ => Err(JsError::validation("invalid Wasm scalar representation".into())),
            };
        }
        let bits = if let Some(bits) = value.as_int() {
            Some(crate::wasm::ScalarBits::Bits32(bits as u32))
        } else if let Some(bits) = self.decode_bits64(value) {
            Some(crate::wasm::ScalarBits::Bits64(bits))
        } else { self.heap.v128(value).map(crate::wasm::ScalarBits::Bits128) };
        bits.and_then(|bits| ty.decode(bits))
            .ok_or_else(|| JsError::validation("invalid Wasm scalar representation".into()))
    }
}

#[cfg(test)]
mod tests;
