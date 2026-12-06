//! Module namespace objects: built from a module, from the static graph, or pending a self import.

use super::*;

impl Vm {
    pub(in crate::vm) fn root_module_namespace(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Result<Option<Value>, JsError> {
        if !p.is_module()
            || self.program_state.active_program != ProgramId::MAIN
            || !crate::module_identity::same_name(&module.name, &p.source_name)
        {
            return Ok(None);
        }
        let Some(plan) = p.module_link_plan.as_ref() else {
            return Ok(None);
        };
        let Some(locals) = self.root_module_local_exports(plan.locals.clone()) else {
            return Ok(None);
        };
        let mut active = ActiveModuleExports::default();
        active.insert(
            crate::module_identity::normalize(std::path::Path::new(&module.name)),
            locals.clone(),
        );
        let graph = self.resolve_static_module_links(
            p,
            module,
            locals,
            plan.reexports.clone(),
            &mut active,
        )?;
        self.static_graph_namespace(p, graph)
    }

    /// Keeps each module of an async graph instantiated until its evaluation settles.
    fn retain_async_graph_instantiations(&mut self, linked: Vec<(ModuleSource, ProgramId)>) {
        for (linked_module, _) in linked {
            if let Some(record) = self
                .realm
                .promise
                .modules
                .get_mut(&module_cache_key(&linked_module.name, "javascript"))
            {
                record.retain_instantiation();
            }
        }
    }

    /// The synchronous answer for a module once its evaluation has run.
    fn synchronous_outcome(&self, key: &str) -> Result<crate::SynchronousModule<Value>, JsError> {
        use crate::SynchronousModule;
        match self
            .realm
            .promise
            .modules
            .get(key)
            .map(|record| record.outcome)
        {
            Some(ModuleOutcome::Evaluated(namespace)) => {
                Ok(SynchronousModule::Namespace(namespace))
            }
            Some(ModuleOutcome::Errored(reason)) => Err(JsError::thrown(
                reason,
                "synchronous module evaluation failed".into(),
            )),
            _ => Ok(SynchronousModule::Evaluating),
        }
    }

    pub(in crate::vm) fn synchronous_module_namespace(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Result<crate::SynchronousModule<Value>, JsError> {
        use crate::SynchronousModule;
        let key = module_cache_key(&module.name, "javascript");
        let linked = match self.instantiate_static_module_graph(p, module, None) {
            Ok(linked) => linked,
            Err(error) => {
                self.reject_module_instantiation(p, &key, error)?;
                unreachable!("failed instantiation throws");
            }
        };
        if self
            .synchronous_graph_has_await(&key, &mut FxHashSet::default())
            .map_err(|crate::stack::StackExhausted| self.stack_exhaustion_error())?
        {
            self.retain_async_graph_instantiations(linked);
            return Ok(SynchronousModule::AsyncGraph);
        }
        drop(linked);
        if self
            .realm
            .promise
            .modules
            .get(&key)
            .is_some_and(|record| record.phase().is_evaluating())
        {
            return Ok(SynchronousModule::Evaluating);
        }
        self.evaluate_static_module_source(
            p,
            module.clone(),
            &mut ModuleEvaluationStack::default(),
        )?;
        self.synchronous_outcome(&key)
    }

    pub(in crate::vm) fn module_namespace_with_export(
        &mut self,
        p: &ResidualProgram,
        namespace: Value,
        name: &str,
        value: Value,
    ) -> Result<Value, JsError> {
        let mut exports = self
            .cached_static_exports(namespace)
            .ok_or_else(|| self.type_error(p, "module namespace required".into()))?;
        exports.push((name.to_owned(), StaticModuleValue::Cached(value)));
        self.module_namespace_from_static(exports)
    }

    pub(in crate::vm) fn copy_module_namespace(
        &mut self,
        source: Value,
        target: Value,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        let Some(source) = self.object_data(source).cloned() else {
            return Err(self.type_error(p, "evaluated module namespace is invalid".into()));
        };
        if self.core.heap.copy_property_storage(&source, target)
            && let Some(target) = self.object_data_mut(target)
        {
            target.set_proto(source.proto());
            if source.is_module_namespace() {
                target.set_module_namespace();
            }
            target.set_module_bindings(source.module_bindings().to_vec());
            target.set_deferred_module(None);
        }
        self.invalidate_field_caches();
        self.invalidate_method_caches();
        Ok(())
    }

    pub(in crate::vm) fn resolve_self_import_namespace(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        active: &mut ActiveModuleExports,
    ) -> Result<Option<Value>, JsError> {
        let graph = self.resolve_static_module_graph(p, module.clone(), active)?;
        self.static_graph_namespace(p, graph)
    }

    /// The namespace object of a statically linked module graph: `None` when the graph is
    /// beyond static linking, a SyntaxError when an export is missing or ambiguous.
    fn static_graph_namespace(
        &mut self,
        p: &ResidualProgram,
        graph: StaticModuleGraph,
    ) -> Result<Option<Value>, JsError> {
        match graph {
            StaticModuleGraph::Linked {
                exports,
                incomplete: false,
                ..
            } => self.module_namespace_from_static(exports).map(Some),
            StaticModuleGraph::Linked {
                incomplete: true, ..
            }
            | StaticModuleGraph::LinkError => self
                .syntax_error_result(p, "module export could not be resolved unambiguously")
                .map(Some),
            StaticModuleGraph::Unsupported => Ok(None),
        }
    }

    pub(in crate::vm) fn pending_self_import_namespace(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        key: &str,
        pending: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        if pending.is_some() {
            return Ok(pending);
        }
        let Some(namespace) = self.root_module_namespace(p, module)? else {
            return Ok(None);
        };
        if let Some(record) = self.core.realm.promise.modules.get_mut(key) {
            record.cache_pending_namespace(namespace);
        }
        Ok(Some(namespace))
    }

    pub(in crate::vm) fn module_namespace_from_static(
        &mut self,
        exports: Vec<(String, StaticModuleValue)>,
    ) -> Result<Value, JsError> {
        let mut values = Vec::with_capacity(exports.len());
        let mut bindings = Vec::new();
        for (name, value) in exports {
            let value = match value {
                StaticModuleValue::Constant { value, .. } => self.module_static_value(value),
                StaticModuleValue::Cached(value) => value,
                StaticModuleValue::ModuleSource(value) => value,
                StaticModuleValue::Binding {
                    program,
                    slot,
                    value,
                } => {
                    let atom = self.intern_atom(&name);
                    bindings.push((atom, program, slot));
                    value
                }
                StaticModuleValue::Namespace { name, exports } => {
                    self.cached_static_namespace(name, exports)?
                }
            };
            values.push((name, value));
        }
        let namespace = self.module_namespace(values)?;
        if let Some(object) = self.object_data_mut(namespace) {
            object.set_module_bindings(bindings);
        }
        Ok(namespace)
    }

    fn cached_static_namespace(
        &mut self,
        name: String,
        exports: Vec<(String, StaticModuleValue)>,
    ) -> Result<Value, JsError> {
        let key = module_cache_key(&name, "javascript");
        if let Some(ModuleOutcome::Evaluated(namespace)) = self
            .realm
            .promise
            .modules
            .get(&key)
            .map(|record| record.outcome)
        {
            return Ok(namespace);
        }
        let namespace = self.module_namespace_from_static(exports)?;
        self.core
            .realm
            .promise
            .modules
            .insert(key, ModuleRecord::materialized(namespace));
        Ok(namespace)
    }

    pub(in crate::vm) fn module_namespace_default(
        &mut self,
        value: Value,
    ) -> Result<Value, JsError> {
        self.module_namespace(vec![("default".into(), value)])
    }

    pub(in crate::vm) fn module_namespace(
        &mut self,
        exports: Vec<(String, Value)>,
    ) -> Result<Value, JsError> {
        self.module_namespace_with_tag(exports, "Module")
    }

    /// Defines each export on the namespace as a non-writable, enumerable data property.
    fn define_namespace_exports(
        &mut self,
        namespace: Value,
        exports: Vec<(String, Value)>,
    ) -> Result<(), JsError> {
        // Export names are distinct, so each is appended with its final attributes and
        // without a lookup: a lookup would index every intermediate dictionary shape,
        // making a namespace of N exports cost O(N^2).
        let export_attributes = DataAttributes {
            writable: false,
            enumerable: true,
            configurable: false,
        };
        let mut defined = FxHashSet::default();
        for (name, value) in exports {
            let atom = self.intern_atom(&name);
            let key = crate::vm::property_key::PropertyKey::string(atom);
            if defined.insert(atom) {
                self.create_shape_data_property(namespace, key, value, export_attributes)?;
            } else {
                self.set_property(namespace, atom, value)?;
            }
        }
        Ok(())
    }

    pub(in crate::vm) fn module_namespace_with_tag(
        &mut self,
        exports: Vec<(String, Value)>,
        namespace_tag: &str,
    ) -> Result<Value, JsError> {
        let namespace = self.core.heap.alloc_object(Self::empty_object(Value::NULL));
        if let Some(object) = self.object_data_mut(namespace) {
            object.set_module_namespace();
        }
        self.mark_object_dictionary(namespace, DictionaryTrigger::ModuleNamespace);
        self.define_namespace_exports(namespace, exports)?;
        if let Some(symbol) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
        {
            let module = self
                .core
                .heap
                .alloc_string(namespace_tag.to_string().into());
            self.set_symbol_property(namespace, symbol, module)?;
            self.set_property_attributes(
                namespace,
                crate::vm::property_key::PropertyKey::symbol(symbol),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        if let Some(object) = self.object_data_mut(namespace) {
            object.set_extensible(false);
        }
        Ok(namespace)
    }

    pub(in crate::vm) fn module_static_value(&mut self, constant: Constant) -> Value {
        match constant {
            Constant::Number(value) => Value::number(value),
            Constant::WasmBits64(bits) => self.encode_bits64(bits),
            Constant::WasmV128(bits) => self.core.heap.alloc_v128(bits),
            Constant::String(value) => self
                .core
                .heap
                .alloc_string(JsString::from_shared_text(&value)),
            Constant::StringUnits(value) => {
                self.core.heap.alloc_string(JsString::from_units(&value))
            }
            Constant::BigInt(value) => self.core.heap.alloc(Cell::bigint(*value)),
            Constant::Boolean(true) => Value::TRUE,
            Constant::Boolean(false) => Value::FALSE,
            Constant::Null => Value::NULL,
            Constant::Undefined => Value::UNDEFINED,
        }
    }
}
