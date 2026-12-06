//! Dynamic `import()`: its options, its job queue and the settling of each waiter.

use super::*;

#[path = "dynamic_import/deferred.rs"]
mod deferred;
#[path = "dynamic_import/jobs.rs"]
mod jobs;
#[path = "dynamic_import/options.rs"]
mod options;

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
            if let Err(error) = self.core.host.validate_module_type(&module, module_type) {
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
        self.run_import_request(req)?;
        Ok(Value::UNDEFINED)
    }

    /// The stages of an import that the module record does not settle at once: each stage
    /// either finishes the request or passes it on, and the last one evaluates the synthetic module.
    fn run_import_request(&mut self, req: ImportRequest<'_>) -> Result<(), JsError> {
        let Some(req) = self.import_cached(req)? else {
            return Ok(());
        };
        let Some(req) = self.import_root_namespace(req)? else {
            return Ok(());
        };
        let Some(req) = self.import_deferred_javascript(req)? else {
            return Ok(());
        };
        let Some(req) = self.import_deferred_synthetic(req)? else {
            return Ok(());
        };
        let Some(req) = self.import_evaluated_javascript(req)? else {
            return Ok(());
        };
        self.evaluate_synthetic_dynamic_import(
            req.p,
            &req.module,
            req.module_type,
            req.phase,
            req.record_key,
            req.promise,
        )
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
            ModuleOutcome::Deferred(namespace) => {
                self.settle_deferred_record(&req, namespace).map(|()| None)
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
                self.join_module_waiter(&req.record_key, req.promise);
                Ok(None)
            }
        }
    }

    /// Adds `promise` as a waiter on the module record `key`, which the caller found pending.
    fn join_module_waiter(&mut self, key: &str, promise: Value) {
        let joined = self
            .realm
            .promise
            .modules
            .get_mut(key)
            .expect("module record found above")
            .add_waiter(promise);
        debug_assert!(joined);
    }

    /// An import of a module whose record holds a deferred namespace: a deferred request settles
    /// with that namespace, any other request with the namespace it evaluates to.
    fn settle_deferred_record(
        &mut self,
        req: &ImportRequest<'_>,
        namespace: Value,
    ) -> Result<(), JsError> {
        let namespace = if req.phase == crate::bytecode::ModuleRequestPhase::Defer {
            namespace
        } else {
            self.evaluate_deferred_module_namespace(req.p, namespace)?
        };
        self.promise_resolve_value(req.p, req.promise, namespace)?;
        Ok(())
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
                    self.core
                        .realm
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
            self.core.realm.promise.modules.insert(
                req.record_key,
                ModuleRecord::evaluating_root(namespace, req.promise),
            );
            return Ok(None);
        }
        Ok(Some(req))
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
                self.join_module_waiter(&req.record_key, req.promise)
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
        self.core
            .realm
            .promise
            .modules
            .insert(cache_key.clone(), record);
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
        self.core
            .realm
            .promise
            .dynamic_import_jobs
            .push(DynamicImportJob {
                cache_key,
                module,
                promise,
                realm: self.core.realm.globals,
                module_type: (module_type != JAVASCRIPT_MODULE_TYPE)
                    .then(|| module_type.to_owned()),
            });
    }
}
