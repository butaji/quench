//! Module locals: a module body evaluated for its exported bindings, and the source imports it binds.

use super::*;

impl Vm {
    /// The program a module evaluates: the one it was stored under, else one compiled now.
    fn module_program_id(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Result<ProgramId, JsError> {
        let key = module_cache_key(&module.name, "javascript");
        let program_id = match self
            .realm
            .promise
            .modules
            .get(&key)
            .and_then(|record| record.program)
        {
            Some(program) => program,
            None => self.compile_module_program(p, module)?,
        };
        Ok(program_id)
    }

    /// Compiles a module that has no stored program and stores the result.
    fn compile_module_program(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Result<ProgramId, JsError> {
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
        Ok(program_id)
    }

    /// The value each source import binds, keyed by the local name it is imported under.
    fn source_import_values(
        &mut self,
        p: &ResidualProgram,
        residual: &ResidualProgram,
        imports: &[(u16, crate::vm::program_store::ModuleImport)],
    ) -> Result<FxHashMap<String, Value>, JsError> {
        let mut source_import_values = FxHashMap::default();
        for import in residual
            .module_imports
            .iter()
            .filter(|import| import.phase == crate::bytecode::ModuleRequestPhase::Source)
        {
            let value = self.source_import_value(p, residual, imports, import)?;
            source_import_values.insert(import.local.clone(), value);
        }
        Ok(source_import_values)
    }

    /// The value a source import binds: the import slot of its local name, which the module
    /// resolved to a value rather than a binding.
    fn source_import_value(
        &mut self,
        p: &ResidualProgram,
        residual: &ResidualProgram,
        imports: &[(u16, crate::vm::program_store::ModuleImport)],
        import: &crate::bytecode::ModuleImportBinding,
    ) -> Result<Value, JsError> {
        let atom = residual
            .atoms
            .iter()
            .position(|name| name == import.local)
            .ok_or_else(|| self.type_error(p, "source import binding is unavailable".into()))?
            as u32;
        let slot = residual
            .function(0)
            .local_atoms
            .iter()
            .position(|candidate| *candidate == atom)
            .and_then(|slot| u16::try_from(slot).ok())
            .ok_or_else(|| self.type_error(p, "source import slot is unavailable".into()))?;
        imports
            .iter()
            .find_map(
                |(import_slot, import)| match (*import_slot == slot, import) {
                    (true, crate::vm::program_store::ModuleImport::Value(value)) => Some(*value),
                    (true, crate::vm::program_store::ModuleImport::Binding(_, _, _)) => None,
                    (false, _) => None,
                },
            )
            .ok_or_else(|| self.type_error(p, "source import value is unavailable".into()))
    }

    /// A module body with top-level await: its evaluation promise is awaited, or tracked
    /// when the batch defers it.
    fn settle_async_module_evaluation(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        residual: &ResidualProgram,
        evaluation: Value,
    ) -> Result<(), JsError> {
        let pending = self
            .promise_record(evaluation)
            .is_some_and(|record| record.state() == PromiseState::Pending);
        self.track_or_drain_module_evaluation(p, module, residual, evaluation, pending)?;
        let Some(record) = self.promise_record(evaluation).cloned() else {
            return Err(self.type_error(p, "module evaluation promise is unavailable".into()));
        };
        match record.state() {
            PromiseState::Fulfilled => {}
            PromiseState::Rejected => {
                return Err(JsError::thrown(
                    record.result(),
                    "module evaluation rejected".into(),
                ));
            }
            PromiseState::Pending if self.program_state.deferred_dependency_batch => {}
            PromiseState::Pending => {
                return Err(self.type_error(
                    p,
                    "top-level await did not complete during module evaluation".into(),
                ));
            }
        }
        Ok(())
    }

    /// A pending top-level-await evaluation is tracked by its module when the batch defers it,
    /// and otherwise drained until its promise settles.
    fn track_or_drain_module_evaluation(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        residual: &ResidualProgram,
        evaluation: Value,
        pending: bool,
    ) -> Result<(), JsError> {
        if pending && self.program_state.deferred_dependency_batch {
            let key = module_cache_key(&module.name, "javascript");
            let Some(module_record) = self.core.realm.promise.modules.get_mut(&key) else {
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
        Ok(())
    }

    /// The binding a module export exposes: a hoisted function, the slot's value, or the
    /// source import it names.
    fn module_export_binding(
        &mut self,
        p: &ResidualProgram,
        program_id: ProgramId,
        residual: &ResidualProgram,
        source_import_values: &FxHashMap<String, Value>,
        local: String,
    ) -> Result<StaticModuleValue, JsError> {
        let atom = residual
            .atoms
            .iter()
            .position(|name| name == local)
            .ok_or_else(|| self.type_error(p, "module export binding is unavailable".into()))?
            as u32;
        let hoisted_function = self.hoisted_export_function(program_id, residual, &local);
        let slot = residual
            .function(0)
            .local_atoms
            .iter()
            .position(|candidate| *candidate == atom)
            .and_then(|slot| u16::try_from(slot).ok())
            .ok_or_else(|| self.type_error(p, "module export slot is unavailable".into()))?;
        let value = self.export_slot_value(p, program_id, slot, hoisted_function)?;
        let binding = match source_import_values.get(&local) {
            Some(value) => StaticModuleValue::ModuleSource(*value),
            None => StaticModuleValue::Binding {
                program: program_id,
                slot,
                value,
            },
        };
        Ok(binding)
    }

    /// The hoisted function a module export names, when the export names one.
    fn hoisted_export_function(
        &self,
        program_id: ProgramId,
        residual: &ResidualProgram,
        local: &String,
    ) -> Option<Value> {
        residual
            .functions
            .iter()
            .enumerate()
            .find(|(_, function)| {
                let header = function.header();
                header.parent == Some(0)
                    && header
                        .name
                        .is_some_and(|name| residual.atoms[name as usize] == *local)
            })
            .and_then(|(id, _)| self.module_function(program_id, id as u32))
    }

    /// The value an export's slot holds: its hoisted function when it has one, else the module
    /// environment's slot.
    fn export_slot_value(
        &mut self,
        p: &ResidualProgram,
        program_id: ProgramId,
        slot: u16,
        hoisted_function: Option<Value>,
    ) -> Result<Value, JsError> {
        match hoisted_function {
            Some(value) => Ok(value),
            None => {
                let environment = self
                    .program_state
                    .programs
                    .module_environment(program_id)
                    .ok_or_else(|| {
                        self.type_error(p, "module environment is unavailable".into())
                    })?;
                self.core
                    .heap
                    .environment_slot(environment, slot as usize)
                    .ok_or_else(|| self.type_error(p, "module export slot is unavailable".into()))
            }
        }
    }

    pub(in crate::vm) fn evaluate_module_locals(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        exports: Vec<(String, String)>,
        active: &mut ActiveModuleExports,
    ) -> Result<Vec<(String, StaticModuleValue)>, JsError> {
        let program_id = self.module_program_id(p, module)?;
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
        let source_import_values = self.source_import_values(p, &residual, &imports)?;
        self.program_state
            .programs
            .set_module_imports(program_id, imports);
        let active_program = self.replace_active_program(program_id);
        let evaluated = self.run_module_body(
            p,
            module,
            program_id,
            &residual,
            exports,
            &source_import_values,
        );
        self.set_active_program(active_program);
        evaluated
    }

    /// Runs a module body under its program and reads the bindings of its exports.
    fn run_module_body(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        program_id: ProgramId,
        residual: &ResidualProgram,
        exports: Vec<(String, String)>,
        source_import_values: &FxHashMap<String, Value>,
    ) -> Result<Vec<(String, StaticModuleValue)>, JsError> {
        let closure = self.closure(residual, 0, Value::NULL)?;
        let evaluation = self.call_value(residual, closure, Value::UNDEFINED, &[])?;
        if residual
            .functions
            .first()
            .is_some_and(|function| function.is_async)
        {
            self.settle_async_module_evaluation(p, module, residual, evaluation)?;
        }
        let mut values = Vec::with_capacity(exports.len());
        for (local, exported) in exports {
            let binding =
                self.module_export_binding(p, program_id, residual, source_import_values, local)?;
            values.push((exported, binding));
        }
        Ok(values)
    }
}
