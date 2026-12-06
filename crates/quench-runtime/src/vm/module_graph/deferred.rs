//! Deferred imports: `import defer` namespaces and the evaluation their first access triggers.

use super::*;

impl Vm {
    pub(in crate::vm) fn deferred_module_namespace(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Result<Value, JsError> {
        let Some(plan) = self.static_module_plan(module) else {
            return Err(self.type_error(p, "deferred module metadata is unavailable".into()));
        };
        let mut names = plan
            .link_plan
            .into_iter()
            .flat_map(|plan| plan.locals)
            .map(|(_, exported)| exported)
            .collect::<Vec<_>>();
        if let Some(exports) = crate::Engine::static_module_exports(&module.source, &module.name) {
            names.extend(exports.into_iter().map(|(name, _)| name));
        }
        names.sort_by_key(|name| name.encode_utf16().collect::<Vec<_>>());
        names.dedup();
        let namespace = self.module_namespace_with_tag(
            names
                .into_iter()
                .map(|name| (name, Value::UNDEFINED))
                .collect(),
            "Deferred Module",
        )?;
        let Some(object) = self.object_data_mut(namespace) else {
            return Err(self.type_error(p, "module namespace allocation failed".into()));
        };
        object.set_deferred_module(Some(module.clone()));
        Ok(namespace)
    }

    pub(in crate::vm) fn evaluate_deferred_module_namespace(
        &mut self,
        p: &ResidualProgram,
        namespace: Value,
    ) -> Result<Value, JsError> {
        let Some(module) = self
            .object_data(namespace)
            .and_then(|object| object.deferred_module().cloned())
        else {
            return Ok(namespace);
        };
        let cache_key = module_cache_key(&module.name, "javascript");
        if let Some(namespace) = self.settled_deferred_namespace(p, namespace, &cache_key)? {
            return Ok(namespace);
        }
        if !self.ready_for_sync_execution(p, &module, &mut FxHashSet::default())? {
            return Err(self.type_error(
                p,
                "deferred module is not ready for synchronous evaluation".into(),
            ));
        }
        let Some(record) = self.core.realm.promise.modules.get_mut(&cache_key) else {
            return Err(self.type_error(p, "deferred module record is unavailable".into()));
        };
        if record.begin_deferred_evaluation().is_none() {
            return Ok(namespace);
        }
        let result = self.evaluate_javascript_module(p, &module);
        self.finish_deferred_evaluation(p, namespace, cache_key, module, result)
    }

    /// The namespace answer for a module that has already settled: `Some` when the namespace
    /// is answered, `None` when the module still has to be evaluated.
    fn settled_deferred_namespace(
        &mut self,
        p: &ResidualProgram,
        namespace: Value,
        cache_key: &str,
    ) -> Result<Option<Value>, JsError> {
        match self
            .realm
            .promise
            .modules
            .get(cache_key)
            .map(|record| record.outcome)
        {
            Some(ModuleOutcome::Errored(reason)) => Err(JsError::thrown(
                reason,
                "deferred module evaluation failed".into(),
            )),
            Some(ModuleOutcome::Evaluated(evaluated)) => {
                self.copy_module_namespace(evaluated, namespace, p)?;
                Ok(Some(namespace))
            }
            Some(ModuleOutcome::Pending(ModulePhase::Evaluating)) => Err(self.type_error(
                p,
                "deferred module is not ready for synchronous evaluation".into(),
            )),
            _ => Ok(None),
        }
    }

    /// Settles a deferred module's own evaluation: the namespace takes the exports on success,
    /// and the record settles either way.
    fn finish_deferred_evaluation(
        &mut self,
        p: &ResidualProgram,
        namespace: Value,
        cache_key: String,
        module: ModuleSource,
        result: Result<Value, JsError>,
    ) -> Result<Value, JsError> {
        match result {
            Ok(evaluated) => {
                self.copy_module_namespace(evaluated, namespace, p)?;
                self.settle_static_module(p, &cache_key, Ok(evaluated))?;
                Ok(namespace)
            }
            Err(error) => {
                let settled = self.settle_static_module(p, &cache_key, Err(error));
                if let Some(object) = self.object_data_mut(namespace) {
                    object.set_deferred_module(Some(module));
                }
                settled?;
                Ok(namespace)
            }
        }
    }

    pub(in crate::vm) fn evaluate_deferred_namespace_for_key(
        &mut self,
        p: &ResidualProgram,
        namespace: Value,
        key: Option<crate::vm::property_key::PropertyKey>,
    ) -> Result<(), JsError> {
        // Only a deferred namespace can evaluate; most objects are rejected before the key.
        if !self
            .object_data(namespace)
            .is_some_and(|object| object.deferred_module().is_some())
        {
            return Ok(());
        }
        let triggers_evaluation = match key {
            None => true,
            Some(crate::vm::property_key::PropertyKey::String(atom)) => {
                self.atom_name(atom) != "then"
            }
            Some(
                crate::vm::property_key::PropertyKey::Symbol(_)
                | crate::vm::property_key::PropertyKey::Private(..),
            ) => false,
        };
        if triggers_evaluation {
            self.evaluate_deferred_module_namespace(p, namespace)?;
        }
        Ok(())
    }

    /// Link a deferred request: allocate its deferred namespace without
    /// evaluating the requested module or any of its dependencies.
    pub(in crate::vm) fn link_deferred_module_request(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        module_type: &str,
    ) -> Result<(), JsError> {
        if module_type != "javascript" {
            self.deferred_synthetic_module_namespace(p, module, module_type)?;
            return Ok(());
        }
        let key = module_cache_key(&module.name, "javascript");
        let record = self.core.realm.promise.modules.get(&key);
        if record.and_then(ModuleRecord::deferred_namespace).is_some() {
            return Ok(());
        }
        if record.is_none()
            && let Some(message) = self.static_module_early_error(module)
        {
            return self.syntax_error_result(p, &message).map(|_| ());
        }
        let namespace = self.deferred_module_namespace(p, module)?;
        self.core
            .realm
            .promise
            .modules
            .entry(key)
            .or_insert_with(ModuleRecord::loading_static)
            .cache_deferred_namespace(namespace);
        // Link deferred dependencies before guest evaluation. Publishing native
        // code supplies a body, not an instantiated environment or namespace.
        self.instantiate_static_module_graph(p, module, None)?;
        Ok(())
    }

    /// InnerModuleEvaluation's deferred-request step: link the request, then
    /// evaluate the asynchronous transitive dependencies it gathers, in order
    /// with the referrer's other requests.
    pub(in crate::vm) fn prepare_deferred_module_request(
        &mut self,
        p: &ResidualProgram,
        module: ModuleSource,
        module_type: &str,
    ) -> Result<(), JsError> {
        self.link_deferred_module_request(p, &module, module_type)?;
        if module_type != "javascript" {
            return Ok(());
        }
        let key = module_cache_key(&module.name, "javascript");
        let mut seen = FxHashSet::default();
        let mut asynchronous = Vec::new();
        self.gather_async_transitive_dependencies(p, &module, &mut seen, &mut asynchronous)?;
        if !asynchronous.is_empty() {
            self.evaluate_deferred_async_dependencies(p, asynchronous)?;
        }
        if let Some(record) = self.core.realm.promise.modules.get_mut(&key) {
            record.defer_evaluation();
        }
        Ok(())
    }

    fn evaluate_deferred_async_dependencies(
        &mut self,
        p: &ResidualProgram,
        asynchronous: Vec<ModuleSource>,
    ) -> Result<(), JsError> {
        let mut active = ModuleEvaluationStack::default();
        let (launched, outermost) = self.in_dependency_batch(|vm| {
            for dependency in asynchronous {
                vm.evaluate_static_module_source(p, dependency, &mut active)?;
            }
            Ok::<(), JsError>(())
        });
        launched?;
        if outermost {
            self.drain_jobs(p)?;
            self.settle_pending_async_modules(p)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn deferred_synthetic_module_namespace(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        module_type: &str,
    ) -> Result<Value, JsError> {
        let key = module_cache_key(&module.name, module_type);
        if let Some(namespace) = self
            .realm
            .promise
            .modules
            .get(&key)
            .and_then(ModuleRecord::deferred_namespace)
        {
            return Ok(namespace);
        }
        let namespace = self.evaluate_static_synthetic_module(p, module, module_type)?;
        let default_atom = self.intern_atom("default");
        let default_value = self
            .own_property(namespace, default_atom)
            .ok_or_else(|| self.type_error(p, "synthetic module has no default export".into()))?;
        let deferred = self.module_namespace_with_tag(
            vec![("default".into(), default_value)],
            "Deferred Module",
        )?;
        let Some(record) = self.core.realm.promise.modules.get_mut(&key) else {
            return Err(self.type_error(p, "synthetic module record is unavailable".into()));
        };
        record.cache_deferred_namespace(deferred);
        Ok(deferred)
    }

    pub(in crate::vm) fn cached_deferred_javascript_namespace(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        module: &ModuleSource,
    ) -> Result<Value, JsError> {
        if let Some(namespace) = self
            .realm
            .promise
            .modules
            .get(key)
            .and_then(ModuleRecord::deferred_namespace)
        {
            return Ok(namespace);
        }
        let namespace = self.deferred_module_namespace(p, module)?;
        self.core
            .realm
            .promise
            .modules
            .get_mut(key)
            .expect("module record found above")
            .cache_deferred_namespace(namespace);
        Ok(namespace)
    }
}
