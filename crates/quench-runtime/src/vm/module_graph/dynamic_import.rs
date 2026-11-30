//! Dynamic `import()`: its options, its job queue and the settling of each waiter.

use super::*;

impl Vm {
    pub(in crate::vm) fn dynamic_import(&mut self, p: &ResidualProgram, args: &[Value]) -> Result<Value, JsError> {
        let promise = self.promise_object()?;
        let specifier = args.first().copied().unwrap_or(Value::UNDEFINED);
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let phase = args
            .get(2)
            .and_then(|value| value.as_number())
            .and_then(crate::bytecode::ModuleRequestPhase::from_runtime_value)
            .unwrap_or(crate::bytecode::ModuleRequestPhase::Evaluation);
        let operation = self.with_call_roots([promise], |vm| {
            let specifier = vm.to_string(p, specifier)?;
            let module_type = vm.validate_dynamic_import_options(p, options)?;
            let referrer = vm.active_script_or_module(p);
            let resolution = vm.host_resolved_module(&referrer, &specifier);
            match resolution {
                Err(error) => return Err(vm.module_load_error(p, error)),
                Ok(Some(module)) => {
                    if phase != crate::bytecode::ModuleRequestPhase::Source {
                        let requested = module_type.as_deref().unwrap_or(JAVASCRIPT_MODULE_TYPE);
                        if let Err(error) = vm.host.validate_module_type(&module, requested) {
                            return Err(vm.module_load_error(p, error));
                        }
                    }
                    if phase == crate::bytecode::ModuleRequestPhase::Source {
                        let source = vm.module_source_value(p, &module)?;
                        vm.promise_resolve_value(p, promise, source)?;
                        return Ok(Value::UNDEFINED);
                    }
                    let module_type = module_type.as_deref().unwrap_or("javascript");
                    let cache_key = module_cache_key(&module.name, module_type);
                    if phase == crate::bytecode::ModuleRequestPhase::Evaluation {
                        vm.queue_dynamic_import_job(cache_key, module, promise, module_type);
                        return Ok(Value::UNDEFINED);
                    }
                    if let Some(outcome) = vm
                        .realm
                        .promise
                        .modules
                        .get(&cache_key)
                        .map(|record| record.outcome)
                    {
                        match outcome {
                            ModuleOutcome::Evaluated(namespace) => {
                                let namespace =
                                    if phase == crate::bytecode::ModuleRequestPhase::Defer {
                                        if module_type == "javascript" {
                                            vm.cached_deferred_javascript_namespace(
                                                p, &cache_key, &module,
                                            )?
                                        } else {
                                            vm.deferred_synthetic_module_namespace(
                                                p,
                                                &module,
                                                module_type,
                                            )?
                                        }
                                    } else {
                                        namespace
                                    };
                                vm.promise_resolve_value(p, promise, namespace)?;
                                return Ok(Value::UNDEFINED);
                            }
                            ModuleOutcome::Deferred(namespace)
                                if phase == crate::bytecode::ModuleRequestPhase::Defer =>
                            {
                                vm.promise_resolve_value(p, promise, namespace)?;
                                return Ok(Value::UNDEFINED);
                            }
                            ModuleOutcome::Deferred(namespace) => {
                                let namespace =
                                    vm.evaluate_deferred_module_namespace(p, namespace)?;
                                vm.promise_resolve_value(p, promise, namespace)?;
                                return Ok(Value::UNDEFINED);
                            }
                            ModuleOutcome::Errored(reason) => {
                                if phase == crate::bytecode::ModuleRequestPhase::Defer
                                    && module_type == "javascript"
                                {
                                    let namespace = vm
                                        .realm
                                        .promise
                                        .modules
                                        .get(&cache_key)
                                        .and_then(ModuleRecord::deferred_namespace);
                                    let namespace = match namespace {
                                        Some(namespace) => namespace,
                                        None => {
                                            let namespace =
                                                vm.deferred_module_namespace(p, &module)?;
                                            vm.realm
                                                .promise
                                                .modules
                                                .get_mut(&cache_key)
                                                .expect("module record found above")
                                                .cache_deferred_namespace(namespace);
                                            namespace
                                        }
                                    };
                                    vm.promise_resolve_value(p, promise, namespace)?;
                                } else {
                                    vm.promise_settle(p, promise, PromiseState::Rejected, reason)?;
                                }
                                return Ok(Value::UNDEFINED);
                            }
                            ModuleOutcome::Pending(ModulePhase::Loading)
                                if module_type == "javascript"
                                    && phase == crate::bytecode::ModuleRequestPhase::Evaluation =>
                            {
                                vm.queue_dynamic_import_job(cache_key, module, promise, module_type);
                                return Ok(Value::UNDEFINED);
                            }
                            ModuleOutcome::Pending(ModulePhase::Instantiated) => {}
                            ModuleOutcome::Pending(_) => {
                                let joined = vm
                                    .realm
                                    .promise
                                    .modules
                                    .get_mut(&cache_key)
                                    .expect("module record found above")
                                    .add_waiter(promise);
                                debug_assert!(joined);
                                return Ok(Value::UNDEFINED);
                            }
                        }
                    }
                    if let Some(namespace) = vm.root_module_namespace(p, &module)? {
                        vm.realm
                            .promise
                            .modules
                            .insert(cache_key, ModuleRecord::evaluating_root(namespace, promise));
                        return Ok(Value::UNDEFINED);
                    }
                    if module_type == "javascript"
                        && phase == crate::bytecode::ModuleRequestPhase::Defer
                    {
                        let mut seen = FxHashSet::default();
                        let mut asynchronous = Vec::new();
                        vm.gather_async_transitive_dependencies(
                            p,
                            &module,
                            &mut seen,
                            &mut asynchronous,
                        )?;
                        if asynchronous.is_empty() {
                            let namespace = vm.deferred_module_namespace(p, &module)?;
                            vm.realm
                                .promise
                                .modules
                                .insert(cache_key, ModuleRecord::deferred(namespace));
                            vm.promise_resolve_value(p, promise, namespace)?;
                            return Ok(Value::UNDEFINED);
                        }
                        let mut active = ModuleEvaluationStack::default();
                        for dependency in asynchronous {
                            vm.evaluate_static_module_source(p, dependency, &mut active)?;
                        }
                        let entry_has_tla =
                            vm.static_module_plan(&module)
                                .is_some_and(|plan| plan.has_top_level_await);
                        if !entry_has_tla {
                            let namespace = vm.deferred_module_namespace(p, &module)?;
                            vm.realm
                                .promise
                                .modules
                                .insert(cache_key, ModuleRecord::deferred(namespace));
                            vm.promise_resolve_value(p, promise, namespace)?;
                            return Ok(Value::UNDEFINED);
                        }
                        if let Some(ModuleOutcome::Evaluated(namespace)) = vm
                            .realm
                            .promise
                            .modules
                            .get(&cache_key)
                            .map(|record| record.outcome)
                        {
                            vm.promise_resolve_value(p, promise, namespace)?;
                            return Ok(Value::UNDEFINED);
                        }
                    }
                    if module_type != "javascript"
                        && phase == crate::bytecode::ModuleRequestPhase::Defer
                    {
                        let namespace =
                            vm.deferred_synthetic_module_namespace(p, &module, module_type)?;
                        vm.promise_resolve_value(p, promise, namespace)?;
                        return Ok(Value::UNDEFINED);
                    }
                    if module_type == "javascript"
                        && phase == crate::bytecode::ModuleRequestPhase::Evaluation
                    {
                        let mut active = ModuleEvaluationStack::default();
                        let (evaluation, _) = vm.in_dependency_batch(|vm| {
                            vm.evaluate_static_module_source(p, module.clone(), &mut active)
                        });
                        evaluation?;
                        match vm
                            .realm
                            .promise
                            .modules
                            .get(&cache_key)
                            .map(|record| record.outcome)
                        {
                            Some(ModuleOutcome::Evaluated(namespace)) => {
                                vm.promise_resolve_value(p, promise, namespace)?;
                            }
                            Some(ModuleOutcome::Errored(reason)) => {
                                vm.promise_settle(p, promise, PromiseState::Rejected, reason)?;
                            }
                            Some(ModuleOutcome::Pending(_)) => {
                                let joined = vm
                                    .realm
                                    .promise
                                    .modules
                                    .get_mut(&cache_key)
                                    .expect("module record found above")
                                    .add_waiter(promise);
                                debug_assert!(joined);
                            }
                            Some(ModuleOutcome::Deferred(_)) | None => {
                                return Err(vm.type_error(
                                    p,
                                    "dynamic module evaluation did not create a module record"
                                        .into(),
                                ));
                            }
                        }
                        return Ok(Value::UNDEFINED);
                    }
                    vm.evaluate_synthetic_dynamic_import(p, &module, module_type, phase, cache_key, promise)?;
                    return Ok(Value::UNDEFINED);
                }
                Ok(None) => {}
            }
            Err(vm.type_error(p, "host did not resolve dynamic import module".into()))
        });
        if let Err(error) = operation {
            let reason = self.thrown_value_for(p, error);
            self.promise_settle(p, promise, PromiseState::Rejected, reason)?;
        }
        Ok(promise)
    }

    fn evaluate_synthetic_dynamic_import(
        &mut self, p: &ResidualProgram, module: &ModuleSource, module_type: &str,
        phase: crate::bytecode::ModuleRequestPhase, cache_key: String, promise: Value,
    ) -> Result<(), JsError> {
        let mut record = ModuleRecord::loading(promise);
        let linked = record.begin_linking();
        debug_assert!(linked);
        let evaluating = record.begin_evaluation();
        debug_assert!(evaluating);
        self.realm.promise.modules.insert(cache_key.clone(), record);
        match self.evaluate_dynamic_module(p, module, module_type, phase) {
            Ok(namespace) => {
                let waiters = self
                    .realm
                    .promise
                    .modules
                    .get_mut(&cache_key)
                    .expect("module record inserted above")
                    .evaluate(namespace)
                    .expect("module record is evaluating");
                for waiter in waiters {
                    self.promise_resolve_value(p, waiter, namespace)?;
                }
            }
            Err(error) => {
                let reason = self.thrown_value_for(p, error);
                let waiters = self
                    .realm
                    .promise
                    .modules
                    .get_mut(&cache_key)
                    .expect("module record inserted above")
                    .fail(reason)
                    .expect("module record is pending");
                for waiter in waiters {
                    self.promise_settle(p, waiter, PromiseState::Rejected, reason)?;
                }
            }
        }
        Ok(())
    }

    fn queue_dynamic_import_job(
        &mut self,
        cache_key: String,
        module: ModuleSource,
        promise: Value,
        module_type: &str,
    ) {
        // Each import owns an instantiation attempt. Successful evaluation is
        // shared by the module record; link failures must produce fresh errors.
        self.realm
            .promise
            .dynamic_import_jobs
            .push(DynamicImportJob { cache_key, module, promise, realm: self.realm.globals,
                module_type: (module_type != JAVASCRIPT_MODULE_TYPE).then(|| module_type.to_owned()),
            });
    }

    pub(in crate::vm) fn advance_dynamic_import_jobs(
        &mut self,
        p: &ResidualProgram,
        allow_evaluation: bool,
    ) -> Result<(), JsError> {
        // Checked at the agent checkpoint: an empty queue has nothing to root or advance.
        if !allow_evaluation || self.realm.promise.dynamic_import_jobs.is_empty() {
            return Ok(());
        }
        let jobs = std::mem::take(&mut self.realm.promise.dynamic_import_jobs);
        // Taking the batch transfers its roots out of the persistent queue.
        // Keep every waiter and requesting realm alive until its job
        // is settled or transferred back to a queue/module record.
        let roots: Vec<_> = jobs
            .iter()
            .flat_map(DynamicImportJob::roots)
            .collect();
        self.with_call_roots(roots, |vm| {
            for job in jobs {
                let previous = vm.switch_realm_global(job.realm);
                let result = vm.evaluate_dynamic_import_job(p, job);
                vm.switch_realm_global(previous);
                result?;
            }
            Ok(())
        })
    }

    fn evaluate_dynamic_import_job(
        &mut self,
        p: &ResidualProgram,
        job: DynamicImportJob,
    ) -> Result<(), JsError> {
        let module_type = job.module_type.as_deref().unwrap_or(JAVASCRIPT_MODULE_TYPE);
        if module_type == JAVASCRIPT_MODULE_TYPE
            && let Some(reason) = self.errored_async_cycle_root(&job.cache_key) {
            self.promise_settle(p, job.promise, PromiseState::Rejected, reason)?;
            return Ok(());
        }

        if let Some(outcome) = self
            .realm
            .promise
            .modules
            .get(&job.cache_key)
            .map(|record| record.outcome)
            && self.settle_dynamic_import_waiter(p, job.promise, outcome)?
        {
            return Ok(());
        }
        if module_type != JAVASCRIPT_MODULE_TYPE {
            self.evaluate_synthetic_dynamic_import(p, &job.module, module_type,
                crate::bytecode::ModuleRequestPhase::Evaluation, job.cache_key, job.promise)?;
            return Ok(());
        }
        let mut active = ModuleEvaluationStack::default();
        // An import starts evaluation; it cannot drain jobs waiting for its own
        // top-level await before the requesting promise has joined the record.
        let (evaluation, _) =
            self.in_dependency_batch(|vm| vm.evaluate_static_module_source(p, job.module, &mut active));
        if let Err(error) = evaluation {
            let reason = self.thrown_value_for(p, error);
            self.promise_settle(p, job.promise, PromiseState::Rejected, reason)?;
            return Ok(());
        }
        let outcome = self
            .realm
            .promise
            .modules
            .get(&job.cache_key)
            .map(|record| record.outcome)
            .unwrap_or(ModuleOutcome::Pending(ModulePhase::Evaluating));
        if !self.settle_dynamic_import_waiter(p, job.promise, outcome)?
            && let Some(record) = self.realm.promise.modules.get_mut(&job.cache_key)
        {
            record.add_waiter(job.promise);
        }
        Ok(())
    }

    pub(in crate::vm) fn settle_dynamic_import_waiter(
        &mut self,
        p: &ResidualProgram,
        promise: Value,
        outcome: ModuleOutcome,
    ) -> Result<bool, JsError> {
        match outcome {
            ModuleOutcome::Evaluated(namespace) => self.promise_resolve_value(p, promise, namespace)?,
            ModuleOutcome::Errored(reason) => self.promise_settle(p, promise, PromiseState::Rejected, reason)?,
            ModuleOutcome::Pending(_) | ModuleOutcome::Deferred(_) => return Ok(false),
        }
        Ok(true)
    }

    fn validate_dynamic_import_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<Option<String>, JsError> {
        if options.is_undefined() {
            return Ok(None);
        }
        if !self.is_object_like(options) {
            return Err(self.type_error(p, "dynamic import options must be an object".into()));
        }
        let with_atom = self.intern_atom("with");
        let mut attributes = self.get_property(p, options, with_atom)?;
        if attributes.is_undefined() {
            let assert_atom = self.intern_atom("assert");
            attributes = self.get_property(p, options, assert_atom)?;
        }
        if attributes.is_undefined() {
            return Ok(None);
        }
        if !self.is_object_like(attributes) {
            return Err(self.type_error(p, "dynamic import attributes must be an object".into()));
        }
        let keys = self.object_own_keys(p, attributes)?;
        let Some(elements) = self.heap.array_elements(keys) else {
            return Err(JsError(
                "dynamic import own keys result is not an array".into(),
            ));
        };
        let keys = elements.to_vec();
        let mut module_type = None;
        for key in keys {
            let key_name = match self.heap.get(key) {
                _ if let Some(value) = self.heap.string(key)  => Some(value.host_string().to_owned()),
                _ if self.heap.is_symbol(key) => continue,
                _ => return Err(JsError("invalid import attribute key".into())),
            };
            let descriptor = self.object_get_own_property_descriptor(p, &[attributes, key])?;
            if descriptor.is_undefined() {
                continue;
            }
            let enumerable_atom = self.intern_atom("enumerable");
            let enumerable = self.get_property(p, descriptor, enumerable_atom)?;
            if self.truthy(enumerable) {
                let value = self.get_index(p, attributes, key)?;
                if !self.heap.is_string(value) {
                    return Err(self
                        .type_error(p, "dynamic import attribute values must be strings".into()));
                }
                if key_name.as_deref() == Some("type")
                    && let Some(value) = self.heap.string(value)
                {
                    module_type = Some(value.host_string().to_owned());
                }
            }
        }
        Ok(module_type)
    }
}
