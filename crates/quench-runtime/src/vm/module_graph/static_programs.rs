//! Static module programs: analysis, plans, early errors, kept programs and the jobs that evaluate them.

use super::*;

mod compile;

impl Vm {
    pub(in crate::vm) fn evaluate_static_module_request(
        &mut self,
        p: &ResidualProgram,
        request: &crate::bytecode::ModuleRequest,
        module: ModuleSource,
        active: &mut ModuleEvaluationStack,
    ) -> Result<(), JsError> {
        match request.module_type.as_deref().unwrap_or("javascript") {
            "javascript" => self.evaluate_static_module_source(p, module, active),
            module_type @ ("json" | "text" | "bytes") => {
                self.evaluate_static_synthetic_module(p, &module, module_type)?;
                Ok(())
            }
            _ => Err(self.type_error(p, "unsupported static module type attribute".into())),
        }
    }

    /// `Engine::static_module_analysis` of a module, kept across runs in the host's compile
    /// cache for its exact text, as its compiled program is: a process otherwise parses every
    /// static module it links once more than it compiles it.
    pub(in crate::vm) fn static_module_analysis(
        &mut self,
        module: &ModuleSource,
    ) -> Rc<crate::compile::StaticModuleAnalysis> {
        let (source, name) = (module.source.as_ref(), module.name.as_str());
        let program = self
            .realm
            .promise
            .modules
            .get(&module_cache_key(name, "javascript"))
            .and_then(|record| record.program)
            .and_then(|id| self.program_state.programs.get(id))
            .filter(|program| {
                program
                    .source_text()
                    .is_some_and(|text| crate::Engine::compiled_module_text_is(text, source))
            });
        let host = &mut *self.core.host;
        crate::Engine::static_module_analysis_with(source, name, module.typescript, |analyze| {
            if let Some(program) = program {
                return admitted_static_module_analysis(&program);
            }
            let parts = [
                STATIC_MODULE_ANALYSIS_GOAL,
                module.compilation_goal(),
                source,
            ];
            host_compiled_static_module_analysis(host, name, &parts, analyze)
        })
    }

    pub(in crate::vm) fn static_module_plan(
        &mut self,
        module: &ModuleSource,
    ) -> Option<crate::compile::StaticModulePlan> {
        self.static_module_analysis(module).plan.clone()
    }

    pub(in crate::vm) fn static_module_early_error(
        &mut self,
        module: &ModuleSource,
    ) -> Option<String> {
        self.static_module_analysis(module).early_error.clone()
    }

    pub(in crate::vm) fn collect_static_module_programs(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        precompiled: Option<ProgramId>,
        graph: &mut Vec<(ModuleSource, ProgramId)>,
    ) -> Result<(), JsError> {
        let key = module_cache_key(&module.name, "javascript");
        let existing = self.core.realm.promise.modules.get(&key);
        if existing.is_some_and(|record| {
            matches!(
                record.outcome,
                ModuleOutcome::Evaluated(_)
                    | ModuleOutcome::Deferred(_)
                    | ModuleOutcome::Errored(_)
            ) || record.program.is_some_and(|program| {
                record.phase() != ModulePhase::Loading
                    || graph.iter().any(|(_, visited)| *visited == program)
            })
        }) {
            return Ok(());
        }
        let precompiled = precompiled.or_else(|| existing.and_then(|record| record.program));
        #[cfg(feature = "native-execution")]
        let precompiled = match precompiled {
            Some(program) => Some(program),
            None => self
                .kept_native_module_program(module)
                .inspect_err(|_| self.record_native_execution_rejection())?,
        };
        let _stack = quench_stack::StackGuard::enter()
            .map_err(|crate::stack::StackExhausted| self.stack_exhaustion_error())?;
        let Some(program) = self.static_module_program(p, module, precompiled)? else {
            return Ok(());
        };
        let residual = self.instantiate_static_module(p, module, key, program, graph)?;
        self.link_static_module_requests(p, module, &residual, graph)
    }

    /// Records a static module's program and namespace, instantiates its environment, and adds it
    /// to the graph. Returns the program.
    fn instantiate_static_module(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        key: String,
        program: ProgramId,
        graph: &mut Vec<(ModuleSource, ProgramId)>,
    ) -> Result<Rc<ResidualProgram>, JsError> {
        let residual = self
            .programs
            .get(program)
            .ok_or_else(|| self.type_error(p, "module program is unavailable".into()))?;
        self.instantiate_module_environment(&residual, program)?;
        let namespace = match self
            .realm
            .promise
            .modules
            .get(&key)
            .and_then(ModuleRecord::pending_namespace)
        {
            Some(namespace) => namespace,
            None => self.module_namespace(Vec::new())?,
        };
        let record = self
            .realm
            .promise
            .modules
            .entry(key)
            .or_insert_with(ModuleRecord::loading_static);
        record.program = Some(program);
        record.cache_pending_namespace(namespace);
        // Graph instantiation can allocate many environments before the first
        // guest instruction. The record and program store now own all roots.
        self.maybe_collect(p);
        graph.push((module.clone(), program));
        Ok(residual)
    }

    /// Resolves a loaded static module's requests, records their names on its record, and collects
    /// the programs of its evaluation requests.
    fn link_static_module_requests(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        residual: &ResidualProgram,
        graph: &mut Vec<(ModuleSource, ProgramId)>,
    ) -> Result<(), JsError> {
        let dependencies = residual
            .module_requests
            .iter()
            .map(|request| {
                self.resolve_module_request(p, &module.name, request)?
                    .ok_or_else(|| {
                        self.type_error(p, "static module request was not resolved".into())
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.core
            .realm
            .promise
            .modules
            .get_mut(&module_cache_key(&module.name, "javascript"))
            .expect("module program registered before resolution")
            .resolved_requests = dependencies
            .iter()
            .map(|dependency| dependency.name.clone())
            .collect();
        for (request, dependency) in residual.module_requests.iter().zip(dependencies) {
            if request.phase == crate::bytecode::ModuleRequestPhase::Evaluation
                && request.module_type.as_deref().unwrap_or("javascript") == "javascript"
            {
                self.collect_static_module_programs(p, &dependency, None, graph)?;
            }
        }
        Ok(())
    }

    pub(in crate::vm) fn evaluate_static_module_source(
        &mut self,
        p: &ResidualProgram,
        module: ModuleSource,
        active: &mut ModuleEvaluationStack,
    ) -> Result<(), JsError> {
        let identity = crate::module_identity::normalize(std::path::Path::new(&module.name));
        if active.contains(&identity) {
            return Ok(());
        }
        let cache_key = module_cache_key(&module.name, "javascript");
        if !self.load_static_module_for_evaluation(p, &module, &cache_key)? {
            return Ok(());
        }
        let resuming_waiting = self.static_module_resumes_waiting(&cache_key);
        if !self.static_module_begins_evaluation(p, &module, &cache_key)? {
            return Ok(());
        }
        if let Some(message) = self.static_module_early_error(&module) {
            return self.syntax_error_result(p, &message).map(|_| ());
        }
        let Some(plan) = self.static_module_plan(&module) else {
            return Err(self.type_error(p, "static module metadata is unavailable".into()));
        };
        if !resuming_waiting && !self.core.realm.promise.modules.contains_key(&cache_key) {
            self.core
                .realm
                .promise
                .modules
                .insert(cache_key.clone(), ModuleRecord::evaluating_static());
        }
        active.enter(identity.clone());
        let result = self.evaluate_static_module_body(p, &module, &plan, active);
        active.leave(&identity);
        self.settle_static_module_evaluation(p, module, &cache_key, result)
    }

    /// Instantiates a static module's graph when it has no record yet or its record is still
    /// loading. `false` when instantiation rejected the module, which is then the outcome.
    fn load_static_module_for_evaluation(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        cache_key: &String,
    ) -> Result<bool, JsError> {
        if self
            .realm
            .promise
            .modules
            .get(cache_key)
            .is_none_or(|record| record.phase() == ModulePhase::Loading)
        {
            self.core
                .realm
                .promise
                .modules
                .entry(cache_key.clone())
                .or_insert_with(ModuleRecord::loading_static);
            if let Err(error) = self.instantiate_static_module_graph(p, module, None) {
                return self
                    .reject_module_instantiation(p, cache_key, error)
                    .map(|()| false);
            }
        }
        Ok(true)
    }

    /// Whether a static module's record is waiting for its dependencies, so it resumes rather than
    /// starts.
    fn static_module_resumes_waiting(&self, cache_key: &String) -> bool {
        matches!(
            self.core
                .realm
                .promise
                .modules
                .get(cache_key)
                .map(|record| record.outcome),
            Some(ModuleOutcome::Pending(ModulePhase::WaitingForDependencies))
        )
    }

    /// Moves a static module's record toward evaluation; `false` when its state already settles it.
    fn static_module_begins_evaluation(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        cache_key: &String,
    ) -> Result<bool, JsError> {
        match self
            .realm
            .promise
            .modules
            .get(cache_key)
            .map(|record| record.outcome)
        {
            Some(ModuleOutcome::Pending(ModulePhase::Linking | ModulePhase::Instantiated)) => {
                self.core
                    .realm
                    .promise
                    .modules
                    .get_mut(cache_key)
                    .unwrap()
                    .begin_evaluation();
            }
            Some(ModuleOutcome::Pending(ModulePhase::WaitingForDependencies)) => {
                return self.resume_waiting_static_module(p, module, cache_key);
            }
            Some(ModuleOutcome::Evaluated(_) | ModuleOutcome::Pending(_)) => return Ok(false),
            Some(ModuleOutcome::Deferred(namespace)) => {
                self.evaluate_deferred_module_namespace(p, namespace)?;
                return Ok(false);
            }
            Some(ModuleOutcome::Errored(reason)) => {
                return Err(JsError::thrown(
                    reason,
                    "static module evaluation failed".into(),
                ));
            }
            None => {}
        }
        Ok(true)
    }

    /// Whether a static module waiting for its dependencies can resume now: none of them is still
    /// pending, and its record begins again.
    fn resume_waiting_static_module(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        cache_key: &String,
    ) -> Result<bool, JsError> {
        if self.static_module_has_pending_dependencies(p, module)? {
            return Ok(false);
        }
        Ok(self
            .realm
            .promise
            .modules
            .get_mut(cache_key)
            .is_some_and(ModuleRecord::begin_after_dependencies))
    }

    /// Settles a static module's evaluation: its namespace when it completed, else it waits for
    /// its dependencies (queued for a later pass), or it failed.
    fn settle_static_module_evaluation(
        &mut self,
        p: &ResidualProgram,
        module: ModuleSource,
        cache_key: &String,
        result: Result<Option<Value>, JsError>,
    ) -> Result<(), JsError> {
        match result {
            Ok(Some(namespace)) => self.settle_static_module(p, cache_key, Ok(namespace)),
            Ok(None) => {
                let waiting = self
                    .realm
                    .promise
                    .modules
                    .get_mut(cache_key)
                    .is_some_and(ModuleRecord::wait_for_dependencies);
                if waiting {
                    self.core.realm.promise.waiting_static_modules.push(module);
                }
                Ok(())
            }
            Err(error) => self.settle_static_module(p, cache_key, Err(error)),
        }
    }

    fn evaluate_static_module_body(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        plan: &crate::compile::StaticModulePlan,
        active: &mut ModuleEvaluationStack,
    ) -> Result<Option<Value>, JsError> {
        self.evaluate_module_requests(p, &module.name, &plan.requests, active)?;
        if self.static_module_has_pending_dependencies(p, module)? {
            return Ok(None);
        }
        self.evaluate_javascript_module_body(p, module).map(Some)
    }

    pub(in crate::vm) fn refresh_static_module_bindings(
        &mut self,
        p: &ResidualProgram,
        namespace: Value,
    ) -> Result<(), JsError> {
        let bindings = self
            .object_data(namespace)
            .map(|object| object.module_bindings().to_vec())
            .unwrap_or_default();
        for (atom, program, slot) in bindings {
            let Some(environment) = self.program_state.programs.module_environment(program) else {
                continue;
            };
            let value = self
                .heap
                .environment_slot(environment, usize::from(slot))
                .ok_or_else(|| self.type_error(p, "module export slot is unavailable".into()))?;
            let property = self
                .object_data(namespace)
                .and_then(|object| self.shape_slot(object.shape(), atom))
                .ok_or_else(|| {
                    self.type_error(p, "module export property is unavailable".into())
                })?;
            self.core.heap.property_set(namespace, property, value);
            self.invalidate_method_caches_for_atom(atom);
        }
        Ok(())
    }

    pub(in crate::vm) fn advance_static_module_jobs(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.settle_pending_async_modules(p)?;
        let waiting = std::mem::take(&mut self.core.realm.promise.waiting_static_modules);
        for module in waiting {
            if self.static_module_has_pending_dependencies(p, &module)? {
                self.core.realm.promise.waiting_static_modules.push(module);
                continue;
            }
            let cache_key = module_cache_key(&module.name, "javascript");
            let Some(record) = self.core.realm.promise.modules.get(&cache_key) else {
                continue;
            };
            if record.phase() != ModulePhase::WaitingForDependencies {
                continue;
            }
            let mut active = ModuleEvaluationStack::default();
            let (result, _) = self
                .in_dependency_batch(|vm| vm.evaluate_static_module_source(p, module, &mut active));
            result?;
        }
        Ok(())
    }

    pub(in crate::vm) fn evaluate_static_module_throw(
        &mut self,
        p: &ResidualProgram,
        thrown: crate::compile::StaticModuleThrow,
    ) -> Result<Value, JsError> {
        let reason = match thrown {
            crate::compile::StaticModuleThrow::Value(value) => self.module_static_value(value),
            crate::compile::StaticModuleThrow::Error { name, message } => {
                let kind = match name.as_str() {
                    "EvalError" => Native::EvalError,
                    "RangeError" => Native::RangeError,
                    "ReferenceError" => Native::ReferenceError,
                    "SyntaxError" => Native::SyntaxError,
                    "TypeError" => Native::TypeError,
                    "URIError" => Native::URIError,
                    _ => Native::Error,
                };
                let arguments = message
                    .map(|message| self.module_static_value(message))
                    .into_iter()
                    .collect::<Vec<_>>();
                self.construct_error_native(p, kind, &arguments)?
            }
        };
        Err(JsError::thrown(reason, "module evaluation threw".into()))
    }
}

/// The loader's memoized view, derived from a compiler result the VM admitted.
fn admitted_static_module_analysis(
    program: &ResidualProgram,
) -> crate::compile::StaticModuleAnalysis {
    crate::compile::StaticModuleAnalysis {
        early_error: None,
        plan: Some(crate::compile::StaticModulePlan {
            link_plan: program.module_link_plan.clone(),
            requests: program.module_requests.clone(),
            has_top_level_await: program.function(0).is_async,
        }),
    }
}

/// A static module analysis the host's compile cache keeps under `parts`; a miss runs
/// `analyze` and keeps its result there.
fn host_compiled_static_module_analysis(
    host: &mut dyn crate::Host,
    name: &str,
    parts: &[&str],
    analyze: &dyn Fn() -> crate::compile::StaticModuleAnalysis,
) -> crate::compile::StaticModuleAnalysis {
    if let Some(analysis) = host
        .kept_compiled_program(name, parts)
        .and_then(|bytes| crate::bytecode::decode_static_module_analysis((*bytes).as_ref()).ok())
    {
        return analysis;
    }
    let analysis = analyze();
    host.keep_compiled_program(
        name,
        parts,
        &crate::bytecode::encode_static_module_analysis(&analysis),
    );
    analysis
}
