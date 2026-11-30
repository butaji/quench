//! Static module programs: analysis, plans, early errors, kept programs and the jobs that evaluate them.

use super::*;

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
    pub(in crate::vm) fn static_module_analysis(&mut self, module: &ModuleSource) -> Rc<crate::compile::StaticModuleAnalysis> {
        let (source, name) = (module.source.as_ref(), module.name.as_str());
        let program = self.realm.promise.modules.get(&module_cache_key(name, "javascript"))
            .and_then(|record| record.program)
            .and_then(|id| self.programs.get(id))
            .filter(|program| program.source_text().is_some_and(|text| crate::Engine::compiled_module_text_is(text, source)));
        let host = &mut *self.host;
        crate::Engine::static_module_analysis_with(source, name, module.typescript, |analyze| {
            // Derive the loader's memoized view from its admitted compiler result.
            if let Some(program) = program {
                return crate::compile::StaticModuleAnalysis {
                    early_error: None,
                    plan: Some(crate::compile::StaticModulePlan {
                        link_plan: program.module_link_plan.clone(),
                        requests: program.module_requests.clone(),
                        has_top_level_await: program.function(0).is_async,
                    }),
                };
            }
            let parts = [STATIC_MODULE_ANALYSIS_GOAL, module.compilation_goal(), source];
            if let Some(analysis) = host
                .kept_compiled_program(name, &parts)
                .and_then(|bytes| crate::bytecode::decode_static_module_analysis((*bytes).as_ref()).ok())
            {
                return analysis;
            }
            let analysis = analyze();
            host.keep_compiled_program(name, &parts, &crate::bytecode::encode_static_module_analysis(&analysis));
            analysis
        })
    }

    pub(in crate::vm) fn static_module_plan(&mut self, module: &ModuleSource) -> Option<crate::compile::StaticModulePlan> {
        self.static_module_analysis(module).plan.clone()
    }

    pub(in crate::vm) fn static_module_early_error(&mut self, module: &ModuleSource) -> Option<String> {
        self.static_module_analysis(module).early_error.clone()
    }

    /// A static module's program kept by the host's compile cache
    /// (`Host::kept_compiled_program`) for its exact text: compiled as this VM specializes,
    /// after its early errors were ruled out, so neither repeats.
    fn kept_static_module_program(&mut self, module: &ModuleSource) -> Option<ResidualProgram> {
        let bytes = self.host.kept_compiled_program(
            &module.name,
            &[self.specialization_part(), module.compilation_goal(), &module.source],
        )?;
        let text = crate::bytecode::SourceText::Shared(module.source.clone());
        let specialized = self.specialized;
        self.decode_cached_program(bytes, text, 0, &module.name, specialized).ok()
    }

    /// Offers the host the compiled program of a static module (`kept_static_module_program`),
    /// before its store releases its records, which encoding would compile again.
    fn keep_static_module_program(&mut self, module: &ModuleSource, residual: &ResidualProgram) {
        if let Some(bytes) = self.encode_cached_program(residual) {
            self.host
                .keep_compiled_program(&module.name, &[self.specialization_part(), module.compilation_goal(), &module.source], &bytes);
        }
    }

    pub(in crate::vm) fn collect_static_module_programs(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        precompiled: Option<ProgramId>,
        graph: &mut Vec<(ModuleSource, ProgramId)>,
    ) -> Result<(), JsError> {
        let key = module_cache_key(&module.name, "javascript");
        let existing = self.realm.promise.modules.get(&key);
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
            None => self.kept_native_module_program(module)
                .inspect_err(|_| self.record_native_execution_rejection())?,
        };
        let _stack =
            quench_stack::StackGuard::enter().map_err(|crate::stack::StackExhausted| self.stack_exhaustion_error())?;
        let program = match precompiled {
            Some(program) => program,
            None if let Some(program) = self.kept_static_module_program(module) => self
                .store_module_program(program)
                .ok_or_else(|| self.type_error(p, "module program store is full".into()))?,
            None => {
                self.require_source_compilation(p)?;
                // A typed module is analyzed first: its analysis checks the tree before admission,
                // which the compilation's checks do not (`Engine::admit_typescript`).
                if module.typescript
                    && let Some(message) = self.static_module_early_error(module)
                {
                    return self.syntax_error_result(p, &message).map(|_| ());
                }
                // Compiled first otherwise: a module that compiles has no early error, as its
                // compilation checks every body alone. Only one that does not is analyzed
                // (`static_module_early_error`), which reports its early error as a load always has,
                // and else its compilation failure.
                let residual = match crate::Engine::specialize_module_with_atom_prefix(
                    &module.source,
                    &module.name,
                    module.typescript,
                    &*self,
                    self.released_records(true),
                ) {
                    Ok(residual) => residual,
                    Err(diagnostics) => {
                        if let Some(message) = self.static_module_early_error(module) {
                            return self
                                .syntax_error_result(p, &message)
                                .map(|_| ());
                        }
                        return Err(if diagnostics
                            .iter()
                            .any(crate::compile::Diagnostic::is_stack_exhausted)
                        {
                            self.stack_exhaustion_error()
                        } else {
                            self.type_error(
                                p,
                                format!("dynamic module compilation failed: {diagnostics:?}"),
                            )
                        });
                    }
                };
                // Encoded with this VM's atoms, which storing it then finds interned.
                let residual = self.intern_program_atoms(residual);
                self.keep_static_module_program(module, &residual);
                self
                    .store_module_program(residual)
                    .ok_or_else(|| self.type_error(p, "module program store is full".into()))?
            }
        };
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
        self.realm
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
        if self
            .realm
            .promise
            .modules
            .get(&cache_key)
            .is_none_or(|record| record.phase() == ModulePhase::Loading)
        {
            self.realm
                .promise
                .modules
                .entry(cache_key.clone())
                .or_insert_with(ModuleRecord::loading_static);
            if let Err(error) = self.instantiate_static_module_graph(p, &module, None) {
                return self.reject_module_instantiation(p, &cache_key, error);
            }
        }
        let resuming_waiting = matches!(
            self.realm
                .promise
                .modules
                .get(&cache_key)
                .map(|record| record.outcome),
            Some(ModuleOutcome::Pending(ModulePhase::WaitingForDependencies))
        );
        match self
            .realm
            .promise
            .modules
            .get(&cache_key)
            .map(|record| record.outcome)
        {
            Some(ModuleOutcome::Evaluated(_)) => return Ok(()),
            Some(ModuleOutcome::Pending(ModulePhase::Linking | ModulePhase::Instantiated)) => {
                self.realm
                    .promise
                    .modules
                    .get_mut(&cache_key)
                    .unwrap()
                    .begin_evaluation();
            }

            Some(ModuleOutcome::Pending(ModulePhase::WaitingForDependencies)) => {
                if self.static_module_has_pending_dependencies(p, &module)? {
                    return Ok(());
                }
                if !self
                    .realm
                    .promise
                    .modules
                    .get_mut(&cache_key)
                    .is_some_and(ModuleRecord::begin_after_dependencies)
                {
                    return Ok(());
                }
            }
            Some(ModuleOutcome::Pending(_)) => return Ok(()),
            Some(ModuleOutcome::Deferred(namespace)) => {
                self.evaluate_deferred_module_namespace(p, namespace)?;
                return Ok(());
            }
            Some(ModuleOutcome::Errored(reason)) => {
                return Err(JsError::thrown(
                    reason,
                    "static module evaluation failed".into(),
                ));
            }
            None => {}
        }
        if let Some(message) = self.static_module_early_error(&module) {
            return self
                .syntax_error_result(p, &message)
                .map(|_| ());
        }
        let Some(plan) = self.static_module_plan(&module) else {
            return Err(self.type_error(p, "static module metadata is unavailable".into()));
        };
        if !resuming_waiting && !self.realm.promise.modules.contains_key(&cache_key) {
            self.realm
                .promise
                .modules
                .insert(cache_key.clone(), ModuleRecord::evaluating_static());
        }
        active.enter(identity.clone());
        let result = self.evaluate_static_module_body(p, &module, &plan, active);
        active.leave(&identity);
        match result {
            Ok(Some(namespace)) => self.settle_static_module(p, &cache_key, Ok(namespace)),
            Ok(None) => {
                let waiting = self
                    .realm
                    .promise
                    .modules
                    .get_mut(&cache_key)
                    .is_some_and(ModuleRecord::wait_for_dependencies);
                if waiting {
                    self.realm.promise.waiting_static_modules.push(module);
                }
                Ok(())
            }
            Err(error) => self.settle_static_module(p, &cache_key, Err(error)),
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
            let Some(environment) = self.programs.module_environment(program) else {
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
            self.heap.property_set(namespace, property, value);
            self.invalidate_method_caches_for_atom(atom);
        }
        Ok(())
    }

    pub(in crate::vm) fn advance_static_module_jobs(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.settle_pending_async_modules(p)?;
        let waiting = std::mem::take(&mut self.realm.promise.waiting_static_modules);
        for module in waiting {
            if self.static_module_has_pending_dependencies(p, &module)? {
                self.realm.promise.waiting_static_modules.push(module);
                continue;
            }
            let cache_key = module_cache_key(&module.name, "javascript");
            let Some(record) = self.realm.promise.modules.get(&cache_key) else {
                continue;
            };
            if record.phase() != ModulePhase::WaitingForDependencies {
                continue;
            }
            let mut active = ModuleEvaluationStack::default();
            let (result, _) = self.in_dependency_batch(|vm| vm.evaluate_static_module_source(p, module, &mut active));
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
