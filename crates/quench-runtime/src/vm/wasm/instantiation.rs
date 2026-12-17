//! WebAssembly runtime: instantiation.

use super::*;
use crate::heap::BufferState;

mod initializers;

/// The imports a module links to, by kind: each slot holds the imported cell, or `None` where the
/// module declares its own.
struct WasmLinkedImports {
    globals: Vec<Option<Value>>,
    memories: Vec<Option<Value>>,
    tables: Vec<Option<Value>>,
    tags: Vec<Option<Value>>,
    functions: Vec<Value>,
}

impl Vm {
    #[quench_macros::test_visible]
    pub(crate) fn instantiate_wasm_module_with_imports(
        &mut self,
        module: &crate::WasmModule,
        imports: &[RootId],
    ) -> Result<crate::WasmInstance, JsError> {
        let linked = self.link_wasm_imports(module, imports)?;
        let id = self.register_wasm_program(module)?;
        self.instantiate_linked(module, linked, id)
    }

    fn instantiate_linked(
        &mut self,
        module: &crate::WasmModule,
        linked: WasmLinkedImports,
        id: ProgramId,
    ) -> Result<crate::WasmInstance, JsError> {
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
            values.push(self.wasm_binding_value(module, binding, &linked)?);
        }
        values.extend(linked.functions);
        let environment = self.alloc_wasm_instance_environment(id, values);
        let root = self.root(environment);
        let initialized = self.initialize_wasm_instance(module, environment, id);
        if let Err(error) = initialized {
            self.release_root(root);
            return Err(error);
        }
        Ok(crate::WasmInstance {
            module: module.clone(),
            environment: root,
        })
    }

    /// Links each import of `module` to its value in `imports`, checking the value's external kind
    /// and type against the module's declaration.
    fn link_wasm_imports(
        &self,
        module: &crate::WasmModule,
        imports: &[RootId],
    ) -> Result<WasmLinkedImports, JsError> {
        module
            .program
            .validate_unless_proven()
            .map_err(JsError::validation)?;
        if imports.len() != module.imports().len() {
            return Err(JsError::wasm_link("Wasm import count mismatch"));
        }
        Ok(WasmLinkedImports {
            tables: self.link_wasm_table_imports(module, imports)?,
            memories: self.link_wasm_memory_imports(module, imports)?,
            globals: self.link_wasm_global_imports(module, imports)?,
            functions: self.link_wasm_function_imports(module, imports)?,
            tags: self.link_wasm_tag_imports(module, imports)?,
        })
    }

    /// The value of one environment slot of a new instance: the linked import, or the fresh cell
    /// the module declares for it.
    fn wasm_binding_value(
        &mut self,
        module: &crate::WasmModule,
        binding: crate::WasmBinding,
        linked: &WasmLinkedImports,
    ) -> Result<Value, JsError> {
        Ok(match binding {
            crate::WasmBinding::Global(index) => linked.globals[index].unwrap_or(Value::UNDEFINED),
            crate::WasmBinding::Memory(index) => match linked.memories[index] {
                Some(value) => value,
                None => self.alloc_wasm_memory(module.memories[index].ty)?,
            },
            // All segments are available before initialization effects. A later
            // trap can leave functions reachable through an imported table.
            crate::WasmBinding::Data(index) => self.alloc_wasm_data_segment(module, index),
            crate::WasmBinding::Table(index) => match linked.tables[index] {
                Some(value) => value,
                None => self.alloc_wasm_table(
                    module.tables[index].ty,
                    module.signatures.declarations.clone(),
                    Value::NULL,
                )?,
            },
            crate::WasmBinding::Element(_) => Value::UNDEFINED,
            crate::WasmBinding::Tag(index) => linked.tags[index].unwrap_or_else(|| {
                let object = Box::new(Self::empty_object(self.module.wasm_js.tag));
                self.heap.alloc(Cell::WasmTag {
                    object,
                    declarations: module.signatures.declarations.clone(),
                    ty: module.tags[index].ty,
                })
            }),
            // The instance's record (`install_wasm_instance`) takes the slot before the imported
            // function slots, which end the resource layout; ref.func derives their base.
            crate::WasmBinding::Instance => Value::UNDEFINED,
        })
    }

    /// The read-only buffer of the data segment `index` of `module`.
    fn alloc_wasm_data_segment(&mut self, module: &crate::WasmModule, index: usize) -> Value {
        let segment = &module.data[index];
        self.heap.alloc(Cell::ArrayBuffer {
            object: Box::new(Self::empty_object(Value::NULL)),
            bytes: segment.bytes.clone().into(),
            state: BufferState::Immutable,
        })
    }

    /// The environment of a new instance of program `id`, whose slots hold `values`.
    fn alloc_wasm_instance_environment(&mut self, id: ProgramId, values: Vec<Value>) -> Value {
        let scope = self.heap.intern_scope(crate::heap::EnvironmentScope {
            program: Some(id.raw()),
            root_eval_scope: false,
            binding_site_pc: None,
            dynamic_bindings: crate::heap::EnvironmentBindings::Owned(vec![]),
            with_objects: Box::default(),
        });
        self.heap
            .alloc_environment_values(Value::NULL, 0, values.into_iter(), scope)
            .0
    }

    /// Initializes the instance `environment` of program `id` (the active program while it runs):
    /// its instance record and bindings, its references, data and globals, then its start function.
    fn initialize_wasm_instance(
        &mut self,
        module: &crate::WasmModule,
        environment: Value,
        id: ProgramId,
    ) -> Result<(), JsError> {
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
        initialized
    }

    /// Fills each table that has a reference initializer with its value, the tables' slots in
    /// `environment` starting at `table_base`.
    pub(super) fn fill_wasm_reference_tables(
        &mut self,
        module: &crate::WasmModule,
        environment: Value,
        table_base: usize,
    ) -> Result<(), JsError> {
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
                .environment_slot(
                    environment,
                    module
                        .layout()
                        .slot(crate::WasmBinding::Memory(*memory as usize)),
                )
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
        let value = self.heap.alloc_object(Self::empty_object(Value::NULL));
        self.root(value)
    }

    #[quench_macros::test_visible]
    pub(super) fn register_wasm_program(
        &mut self,
        module: &crate::WasmModule,
    ) -> Result<ProgramId, JsError> {
        let program = &module.program;
        if self.programs.is_empty() {
            self.initialize_shared(program, super::super::builtins::RealmScope::Core)?;
        }
        let found = self.programs.find_shared(program);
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
        self.attach_wasm_program(id, module)
    }

    fn attach_wasm_program(
        &mut self,
        id: ProgramId,
        module: &crate::WasmModule,
    ) -> Result<ProgramId, JsError> {
        if !self.programs.attach_wasm_signatures(id, &module.signatures) {
            return Err(JsError::validation(
                "invalid or conflicting Wasm signature authority".into(),
            ));
        }
        Ok(id)
    }
}

impl crate::api::FirstRealm<'_> {
    /// Link before installing the host, as on reuse. Installation already establishes
    /// the main program id, so there is no program-store search on this edge.
    pub(crate) fn instantiate(
        self,
        module: &crate::WasmModule,
    ) -> Result<crate::WasmInstance, JsError> {
        let linked = self.vm().link_wasm_imports(module, &[])?;
        let vm = self.install(&module.program, super::super::builtins::RealmScope::Bare)?;
        let id = vm.attach_wasm_program(ProgramId::MAIN, module)?;
        vm.instantiate_linked(module, linked, id)
    }
}
