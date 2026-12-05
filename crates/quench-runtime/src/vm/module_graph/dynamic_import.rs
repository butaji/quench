//! Dynamic `import()`: its options, its job queue and the settling of each waiter.

use super::*;

/// The argument that carries the import phase (`import.source`, `import.defer`).
const PHASE_ARGUMENT: usize = 2;

/// An `import()` whose module the host resolved: what the settling steps need to know.
struct ImportRequest<'a> {
    p: &'a ResidualProgram,
    promise: Value,
    module: ModuleSource,
    module_type: &'a str,
    phase: crate::bytecode::ModuleRequestPhase,
    record_key: String,
}

impl Vm {
    pub(in crate::vm) fn dynamic_import(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let promise = self.promise_object()?;
        let specifier = args.first().copied().unwrap_or(Value::UNDEFINED);
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let phase = args
            .get(PHASE_ARGUMENT)
            .and_then(|value| value.as_number())
            .and_then(crate::bytecode::ModuleRequestPhase::from_runtime_value)
            .unwrap_or(crate::bytecode::ModuleRequestPhase::Evaluation);
        let operation = self.with_call_roots([promise], |vm| {
            vm.start_dynamic_import(p, promise, specifier, options, phase)
        });
        if let Err(error) = operation {
            let reason = self.thrown_value_for(p, error);
            self.promise_settle(p, promise, PromiseState::Rejected, reason)?;
        }
        Ok(promise)
    }

    /// The body of `import()` under the promise's roots: the specifier and options are read,
    /// then the host resolves the module.
    fn start_dynamic_import(
        &mut self,
        p: &ResidualProgram,
        promise: Value,
        specifier: Value,
        options: Value,
        phase: crate::bytecode::ModuleRequestPhase,
    ) -> Result<Value, JsError> {
        let specifier = self.to_string(p, specifier)?;
        let module_type = self.validate_dynamic_import_options(p, options)?;
        let referrer = self.active_script_or_module(p);
        let resolution = self.host_resolved_module(&referrer, &specifier);
        match resolution {
            Err(error) => Err(self.module_load_error(p, error)),
            Ok(Some(module)) => {
                self.import_resolved_module(p, promise, module, module_type.as_deref(), phase)
            }
            Ok(None) => {
                Err(self.type_error(p, "host did not resolve dynamic import module".into()))
            }
        }
    }

    /// An import whose module the host resolved: validated, then settled from the module
    /// record, queued, or evaluated.
    fn import_resolved_module(
        &mut self,
        p: &ResidualProgram,
        promise: Value,
        module: ModuleSource,
        module_type: Option<&str>,
        phase: crate::bytecode::ModuleRequestPhase,
    ) -> Result<Value, JsError> {
        let module_type = module_type.unwrap_or("javascript");
        if phase != crate::bytecode::ModuleRequestPhase::Source {
            if let Err(error) = self.host.validate_module_type(&module, module_type) {
                return Err(self.module_load_error(p, error));
            }
        }
        if phase == crate::bytecode::ModuleRequestPhase::Source {
            let source = self.module_source_value(p, &module)?;
            self.promise_resolve_value(p, promise, source)?;
            return Ok(Value::UNDEFINED);
        }
        let cache_key = module_cache_key(&module.name, module_type);
        if phase == crate::bytecode::ModuleRequestPhase::Evaluation {
            self.queue_dynamic_import_job(cache_key, module, promise, module_type);
            return Ok(Value::UNDEFINED);
        }
        let req = ImportRequest {
            p,
            promise,
            module,
            module_type,
            phase,
            record_key: cache_key,
        };
        let Some(req) = self.import_cached(req)? else {
            return Ok(Value::UNDEFINED);
        };
        let Some(req) = self.import_root_namespace(req)? else {
            return Ok(Value::UNDEFINED);
        };
        let Some(req) = self.import_deferred_javascript(req)? else {
            return Ok(Value::UNDEFINED);
        };
        let Some(req) = self.import_deferred_synthetic(req)? else {
            return Ok(Value::UNDEFINED);
        };
        let Some(req) = self.import_evaluated_javascript(req)? else {
            return Ok(Value::UNDEFINED);
        };
        self.evaluate_synthetic_dynamic_import(
            req.p,
            &req.module,
            req.module_type,
            req.phase,
            req.record_key,
            req.promise,
        )?;
        Ok(Value::UNDEFINED)
    }

    /// Settles the import from the module record's outcome when there is one; `None` when the
    /// import is finished, else the request goes on.
    fn import_cached<'a>(
        &mut self,
        req: ImportRequest<'a>,
    ) -> Result<Option<ImportRequest<'a>>, JsError> {
        let Some(outcome) = self
            .realm
            .promise
            .modules
            .get(&req.record_key)
            .map(|record| record.outcome)
        else {
            return Ok(Some(req));
        };
        self.settle_cached_import(req, outcome)
    }

    /// The cached-outcome arms of an import: each either finishes it or lets it go on.
    fn settle_cached_import<'a>(
        &mut self,
        req: ImportRequest<'a>,
        outcome: ModuleOutcome,
    ) -> Result<Option<ImportRequest<'a>>, JsError> {
        match outcome {
            ModuleOutcome::Evaluated(namespace) => {
                self.settle_evaluated_import(&req, namespace).map(|()| None)
            }
            ModuleOutcome::Deferred(namespace)
                if req.phase == crate::bytecode::ModuleRequestPhase::Defer =>
            {
                self.promise_resolve_value(req.p, req.promise, namespace)?;
                Ok(None)
            }
            ModuleOutcome::Deferred(namespace) => {
                let namespace = self.evaluate_deferred_module_namespace(req.p, namespace)?;
                self.promise_resolve_value(req.p, req.promise, namespace)?;
                Ok(None)
            }
            ModuleOutcome::Errored(reason) => {
                self.settle_errored_import(&req, reason).map(|()| None)
            }
            ModuleOutcome::Pending(ModulePhase::Loading)
                if req.module_type == "javascript"
                    && req.phase == crate::bytecode::ModuleRequestPhase::Evaluation =>
            {
                self.queue_dynamic_import_job(
                    req.record_key,
                    req.module,
                    req.promise,
                    req.module_type,
                );
                Ok(None)
            }
            ModuleOutcome::Pending(ModulePhase::Instantiated) => Ok(Some(req)),
            ModuleOutcome::Pending(_) => {
                let joined = self
                    .realm
                    .promise
                    .modules
                    .get_mut(&req.record_key)
                    .expect("module record found above")
                    .add_waiter(req.promise);
                debug_assert!(joined);
                Ok(None)
            }
        }
    }

    /// An import of a module that already evaluated: a deferred request gets its deferred namespace.
    fn settle_evaluated_import(
        &mut self,
        req: &ImportRequest<'_>,
        namespace: Value,
    ) -> Result<(), JsError> {
        let namespace = if req.phase == crate::bytecode::ModuleRequestPhase::Defer {
            if req.module_type == "javascript" {
                self.cached_deferred_javascript_namespace(req.p, &req.record_key, &req.module)?
            } else {
                self.deferred_synthetic_module_namespace(req.p, &req.module, req.module_type)?
            }
        } else {
            namespace
        };
        self.promise_resolve_value(req.p, req.promise, namespace)?;
        Ok(())
    }

    /// An import of a module that failed: a deferred JavaScript request gets its namespace
    /// (which reports the failure on use), any other request is rejected.
    fn settle_errored_import(
        &mut self,
        req: &ImportRequest<'_>,
        reason: Value,
    ) -> Result<(), JsError> {
        if req.phase == crate::bytecode::ModuleRequestPhase::Defer
            && req.module_type == "javascript"
        {
            let namespace = self
                .realm
                .promise
                .modules
                .get(&req.record_key)
                .and_then(ModuleRecord::deferred_namespace);
            let namespace = match namespace {
                Some(namespace) => namespace,
                None => {
                    let namespace = self.deferred_module_namespace(req.p, &req.module)?;
                    self.realm
                        .promise
                        .modules
                        .get_mut(&req.record_key)
                        .expect("module record found above")
                        .cache_deferred_namespace(namespace);
                    namespace
                }
            };
            self.promise_resolve_value(req.p, req.promise, namespace)?;
        } else {
            self.promise_settle(req.p, req.promise, PromiseState::Rejected, reason)?;
        }
        Ok(())
    }

    /// A module already in the root position of a graph: its namespace settles the import.
    fn import_root_namespace<'a>(
        &mut self,
        req: ImportRequest<'a>,
    ) -> Result<Option<ImportRequest<'a>>, JsError> {
        if let Some(namespace) = self.root_module_namespace(req.p, &req.module)? {
            self.realm.promise.modules.insert(
                req.record_key,
                ModuleRecord::evaluating_root(namespace, req.promise),
            );
            return Ok(None);
        }
        Ok(Some(req))
    }

    /// A deferred JavaScript import: the module's asynchronous dependencies run first, and the
    /// namespace settles the import once the entry needs no top-level await.
    fn import_deferred_javascript<'a>(
        &mut self,
        req: ImportRequest<'a>,
    ) -> Result<Option<ImportRequest<'a>>, JsError> {
        if req.module_type != "javascript"
            || req.phase != crate::bytecode::ModuleRequestPhase::Defer
        {
            return Ok(Some(req));
        }
        let mut seen = FxHashSet::default();
        let mut asynchronous = Vec::new();
        self.gather_async_transitive_dependencies(
            req.p,
            &req.module,
            &mut seen,
            &mut asynchronous,
        )?;
        if asynchronous.is_empty() {
            self.settle_deferred_import(req)?;
            return Ok(None);
        }
        let mut active = ModuleEvaluationStack::default();
        for dependency in asynchronous {
            self.evaluate_static_module_source(req.p, dependency, &mut active)?;
        }
        let entry_has_tla = self
            .static_module_plan(&req.module)
            .is_some_and(|plan| plan.has_top_level_await);
        if !entry_has_tla {
            self.settle_deferred_import(req)?;
            return Ok(None);
        }
        if let Some(ModuleOutcome::Evaluated(namespace)) = self
            .realm
            .promise
            .modules
            .get(&req.record_key)
            .map(|record| record.outcome)
        {
            self.promise_resolve_value(req.p, req.promise, namespace)?;
            return Ok(None);
        }
        Ok(Some(req))
    }

    /// Records the deferred namespace of a JavaScript module and settles the import with it.
    fn settle_deferred_import(&mut self, req: ImportRequest<'_>) -> Result<(), JsError> {
        let namespace = self.deferred_module_namespace(req.p, &req.module)?;
        self.realm
            .promise
            .modules
            .insert(req.record_key, ModuleRecord::deferred(namespace));
        self.promise_resolve_value(req.p, req.promise, namespace)?;
        Ok(())
    }

    /// A deferred import of a synthetic (non-JavaScript) module: its deferred namespace settles it.
    fn import_deferred_synthetic<'a>(
        &mut self,
        req: ImportRequest<'a>,
    ) -> Result<Option<ImportRequest<'a>>, JsError> {
        if req.module_type == "javascript"
            || req.phase != crate::bytecode::ModuleRequestPhase::Defer
        {
            return Ok(Some(req));
        }
        let namespace =
            self.deferred_synthetic_module_namespace(req.p, &req.module, req.module_type)?;
        self.promise_resolve_value(req.p, req.promise, namespace)?;
        Ok(None)
    }

    /// An evaluating JavaScript import: the module runs now and the import settles from its record.
    fn import_evaluated_javascript<'a>(
        &mut self,
        req: ImportRequest<'a>,
    ) -> Result<Option<ImportRequest<'a>>, JsError> {
        if req.module_type != "javascript"
            || req.phase != crate::bytecode::ModuleRequestPhase::Evaluation
        {
            return Ok(Some(req));
        }
        let mut active = ModuleEvaluationStack::default();
        let (evaluation, _) = self.in_dependency_batch(|vm| {
            vm.evaluate_static_module_source(req.p, req.module.clone(), &mut active)
        });
        evaluation?;
        let outcome = self
            .realm
            .promise
            .modules
            .get(&req.record_key)
            .map(|record| record.outcome);
        self.settle_evaluation_outcome(&req, outcome)?;
        Ok(None)
    }

    /// Settles an evaluating import by the record's outcome after its module ran.
    fn settle_evaluation_outcome(
        &mut self,
        req: &ImportRequest<'_>,
        outcome: Option<ModuleOutcome>,
    ) -> Result<(), JsError> {
        match outcome {
            Some(ModuleOutcome::Evaluated(namespace)) => {
                self.promise_resolve_value(req.p, req.promise, namespace)?;
            }
            Some(ModuleOutcome::Errored(reason)) => {
                self.promise_settle(req.p, req.promise, PromiseState::Rejected, reason)?;
            }
            Some(ModuleOutcome::Pending(_)) => {
                let joined = self
                    .realm
                    .promise
                    .modules
                    .get_mut(&req.record_key)
                    .expect("module record found above")
                    .add_waiter(req.promise);
                debug_assert!(joined);
            }
            Some(ModuleOutcome::Deferred(_)) | None => {
                return Err(self.type_error(
                    req.p,
                    "dynamic module evaluation did not create a module record".into(),
                ));
            }
        }
        Ok(())
    }

    fn evaluate_synthetic_dynamic_import(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        module_type: &str,
        phase: crate::bytecode::ModuleRequestPhase,
        cache_key: String,
        promise: Value,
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
            Err(error) => self.fail_synthetic_dynamic_import(p, &cache_key, error)?,
        }
        Ok(())
    }

    /// Fails a synthetic dynamic import's record and rejects every waiter on it.
    fn fail_synthetic_dynamic_import(
        &mut self,
        p: &ResidualProgram,
        cache_key: &str,
        error: JsError,
    ) -> Result<(), JsError> {
        let reason = self.thrown_value_for(p, error);
        let waiters = self
            .realm
            .promise
            .modules
            .get_mut(cache_key)
            .expect("module record inserted above")
            .fail(reason)
            .expect("module record is pending");
        for waiter in waiters {
            self.promise_settle(p, waiter, PromiseState::Rejected, reason)?;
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
            .push(DynamicImportJob {
                cache_key,
                module,
                promise,
                realm: self.realm.globals,
                module_type: (module_type != JAVASCRIPT_MODULE_TYPE)
                    .then(|| module_type.to_owned()),
            });
    }

    #[quench_macros::test_visible]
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
        let roots: Vec<_> = jobs.iter().flat_map(DynamicImportJob::roots).collect();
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
            && let Some(reason) = self.errored_async_cycle_root(&job.cache_key)
        {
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
            self.evaluate_synthetic_dynamic_import(
                p,
                &job.module,
                module_type,
                crate::bytecode::ModuleRequestPhase::Evaluation,
                job.cache_key,
                job.promise,
            )?;
            return Ok(());
        }
        self.evaluate_static_dynamic_import_job(p, job)
    }

    /// A JavaScript import job: its module evaluates, then the waiter settles from the record.
    fn evaluate_static_dynamic_import_job(
        &mut self,
        p: &ResidualProgram,
        job: DynamicImportJob,
    ) -> Result<(), JsError> {
        let mut active = ModuleEvaluationStack::default();
        // An import starts evaluation; it cannot drain jobs waiting for its own
        // top-level await before the requesting promise has joined the record.
        let (evaluation, _) = self
            .in_dependency_batch(|vm| vm.evaluate_static_module_source(p, job.module, &mut active));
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
            ModuleOutcome::Evaluated(namespace) => {
                self.promise_resolve_value(p, promise, namespace)?
            }
            ModuleOutcome::Errored(reason) => {
                self.promise_settle(p, promise, PromiseState::Rejected, reason)?
            }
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
            if let Some(value) = self.dynamic_import_type_attribute(p, attributes, key)? {
                module_type = Some(value);
            }
        }
        Ok(module_type)
    }

    /// The `type` attribute named by one own key of the attributes object, when that key is
    /// an enumerable `type` string; `None` for keys that name no module type.
    fn dynamic_import_type_attribute(
        &mut self,
        p: &ResidualProgram,
        attributes: Value,
        key: Value,
    ) -> Result<Option<String>, JsError> {
        let key_name = match self.heap.get(key) {
            _ if let Some(value) = self.heap.string(key) => Some(value.host_string().to_owned()),
            _ if self.heap.is_symbol(key) => return Ok(None),
            _ => return Err(JsError("invalid import attribute key".into())),
        };
        let descriptor = self.object_get_own_property_descriptor(p, &[attributes, key])?;
        if descriptor.is_undefined() {
            return Ok(None);
        }
        let enumerable_atom = self.intern_atom("enumerable");
        let enumerable = self.get_property(p, descriptor, enumerable_atom)?;
        if !self.truthy(enumerable) {
            return Ok(None);
        }
        let value = self.get_index(p, attributes, key)?;
        if !self.heap.is_string(value) {
            return Err(
                self.type_error(p, "dynamic import attribute values must be strings".into())
            );
        }
        if key_name.as_deref() == Some("type")
            && let Some(value) = self.heap.string(value)
        {
            return Ok(Some(value.host_string().to_owned()));
        }
        Ok(None)
    }
}
