//! Module evaluation: a JavaScript module's body, its requests and its locals, synchronously when the graph has no top-level await.

use super::*;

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
        let Some(record) = self.realm.promise.modules.get(key) else {
            return Ok(false);
        };
        let Some(program) = record
            .program
            .and_then(|program| self.programs.get(program))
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
            if request.phase == crate::bytecode::ModuleRequestPhase::Evaluation
                && request.module_type.as_deref().unwrap_or("javascript") == "javascript"
                && self.synchronous_graph_has_await(
                    &module_cache_key(dependency, "javascript"),
                    seen,
                )?
            {
                return Ok(true);
            }
        }
        Ok(false)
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
        match self
            .realm
            .promise
            .modules
            .get(&module_cache_key(&module.name, "javascript"))
            .map(|record| record.outcome)
        {
            Some(ModuleOutcome::Evaluated(_)) | Some(ModuleOutcome::Errored(_)) => return Ok(true),
            Some(ModuleOutcome::Pending(ModulePhase::Loading | ModulePhase::Linking | ModulePhase::Instantiated)) => {},
            Some(ModuleOutcome::Pending(_)) => return Ok(false),
            _ => {}
        }
        let Some(plan) = self.static_module_plan(module) else {
            return Ok(false);
        };
        if plan.has_top_level_await {
            return Ok(false);
        }
        for request in plan.requests {
            let dependency = self.resolve_module_request(p, &module.name, &request)?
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
        match crate::Engine::static_module_outcome(&module.source, &module.name) {
            Some(crate::compile::StaticModuleOutcome::Exports(exports)) => {
                let exports = exports
                    .into_iter()
                    .map(|(name, value)| (name, self.module_static_value(value)))
                    .collect();
                return self.module_namespace(exports);
            }
            Some(crate::compile::StaticModuleOutcome::Throw(reason)) => {
                return self.evaluate_static_module_throw(p, reason);
            }
            None => {}
        }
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
            let exports = self.evaluate_module_locals(p, module, exports, &mut active)?;
            return self.module_namespace_from_static(exports);
        }
        if module.name.ends_with(".json") {
            return Err(self.type_error(
                p,
                "JSON module import requires a json type attribute".into(),
            ));
        }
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

    pub(in crate::vm) fn evaluate_program_module_requests(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        if !p.is_module() {
            return Ok(());
        }
        let root = ModuleSource::text(p.source_name.clone(), "");
        let namespace = self.module_namespace(Vec::new())?;
        self.realm.promise.modules.insert(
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
        let pending_async_evaluation = self.realm.promise.modules.values().any(|record| {
            record.phase().awaits_async_evaluation()
        });
        if outermost && pending_async_evaluation {
            self.drain_jobs(p)?;
            self.advance_static_module_jobs(p)?;
        }
        let mut linking = ActiveModuleExports::default();
        let imports = self.resolve_module_import_values(
            p,
            p,
            &p.source_name,
            &p.module_imports,
            &mut linking,
        )?;
        self.programs.set_module_imports(ProgramId::MAIN, imports);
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
        }
        Ok(())
    }

    pub(in crate::vm) fn evaluate_module_locals(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        exports: Vec<(String, String)>,
        active: &mut ActiveModuleExports,
    ) -> Result<Vec<(String, StaticModuleValue)>, JsError> {
        let key = module_cache_key(&module.name, "javascript");
        let program_id = match self
            .realm
            .promise
            .modules
            .get(&key)
            .and_then(|record| record.program)
        {
            Some(program) => program,
            None => {
                self.require_source_compilation(p)?;
                let residual = crate::Engine::specialize_module_with_atom_prefix(
                    &module.source,
                    &module.name,
                    module.typescript,
                    &*self,
                    crate::compile::ReleasedRecords::Dropped,
                )
                .map_err(|diagnostics| {
                    if diagnostics
                        .iter()
                        .any(crate::compile::Diagnostic::is_stack_exhausted)
                    {
                        return self.stack_exhaustion_error();
                    }
                    self.type_error(
                        p,
                        format!("dynamic module compilation failed: {diagnostics:?}"),
                    )
                })?;
                let Some(program_id) = self.store_module_program(residual) else {
                    return Err(self.type_error(p, "module program store is full".into()));
                };
                program_id
            }
        };
        let residual = self
            .programs
            .get(program_id)
            .ok_or_else(|| self.type_error(p, "module program is unavailable".into()))?;
        let imports = self.resolve_module_import_values(
            p,
            &residual,
            &module.name,
            &residual.module_imports,
            active,
        )?;
        let mut source_import_values = FxHashMap::default();
        for import in residual
            .module_imports
            .iter()
            .filter(|import| import.phase == crate::bytecode::ModuleRequestPhase::Source)
        {
            let atom = residual
                .atoms
                .iter()
                .position(|name| name == import.local)
                .ok_or_else(|| self.type_error(p, "source import binding is unavailable".into()))?
                as u32;
            let slot = residual.function(0)
                .local_atoms
                .iter()
                .position(|candidate| *candidate == atom)
                .and_then(|slot| u16::try_from(slot).ok())
                .ok_or_else(|| self.type_error(p, "source import slot is unavailable".into()))?;
            let value = imports
                .iter()
                .find_map(
                    |(import_slot, import)| match (*import_slot == slot, import) {
                        (true, crate::vm::program_store::ModuleImport::Value(value)) => {
                            Some(*value)
                        }
                        (true, crate::vm::program_store::ModuleImport::Binding(_, _, _)) => None,
                        (false, _) => None,
                    },
                )
                .ok_or_else(|| self.type_error(p, "source import value is unavailable".into()))?;
            source_import_values.insert(import.local.clone(), value);
        }
        self.programs.set_module_imports(program_id, imports);
        let active_program = self.replace_active_program(program_id);
        let evaluated = (|| {
            let closure = self.closure(&residual, 0, Value::NULL)?;
            let evaluation = self.call_value(&residual, closure, Value::UNDEFINED, &[])?;
            if residual
                .functions
                .first()
                .is_some_and(|function| function.is_async)
            {
                let pending = self
                    .promise_record(evaluation)
                    .is_some_and(|record| record.state() == PromiseState::Pending);
                if pending && self.deferred_dependency_batch {
                    let key = module_cache_key(&module.name, "javascript");
                    let Some(module_record) = self.realm.promise.modules.get_mut(&key) else {
                        return Err(self.type_error(
                            p,
                            "module record disappeared during asynchronous evaluation".into(),
                        ));
                    };
                    module_record.track_evaluation_promise(evaluation);
                    self.watch_module_evaluation(evaluation);
                } else if pending {
                    self.drain_jobs_until_promise(&residual, evaluation)?;
                }
                let Some(record) = self.promise_record(evaluation).cloned() else {
                    return Err(
                        self.type_error(p, "module evaluation promise is unavailable".into())
                    );
                };
                match record.state() {
                    PromiseState::Fulfilled => {}
                    PromiseState::Rejected => {
                        return Err(JsError::thrown(
                            record.result(),
                            "module evaluation rejected".into(),
                        ));
                    }
                    PromiseState::Pending if self.deferred_dependency_batch => {}
                    PromiseState::Pending => {
                        return Err(self.type_error(
                            p,
                            "top-level await did not complete during module evaluation".into(),
                        ));
                    }
                }
            }
            let mut values = Vec::with_capacity(exports.len());
            for (local, exported) in exports {
                let atom = residual
                    .atoms
                    .iter()
                    .position(|name| name == local)
                    .ok_or_else(|| {
                        self.type_error(p, "module export binding is unavailable".into())
                    })? as u32;
                let hoisted_function = residual
                    .functions
                    .iter()
                    .enumerate()
                    .find(|(_, function)| {
                        let header = function.header();
                        header.parent == Some(0)
                            && header
                                .name
                                .is_some_and(|name| residual.atoms[name as usize] == local)
                    })
                    .and_then(|(id, _)| self.module_function(program_id, id as u32));
                let slot = residual.function(0)
                    .local_atoms
                    .iter()
                    .position(|candidate| *candidate == atom)
                    .and_then(|slot| u16::try_from(slot).ok())
                    .ok_or_else(|| {
                        self.type_error(p, "module export slot is unavailable".into())
                    })?;
                let value = match hoisted_function {
                    Some(value) => value,
                    None => {
                        let environment =
                            self.programs
                                .module_environment(program_id)
                                .ok_or_else(|| {
                                    self.type_error(p, "module environment is unavailable".into())
                                })?;
                        self.heap
                            .environment_slot(environment, slot as usize)
                            .ok_or_else(|| {
                                self.type_error(p, "module export slot is unavailable".into())
                            })?
                    }
                };
                let binding = match source_import_values.get(&local) {
                    Some(value) => StaticModuleValue::ModuleSource(*value),
                    None => StaticModuleValue::Binding {
                        program: program_id,
                        slot,
                        value,
                    },
                };
                values.push((exported, binding));
            }
            Ok(values)
        })();
        self.set_active_program(active_program);
        evaluated
    }
}
