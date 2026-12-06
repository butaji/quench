//! Module evaluation: a JavaScript module's body, its requests and its locals, synchronously when the graph has no top-level await.

use super::*;

mod locals;

impl Vm {
    pub(in crate::vm) fn synchronous_graph_has_await(
        &self,
        key: &str,
        seen: &mut FxHashSet<String>,
    ) -> Result<bool, crate::stack::StackExhausted> {
        let _stack = quench_stack::StackGuard::enter()?;
        if !seen.insert(key.to_owned()) {
            return Ok(false);
        }
        let Some(record) = self.core.realm.promise.modules.get(key) else {
            return Ok(false);
        };
        let Some(program) = record
            .program
            .and_then(|program| self.program_state.programs.get(program))
        else {
            return Ok(false);
        };
        if program
            .functions
            .first()
            .is_some_and(|function| function.is_async)
        {
            return Ok(true);
        }
        for (request, dependency) in program
            .module_requests
            .iter()
            .zip(&record.resolved_requests)
        {
            if self.request_has_await(request, dependency, seen)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether one evaluated JavaScript request of a graph module leads to an await.
    fn request_has_await(
        &self,
        request: &crate::bytecode::ModuleRequest,
        dependency: &String,
        seen: &mut FxHashSet<String>,
    ) -> Result<bool, crate::stack::StackExhausted> {
        Ok(
            request.phase == crate::bytecode::ModuleRequestPhase::Evaluation
                && request.module_type.as_deref().unwrap_or("javascript") == "javascript"
                && self.synchronous_graph_has_await(
                    &module_cache_key(dependency, "javascript"),
                    seen,
                )?,
        )
    }

    pub(in crate::vm) fn evaluate_javascript_module(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Result<Value, JsError> {
        self.instantiate_static_module_graph(p, module, None)?;
        if let Some(message) = self.static_module_early_error(module) {
            return self.syntax_error_result(p, &message);
        }
        if let Some(plan) = self.static_module_plan(module) {
            let mut active = ModuleEvaluationStack::default();
            active.enter(crate::module_identity::normalize(std::path::Path::new(
                &module.name,
            )));
            self.evaluate_module_requests(p, &module.name, &plan.requests, &mut active)?;
        }
        self.evaluate_javascript_module_body(p, module)
    }

    /// The readiness the module's own record decides, when it decides one.
    fn ready_by_record(&self, module: &ModuleSource) -> Option<bool> {
        match self
            .realm
            .promise
            .modules
            .get(&module_cache_key(&module.name, "javascript"))
            .map(|record| record.outcome)
        {
            Some(ModuleOutcome::Evaluated(_)) | Some(ModuleOutcome::Errored(_)) => Some(true),
            Some(ModuleOutcome::Pending(
                ModulePhase::Loading | ModulePhase::Linking | ModulePhase::Instantiated,
            )) => None,
            Some(ModuleOutcome::Pending(_)) => Some(false),
            _ => None,
        }
    }

    pub(in crate::vm) fn ready_for_sync_execution(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        seen: &mut FxHashSet<ModuleIdentity>,
    ) -> Result<bool, JsError> {
        let identity = crate::module_identity::normalize(std::path::Path::new(&module.name));
        if !seen.insert(identity) {
            return Ok(true);
        }
        if let Some(verdict) = self.ready_by_record(module) {
            return Ok(verdict);
        }
        let Some(plan) = self.static_module_plan(module) else {
            return Ok(false);
        };
        if plan.has_top_level_await {
            return Ok(false);
        }
        for request in plan.requests {
            let dependency = self
                .resolve_module_request(p, &module.name, &request)?
                .ok_or_else(|| {
                    self.type_error(p, "static module request was not resolved".into())
                })?;
            if request.module_type.as_deref().unwrap_or("javascript") != "javascript" {
                continue;
            }
            if !self.ready_for_sync_execution(p, &dependency, seen)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(in crate::vm) fn evaluate_javascript_module_body(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Result<Value, JsError> {
        let key = module_cache_key(&module.name, "javascript");
        if let Some(namespace) = self
            .realm
            .promise
            .modules
            .get(&key)
            .and_then(|record| record.program.and_then(|_| record.pending_namespace()))
        {
            self.evaluate_module_locals(
                p,
                module,
                Vec::new(),
                &mut ActiveModuleExports::default(),
            )?;
            return Ok(namespace);
        }
        if let Some(result) = self.static_outcome_result(p, module) {
            return result;
        }
        if let Some(result) = self.local_export_result(p, module) {
            return result;
        }
        if module.name.ends_with(".json") {
            return Err(self.type_error(
                p,
                "JSON module import requires a json type attribute".into(),
            ));
        }
        self.linked_module_namespace(p, module)
    }

    /// The namespace or throw a module's static outcome gives, when the engine computed one.
    fn static_outcome_result(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Option<Result<Value, JsError>> {
        match crate::Engine::static_module_outcome(&module.source, &module.name) {
            Some(crate::compile::StaticModuleOutcome::Exports(exports)) => {
                let exports = exports
                    .into_iter()
                    .map(|(name, value)| (name, self.module_static_value(value)))
                    .collect();
                Some(self.module_namespace(exports))
            }
            Some(crate::compile::StaticModuleOutcome::Throw(reason)) => {
                Some(self.evaluate_static_module_throw(p, reason))
            }
            None => None,
        }
    }

    /// The namespace of a module whose exports are all local and reexport nothing: its locals
    /// are evaluated directly. `None` for any other module.
    fn local_export_result(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Option<Result<Value, JsError>> {
        if self.static_module_plan(module).is_some_and(|plan| {
            plan.link_plan
                .is_some_and(|link_plan| link_plan.reexports.is_empty())
        }) && let Some(exports) =
            crate::Engine::module_export_names(&module.source, &module.name)
        {
            let mut active = ActiveModuleExports::default();
            active.insert(
                crate::module_identity::normalize(std::path::Path::new(&module.name)),
                Vec::new(),
            );
            let exports = match self.evaluate_module_locals(p, module, exports, &mut active) {
                Ok(exports) => exports,
                Err(error) => return Some(Err(error)),
            };
            return Some(self.module_namespace_from_static(exports));
        }
        None
    }

    /// The namespace of a module through its static link graph.
    fn linked_module_namespace(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Result<Value, JsError> {
        let mut active = ActiveModuleExports::default();
        match self.resolve_static_module_graph(p, module.clone(), &mut active)? {
            StaticModuleGraph::Linked {
                exports,
                incomplete: false,
                ..
            } => self.module_namespace_from_static(exports),
            StaticModuleGraph::Linked {
                incomplete: true, ..
            }
            | StaticModuleGraph::LinkError => {
                self.syntax_error_result(p, "module export could not be resolved unambiguously")
            }
            StaticModuleGraph::Unsupported => {
                Err(self.type_error(p, "dynamic import module evaluation is unsupported".into()))
            }
        }
    }

    /// Once the main module's requests ran, the job queues drain while async evaluation is pending.
    fn drain_pending_main_evaluation(
        &mut self,
        p: &ResidualProgram,
        outermost: bool,
    ) -> Result<(), JsError> {
        let pending_async_evaluation = self
            .realm
            .promise
            .modules
            .values()
            .any(|record| record.phase().awaits_async_evaluation());
        if outermost && pending_async_evaluation {
            self.drain_jobs(p)?;
            self.advance_static_module_jobs(p)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn evaluate_program_module_requests(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        if !p.is_module() {
            return Ok(());
        }
        let root = ModuleSource::text(p.source_name.clone(), "");
        let namespace = self.module_namespace(Vec::new())?;
        self.core.realm.promise.modules.insert(
            module_cache_key(&p.source_name, "javascript"),
            ModuleRecord::evaluating_main(namespace),
        );
        self.instantiate_static_module_graph(p, &root, Some(ProgramId::MAIN))?;
        if p.module_requests.is_empty() {
            return Ok(());
        }
        let mut active = ModuleEvaluationStack::default();
        active.enter(crate::module_identity::normalize(std::path::Path::new(
            &p.source_name,
        )));
        let (requests, outermost) = self.in_dependency_batch(|vm| {
            vm.evaluate_module_requests(p, &p.source_name, &p.module_requests, &mut active)
        });
        requests?;
        self.advance_dynamic_import_jobs(p, false)?;
        self.drain_pending_main_evaluation(p, outermost)?;
        let mut linking = ActiveModuleExports::default();
        let imports = self.resolve_module_import_values(
            p,
            p,
            &p.source_name,
            &p.module_imports,
            &mut linking,
        )?;
        self.program_state
            .programs
            .set_module_imports(ProgramId::MAIN, imports);
        Ok(())
    }

    pub(in crate::vm) fn evaluate_module_requests(
        &mut self,
        p: &ResidualProgram,
        referrer: &str,
        requests: &[crate::bytecode::ModuleRequest],
        active: &mut ModuleEvaluationStack,
    ) -> Result<(), JsError> {
        // Resolve a module's complete request list before evaluating any
        // dependency. Resolution is a host phase; evaluating a dependency
        // while later requests are still unresolved can expose that
        // dependency's link error in place of the host's resolution error.
        let resolved = requests
            .iter()
            .map(|request| {
                self.resolve_module_request(p, referrer, request)?
                    .ok_or_else(|| {
                        self.type_error(p, "static module request was not resolved".into())
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Source bindings are linked before any dependency can execute.
        for (request, module) in requests.iter().zip(&resolved) {
            if request.phase == crate::bytecode::ModuleRequestPhase::Source {
                self.module_source_value(p, module)?;
            }
        }
        for (request, module) in requests.iter().zip(resolved) {
            self.evaluate_resolved_request(p, request, module, active)?;
        }
        Ok(())
    }

    /// One resolved request, by its phase: a dependency is evaluated, a deferred one is prepared,
    /// and a source request was linked before any dependency ran.
    fn evaluate_resolved_request(
        &mut self,
        p: &ResidualProgram,
        request: &crate::bytecode::ModuleRequest,
        module: ModuleSource,
        active: &mut ModuleEvaluationStack,
    ) -> Result<(), JsError> {
        match request.phase {
            crate::bytecode::ModuleRequestPhase::Evaluation => {
                let identity =
                    crate::module_identity::normalize(std::path::Path::new(&module.name));
                if let Some((root, cycle)) =
                    self.async_cycle_merge_for_dependency(&identity, active)
                {
                    self.merge_async_cycle_root(&root, &cycle);
                }
                self.evaluate_static_module_request(p, request, module, active)?;
            }
            crate::bytecode::ModuleRequestPhase::Defer => {
                self.prepare_deferred_module_request(
                    p,
                    module,
                    request.module_type.as_deref().unwrap_or("javascript"),
                )?;
            }
            crate::bytecode::ModuleRequestPhase::Source => {}
        }
        Ok(())
    }
}
