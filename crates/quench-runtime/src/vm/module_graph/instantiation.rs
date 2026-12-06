//! Module instantiation: the main module's environment and static graph, and how its completion is reported.

use super::*;

impl Vm {
    pub(in crate::vm) fn finish_main_module(
        &mut self,
        p: &ResidualProgram,
        result: &Result<Value, JsError>,
    ) -> Result<(), JsError> {
        if !p.is_module() {
            return Ok(());
        }
        let key = module_cache_key(&p.source_name, "javascript");
        if !self.core.realm.promise.modules.contains_key(&key) {
            return Ok(());
        }
        match result {
            Ok(value)
                if p.functions
                    .first()
                    .is_some_and(|function| function.is_async) =>
            {
                self.finish_async_main_module(p, &key, *value)
            }
            Ok(_) => self.complete_main_module(p, &key),
            Err(error) => {
                let reason = error
                    .thrown_value()
                    .unwrap_or_else(|| self.core.heap.alloc(Cell::Error(error.to_string())));
                self.fail_main_module(p, &key, reason)
            }
        }
    }

    pub(in crate::vm) fn complete_main_module(
        &mut self,
        p: &ResidualProgram,
        key: &str,
    ) -> Result<(), JsError> {
        let Some((namespace, waiters)) = self
            .realm
            .promise
            .modules
            .get_mut(key)
            .and_then(ModuleRecord::evaluate_root)
        else {
            return Ok(());
        };
        for waiter in waiters {
            self.promise_resolve_value(p, waiter, namespace)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn fail_main_module(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        reason: Value,
    ) -> Result<(), JsError> {
        let waiters = self
            .realm
            .promise
            .modules
            .get_mut(key)
            .and_then(|record| record.fail(reason));
        if let Some(waiters) = waiters {
            for waiter in waiters {
                self.promise_settle(p, waiter, PromiseState::Rejected, reason)?;
            }
        }
        Ok(())
    }

    pub(in crate::vm) fn instantiate_main_module(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.instantiate_module_environment(p, ProgramId::MAIN)
    }

    /// The module environment: its slots, the lexical ones starting uninitialized, is allocated
    /// once and recorded for the program.
    fn alloc_module_environment(&mut self, program: ProgramId, slots: Vec<Value>) -> Value {
        let environment = self
            .heap
            .alloc_environment(
                Value::NULL,
                super::ROOT_FUNCTION_ID,
                slots.into(),
                crate::heap::EnvironmentScopeRef::new(crate::heap::EnvironmentScope {
                    program: Some(program.raw()),
                    root_eval_scope: false,
                    binding_site_pc: None,
                    dynamic_bindings: Vec::new().into(),
                    with_objects: Box::default(),
                }),
            )
            .0;
        self.program_state
            .programs
            .set_module_environment(program, environment);
        environment
    }

    /// The module-body functions that hoist to their binding slots: each one's closure is
    /// stored in its slot and recorded for the program.
    fn module_hoisted_functions(
        &self,
        p: &ResidualProgram,
        binding_slot: impl Fn(&Atom) -> Option<usize>,
    ) -> Vec<(usize, u32)> {
        // Each name's first function declared directly in the module body.
        let mut root_functions = FxHashMap::default();
        for (id, function) in p.functions.iter().enumerate().skip(1) {
            let header = function.header();
            if header.parent == Some(super::ROOT_FUNCTION_ID)
                && let Some(name) = header.name
            {
                root_functions.entry(name).or_insert(id as u32);
            }
        }
        p.module_link_plan
            .as_ref()
            .into_iter()
            .flat_map(|plan| plan.hoisted_functions.iter())
            .filter_map(|(binding, function_name)| {
                // Matched by atom id: the program's atoms are the VM's, so each name is hashed
                // once instead of every local's and function's text compared to it.
                let binding = self.lookup_atom(binding)?;
                let function_name = self.lookup_atom(function_name)?;
                let slot = binding_slot(&binding)?;
                Some((slot, *root_functions.get(&function_name)?))
            })
            .collect::<Vec<_>>()
    }

    /// Creates and stores the closure of each hoisted function in its binding slot.
    fn install_hoisted_functions(
        &mut self,
        p: &ResidualProgram,
        program: ProgramId,
        environment: Value,
        hoisted_functions: Vec<(usize, u32)>,
    ) -> Result<(), JsError> {
        for (slot, function) in hoisted_functions {
            let previous = self.replace_active_program(program);
            let closure = self.closure(p, function, environment);
            self.set_active_program(previous);
            let closure = closure?;
            self.record_module_function(program, function, closure);
            if let Some(binding) = self.core.heap.environment_slot_mut(environment, slot) {
                *binding = closure;
            }
        }
        Ok(())
    }

    pub(in crate::vm) fn instantiate_module_environment(
        &mut self,
        p: &ResidualProgram,
        program: ProgramId,
    ) -> Result<(), JsError> {
        if !p.is_module()
            || self
                .program_state
                .programs
                .module_environment(program)
                .is_some()
        {
            return Ok(());
        }
        let Some(root) = p.functions.first() else {
            return Ok(());
        };
        let local_slots = local_slots(root);
        let mut slots = vec![Value::UNDEFINED; root.local_atoms.len()];
        for atom in &root.lexical_atoms {
            if let Some(&slot) = local_slots.get(atom) {
                slots[slot] = Value::DELETED;
            }
        }
        let environment = self.alloc_module_environment(program, slots);

        let hoisted_functions =
            self.module_hoisted_functions(p, |atom| local_slots.get(atom).copied());
        self.install_hoisted_functions(p, program, environment, hoisted_functions)?;
        Ok(())
    }

    /// Allocate every reachable environment and namespace before linking imports.
    /// The temporary graph owns traversal order only; each ModuleRecord owns its
    /// program and namespace throughout linking, evaluation, and subsequent imports.
    /// Links each module's namespace from its static exports; `false` when an export cannot be
    /// resolved unambiguously, which leaves the graph empty.
    fn link_graph_namespaces(
        &mut self,
        p: &ResidualProgram,
        graph: &[(ModuleSource, ProgramId)],
    ) -> Result<bool, JsError> {
        let mut nodes = StaticModuleNodes::default();
        for (module, _) in graph {
            let Some(StaticModuleGraph::Linked {
                exports,
                incomplete: false,
                ..
            }) = self.resolve_static_module_plan_graph_with_nodes(p, module.clone(), &mut nodes)?
            else {
                self.syntax_error_result(p, "module export could not be resolved unambiguously")?;
                return Ok(false);
            };
            let linked = self.module_namespace_from_static(exports)?;
            let key = module_cache_key(&module.name, "javascript");
            let namespace = self
                .realm
                .promise
                .modules
                .get(&key)
                .and_then(ModuleRecord::pending_namespace)
                .ok_or_else(|| {
                    self.type_error(p, "module namespace is unavailable during linking".into())
                })?;
            self.copy_module_namespace(linked, namespace, p)?;
        }
        Ok(true)
    }

    /// Links one module's requests and its import values.
    fn link_graph_module(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        program: ProgramId,
    ) -> Result<(), JsError> {
        let residual = self
            .programs
            .get(program)
            .ok_or_else(|| self.type_error(p, "module program is unavailable".into()))?;
        for request in &residual.module_requests {
            let module_type = request.module_type.as_deref().unwrap_or("javascript");
            if request.phase == crate::bytecode::ModuleRequestPhase::Evaluation
                && module_type == "javascript"
            {
                continue;
            }
            let dependency = self
                .resolve_module_request(p, &module.name, request)?
                .ok_or_else(|| {
                    self.type_error(p, "static module request was not resolved".into())
                })?;
            match request.phase {
                crate::bytecode::ModuleRequestPhase::Source => {
                    self.module_source_value(p, &dependency)?;
                }
                crate::bytecode::ModuleRequestPhase::Defer => {
                    self.link_deferred_module_request(p, &dependency, module_type)?;
                }
                crate::bytecode::ModuleRequestPhase::Evaluation => {
                    self.evaluate_static_synthetic_module(p, &dependency, module_type)?;
                }
            }
        }
        self.link_module_imports(p, module, program, &residual)
    }

    /// Resolves a module's import bindings and stores them with its program.
    fn link_module_imports(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        program: ProgramId,
        residual: &ResidualProgram,
    ) -> Result<(), JsError> {
        let imports = self.resolve_module_import_values(
            p,
            residual,
            &module.name,
            &residual.module_imports,
            &mut ActiveModuleExports::default(),
        )?;
        self.program_state
            .programs
            .set_module_imports(program, imports);
        Ok(())
    }

    /// Marks each module of the graph as linking.
    fn begin_graph_linking(&mut self, graph: &[(ModuleSource, ProgramId)]) {
        for (module, _) in graph {
            let key = module_cache_key(&module.name, "javascript");
            if let Some(record) = self.core.realm.promise.modules.get_mut(&key) {
                record.begin_linking();
            }
        }
    }

    pub(in crate::vm) fn instantiate_static_module_graph(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        precompiled: Option<ProgramId>,
    ) -> Result<Vec<(ModuleSource, ProgramId)>, JsError> {
        let mut graph = Vec::new();
        self.collect_static_module_programs(p, module, precompiled, &mut graph)?;
        if !self.link_graph_namespaces(p, &graph)? {
            return Ok(Vec::new());
        }
        for (module, program) in &graph {
            self.link_graph_module(p, module, *program)?;
        }
        self.begin_graph_linking(&graph);
        Ok(graph)
    }
}
