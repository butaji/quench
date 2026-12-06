//! Asynchronous module evaluation: async cycles, waiting parents and the settling of async modules.

use super::*;

impl Vm {
    pub(crate) fn module_evaluation_pending(&self, p: &ResidualProgram) -> Result<bool, JsError> {
        if !p.is_module() {
            return Ok(false);
        }
        let key = module_cache_key(&p.source_name, "javascript");
        let record = self
            .realm
            .promise
            .modules
            .get(&key)
            .ok_or_else(|| JsError::validation("module evaluation has not started".into()))?;
        Ok(matches!(record.outcome, ModuleOutcome::Pending(_)))
    }

    pub(in crate::vm) fn finish_async_main_module(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        promise: Value,
    ) -> Result<(), JsError> {
        let Some(completion) = self.promise_record(promise).cloned() else {
            return Err(self.type_error(p, "module completion promise is unavailable".into()));
        };
        match completion.state() {
            PromiseState::Pending => {
                let Some(record) = self.core.realm.promise.modules.get_mut(key) else {
                    return Ok(());
                };
                let Some(namespace) = record.pending_namespace() else {
                    return Err(self.type_error(p, "main module namespace is unavailable".into()));
                };
                record.begin_async_evaluation(namespace)?;
                record.track_evaluation_promise(promise);
                self.watch_module_evaluation(promise);
                self.core
                    .realm
                    .promise
                    .async_module_order
                    .push_back(key.to_owned());
                Ok(())
            }
            PromiseState::Fulfilled => self.complete_main_module(p, key),
            PromiseState::Rejected => {
                self.fail_main_module(p, key, completion.result())?;
                Err(JsError::thrown(
                    completion.result(),
                    "main module evaluation rejected".into(),
                ))
            }
        }
    }

    pub(in crate::vm) fn gather_async_transitive_dependencies(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        seen: &mut FxHashSet<ModuleIdentity>,
        output: &mut Vec<ModuleSource>,
    ) -> Result<(), JsError> {
        let identity = crate::module_identity::normalize(std::path::Path::new(&module.name));
        if !seen.insert(identity) {
            return Ok(());
        }
        let key = module_cache_key(&module.name, "javascript");
        if self
            .core
            .realm
            .promise
            .modules
            .get(&key)
            .is_some_and(|record| {
                !matches!(
                    record.phase(),
                    ModulePhase::Loading | ModulePhase::Linking | ModulePhase::Deferred
                )
            })
        {
            return Ok(());
        }
        let Some(plan) = self.static_module_plan(module) else {
            return Err(self.type_error(p, "deferred module metadata is unavailable".into()));
        };
        if plan.has_top_level_await {
            output.push(module.clone());
            return Ok(());
        }
        for request in plan
            .requests
            .iter()
            .filter(|request| request.phase == crate::bytecode::ModuleRequestPhase::Evaluation)
        {
            let dependency = self.resolve_module_request(p, &module.name, request)?;
            let Some(dependency) = dependency else {
                return Err(self.type_error(p, "static module request was not resolved".into()));
            };
            self.gather_async_transitive_dependencies(p, &dependency, seen, output)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn errored_async_cycle_root(&self, cache_key: &str) -> Option<Value> {
        let cycle_root = self
            .realm
            .promise
            .modules
            .get(cache_key)?
            .async_cycle_root()?;
        let root_key = module_cache_key(&cycle_root.text(), "javascript");
        match self.core.realm.promise.modules.get(&root_key)?.outcome {
            ModuleOutcome::Errored(reason) => Some(reason),
            ModuleOutcome::Pending(_)
            | ModuleOutcome::Deferred(_)
            | ModuleOutcome::Evaluated(_) => None,
        }
    }

    pub(in crate::vm) fn async_cycle_merge_for_dependency(
        &self,
        dependency: &ModuleIdentity,
        active: &ModuleEvaluationStack,
    ) -> Option<(ModuleIdentity, Vec<ModuleIdentity>)> {
        if let Some(cycle) = active.cycle_to(dependency) {
            return Some((cycle.first()?.clone(), cycle.to_vec()));
        }
        let key = module_cache_key(&dependency.text(), "javascript");
        let dependency_root = self
            .realm
            .promise
            .modules
            .get(&key)?
            .async_cycle_root()?
            .clone();
        let start = active.members().iter().position(|member| {
            let key = module_cache_key(&member.text(), "javascript");
            self.core
                .realm
                .promise
                .modules
                .get(&key)
                .and_then(ModuleRecord::async_cycle_root)
                .is_some_and(|root| root == &dependency_root)
        })?;
        let cycle = active.members()[start..].to_vec();
        let extends_component = cycle.iter().any(|member| {
            let key = module_cache_key(&member.text(), "javascript");
            self.core
                .realm
                .promise
                .modules
                .get(&key)
                .and_then(ModuleRecord::async_cycle_root)
                .is_none_or(|root| root != &dependency_root)
        });
        extends_component.then_some((dependency_root, cycle))
    }

    pub(in crate::vm) fn merge_async_cycle_root(
        &mut self,
        root: &ModuleIdentity,
        cycle: &[ModuleIdentity],
    ) {
        let previous_roots = cycle
            .iter()
            .filter_map(|member| {
                let key = module_cache_key(&member.text(), "javascript");
                self.core
                    .realm
                    .promise
                    .modules
                    .get(&key)
                    .and_then(ModuleRecord::async_cycle_root)
                    .cloned()
            })
            .collect::<FxHashSet<_>>();
        let root = root.clone();
        for record in self.core.realm.promise.modules.values_mut() {
            if record
                .async_cycle_root()
                .is_some_and(|previous| previous_roots.contains(previous))
            {
                record.set_async_cycle_root(root.clone());
            }
        }
        for member in cycle {
            let key = module_cache_key(&member.text(), "javascript");
            if let Some(record) = self.core.realm.promise.modules.get_mut(&key) {
                record.set_async_cycle_root(root.clone());
            }
        }
    }

    pub(in crate::vm) fn settle_static_module(
        &mut self,
        p: &ResidualProgram,
        cache_key: &str,
        result: Result<Value, JsError>,
    ) -> Result<(), JsError> {
        let (state, value) = match result {
            Ok(namespace) => (PromiseState::Fulfilled, namespace),
            Err(error) => (
                PromiseState::Rejected,
                error
                    .thrown_value()
                    .unwrap_or_else(|| self.core.heap.alloc(Cell::Error(error.to_string()))),
            ),
        };
        if state == PromiseState::Fulfilled {
            self.refresh_static_module_bindings(p, value)?;
        }
        if state == PromiseState::Fulfilled && self.evaluation_promise_pending(cache_key) {
            return self.begin_async_module_evaluation(p, cache_key, value);
        }
        self.copy_fulfilled_deferred_namespace(p, cache_key, state, value)?;
        let Some(record) = self.core.realm.promise.modules.get_mut(cache_key) else {
            return Err(self.type_error(p, "module record disappeared during evaluation".into()));
        };
        let waiters = match state {
            PromiseState::Fulfilled => record.evaluate(value),
            PromiseState::Rejected => record.fail(value),
            PromiseState::Pending => None,
        };
        let Some(waiters) = waiters else {
            return Err(self.type_error(p, "module record was not evaluating".into()));
        };
        self.settle_module_waiters(p, cache_key, waiters, state, value)
    }

    /// Whether the module's evaluation promise is still pending, so it settles asynchronously.
    fn evaluation_promise_pending(&self, cache_key: &str) -> bool {
        self.core
            .realm
            .promise
            .modules
            .get(cache_key)
            .and_then(ModuleRecord::evaluation_promise)
            .is_some_and(|promise| {
                self.promise_record(promise)
                    .is_some_and(|record| record.state() == PromiseState::Pending)
            })
    }

    /// Records a module whose evaluation is still pending as an async evaluation, in order.
    fn begin_async_module_evaluation(
        &mut self,
        p: &ResidualProgram,
        cache_key: &str,
        value: Value,
    ) -> Result<(), JsError> {
        let Some(record) = self.core.realm.promise.modules.get_mut(cache_key) else {
            return Err(self.type_error(p, "module record disappeared during evaluation".into()));
        };
        record.begin_async_evaluation(value)?;
        self.core
            .realm
            .promise
            .async_module_order
            .push_back(cache_key.to_owned());
        Ok(())
    }

    /// A fulfilled module's deferred namespace takes the module's exports.
    fn copy_fulfilled_deferred_namespace(
        &mut self,
        p: &ResidualProgram,
        cache_key: &str,
        state: PromiseState,
        value: Value,
    ) -> Result<(), JsError> {
        let deferred_namespace = self
            .realm
            .promise
            .modules
            .get(cache_key)
            .and_then(ModuleRecord::deferred_namespace);
        if state == PromiseState::Fulfilled
            && let Some(namespace) = deferred_namespace
        {
            self.copy_module_namespace(value, namespace, p)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn settle_module_waiters(
        &mut self,
        p: &ResidualProgram,
        cache_key: &str,
        waiters: Vec<Value>,
        state: PromiseState,
        value: Value,
    ) -> Result<(), JsError> {
        self.with_call_roots(waiters.iter().copied().chain([value]), |vm| {
            let rejection_is_observed = state != PromiseState::Rejected
                || !waiters.is_empty()
                || vm.waiting_static_parent(p, cache_key)?;
            let outcome = match state {
                PromiseState::Fulfilled => ModuleOutcome::Evaluated(value),
                PromiseState::Rejected => ModuleOutcome::Errored(value),
                PromiseState::Pending => {
                    return Err(JsError::validation(
                        "pending module has no settlement".into(),
                    ));
                }
            };
            for &waiter in &waiters {
                vm.settle_dynamic_import_waiter(p, waiter, outcome)?;
            }
            if state == PromiseState::Rejected && !rejection_is_observed {
                return Err(JsError::thrown(
                    value,
                    "static module evaluation failed".into(),
                ));
            }
            Ok(())
        })
    }

    fn waiting_static_parent(
        &mut self,
        p: &ResidualProgram,
        dependency_key: &str,
    ) -> Result<bool, JsError> {
        let waiting = self.core.realm.promise.waiting_static_modules.clone();
        for parent in waiting {
            let Some(plan) = self.static_module_plan(&parent) else {
                return Err(self.type_error(p, "static module metadata is unavailable".into()));
            };
            for request in plan.requests.iter().filter(|request| {
                request.phase == crate::bytecode::ModuleRequestPhase::Evaluation
                    && request.module_type.as_deref().unwrap_or("javascript") == "javascript"
            }) {
                let dependency = self
                    .resolve_module_request(p, &parent.name, request)?
                    .ok_or_else(|| {
                        self.type_error(p, "static module request was not resolved".into())
                    })?;
                if module_cache_key(&dependency.name, "javascript") == dependency_key {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Static evaluation can advance after a Promise reaction. Dynamic loading
    /// waits for the agent checkpoint after the existing microtasks have drained.
    pub(in crate::vm) fn static_module_jobs_pending(&self) -> bool {
        let promise = &self.core.realm.promise;
        !promise.waiting_static_modules.is_empty() || promise.async_module_settled
    }

    /// Marks `promise` as one a module's async evaluation waits on; module advancement
    /// becomes due when it settles, or now if it already has.
    pub(in crate::vm) fn watch_module_evaluation(&mut self, promise: Value) {
        let settled = self.promise_record_mut(promise).is_none_or(|record| {
            record.module_evaluation = true;
            record.state() != PromiseState::Pending
        });
        self.core.realm.promise.async_module_settled |= settled;
    }

    /// Runs `f` as one batch of dependency evaluations: modules it evaluates leave their
    /// pending jobs to the outermost batch (`deferred_dependency_batch`). Whether this batch
    /// is the outermost comes back with `f`'s result.
    pub(in crate::vm) fn in_dependency_batch<R>(
        &mut self,
        f: impl FnOnce(&mut Self) -> R,
    ) -> (R, bool) {
        let outer = std::mem::replace(&mut self.program_state.deferred_dependency_batch, true);
        let result = f(self);
        self.program_state.deferred_dependency_batch = outer;
        (result, !outer)
    }

    /// Async-evaluating modules whose evaluation promise has settled: the ones module
    /// advancement completes, as (key, promise, namespace).
    fn settled_async_modules(&self) -> impl Iterator<Item = (&String, Value, Value)> + '_ {
        self.core
            .realm
            .promise
            .async_module_order
            .iter()
            .filter_map(|key| {
                let module = self.core.realm.promise.modules.get(key)?;
                if module.phase() != ModulePhase::EvaluatingAsync {
                    return None;
                }
                let promise = module.evaluation_promise()?;
                let settled = self
                    .promise_record(promise)
                    .is_some_and(|record| record.state() != PromiseState::Pending);
                settled.then_some((key, promise, module.pending_namespace()?))
            })
    }

    pub(in crate::vm) fn settle_pending_async_modules(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        if !std::mem::take(&mut self.core.realm.promise.async_module_settled) {
            return Ok(());
        }
        let completed = self.complete_settled_async_modules(p);
        // A failed completion leaves the rest due.
        self.core.realm.promise.async_module_settled |= completed.is_err();
        completed
    }

    fn complete_settled_async_modules(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        let settled = self
            .settled_async_modules()
            .map(|(key, promise, namespace)| (key.clone(), promise, namespace))
            .collect::<Vec<_>>();
        for (key, promise, namespace) in settled {
            let Some(record) = self.promise_record(promise).cloned() else {
                continue;
            };
            match record.state() {
                PromiseState::Pending => {}
                PromiseState::Fulfilled => self.settle_static_module(p, &key, Ok(namespace))?,
                PromiseState::Rejected => self.settle_static_module(
                    p,
                    &key,
                    Err(JsError::thrown(
                        record.result(),
                        "module evaluation rejected".into(),
                    )),
                )?,
            }
        }
        self.core.realm.promise.async_module_order.retain(|key| {
            self.core
                .realm
                .promise
                .modules
                .get(key)
                .is_some_and(|module| module.phase() == ModulePhase::EvaluatingAsync)
        });
        Ok(())
    }

    pub(in crate::vm) fn static_module_has_pending_dependencies(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Result<bool, JsError> {
        let Some(plan) = self.static_module_plan(module) else {
            return Err(self.type_error(p, "static module metadata is unavailable".into()));
        };
        for request in plan
            .requests
            .iter()
            .filter(|request| request.phase == crate::bytecode::ModuleRequestPhase::Evaluation)
        {
            if request.module_type.as_deref().unwrap_or("javascript") != "javascript" {
                continue;
            }
            let dependency = self
                .resolve_module_request(p, &module.name, request)?
                .ok_or_else(|| {
                    self.type_error(p, "static module request was not resolved".into())
                })?;
            if self.dependency_awaits_async_evaluation(module, &dependency) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether one evaluation dependency keeps its importer waiting on an async evaluation.
    fn dependency_awaits_async_evaluation(
        &self,
        module: &ModuleSource,
        dependency: &ModuleSource,
    ) -> bool {
        let dependency_key = module_cache_key(&dependency.name, "javascript");
        let module_identity = crate::module_identity::normalize(std::path::Path::new(&module.name));
        let dependency_state = self
            .realm
            .promise
            .modules
            .get(&dependency_key)
            .map(|record| (record.phase(), record.async_cycle_root().cloned()));
        let Some((phase, cycle_root)) = dependency_state else {
            return false;
        };
        if cycle_root.as_ref() == Some(&module_identity)
            && phase == ModulePhase::WaitingForDependencies
        {
            return false;
        }
        if phase.awaits_async_evaluation() {
            return true;
        }
        let cycle_root_phase = cycle_root
            .as_ref()
            .filter(|root| **root != module_identity)
            .and_then(|root| {
                self.core
                    .realm
                    .promise
                    .modules
                    .get(&module_cache_key(&root.text(), "javascript"))
            })
            .map(ModuleRecord::phase);
        matches!(
            cycle_root_phase,
            Some(ModulePhase::EvaluatingAsync | ModulePhase::WaitingForDependencies)
        )
    }
}
