//! Script evaluation: embedding evaluation.

use super::*;

impl Vm {
    #[cfg(test)]
    pub(crate) fn evaluate_embedding_specialized_script(
        &mut self,
        source: &str,
        name: &str,
    ) -> Result<Value, JsError> {
        self.evaluate_embedding_specialized_script_with_origin(source, name, None)
    }

    pub(crate) fn evaluate_embedding_specialized_script_with_origin(
        &mut self,
        source: &str,
        name: &str,
        origin: Option<(u32, u32)>,
    ) -> Result<Value, JsError> {
        let prepared = self.prepare_embedding_specialized_script(source, name, origin)?;
        self.evaluate_embedding_prepared_script(&prepared)
    }

    pub(crate) fn evaluate_embedding_typescript_script_with_origin(
        &mut self,
        source: &str,
        name: &str,
        origin: Option<(u32, u32)>,
        keep_records: bool,
    ) -> Result<Value, JsError> {
        let prepared = self.prepare_embedding_specialized_script_retaining(
            source,
            name,
            origin,
            None,
            keep_records,
            true,
            None,
        )?;
        self.evaluate_embedding_prepared_script(&prepared)
    }

    /// `evaluate_embedding_specialized_script_with_origin` for a program whose functions keep
    /// their compiled records instead of compiling again on first call: an application's
    /// entry, whose own functions mostly run.
    pub(crate) fn evaluate_embedding_entry_script_with_origin(
        &mut self,
        source: &str,
        name: &str,
        origin: Option<(u32, u32)>,
    ) -> Result<Value, JsError> {
        let prepared = self.prepare_embedding_specialized_script_retaining(
            source, name, origin, None, true, false, None,
        )?;
        self.evaluate_embedding_prepared_script(&prepared)
    }

    #[quench_macros::test_visible]
    pub(crate) fn evaluate_embedding_compiled_script(
        &mut self,
        script: &crate::CompiledScript,
    ) -> Result<Value, JsError> {
        let context = self.embedding_program()?;
        if !self.compiled_script_is_current(script) {
            return Err(self.type_error(
                &context,
                "compiled Script belongs to a different runtime state".into(),
            ));
        }
        let realm = self
            .heap
            .weak_handle(self.realm.globals)
            .expect("live realm global");
        let id = match self
            .programs
            .owned_script_instance(script.state.source, realm)
        {
            Some(id) => id,
            None => {
                let Some(id) = self.store_dynamic_program_shared(script.state.program.clone())
                else {
                    return Err(self.type_error(&context, "dynamic program store is full".into()));
                };
                self.programs
                    .bind_script_instance(script.state.source, realm, id);
                id
            }
        };
        self.declare_compiled_script_globals(&context, id)
            .and_then(|()| self.run_global_eval_program(&context, id))
    }

    #[cfg(feature = "native-execution")]
    pub fn evaluate_prepared_global_script(
        &mut self,
        prepared: &crate::PreparedScript,
    ) -> Result<Value, JsError> {
        let program = self.embedding_program()?;
        if !self.prepared_script_is_current(prepared) {
            return Err(self.type_error(
                &program,
                "prepared Script belongs to a different runtime state".into(),
            ));
        }
        let Some(program_id) = self.store_prepared_script(prepared)? else {
            return Err(self.type_error(&program, "global Script program store is full".into()));
        };
        self.run_global_script_program(program_id)
    }

    pub(crate) fn evaluate_embedding_prepared_script(
        &mut self,
        prepared: &crate::PreparedScript,
    ) -> Result<Value, JsError> {
        let program = self.embedding_program()?;
        if !self.prepared_script_is_current(prepared) {
            return Err(self.type_error(
                &program,
                "prepared Script belongs to a different runtime state".into(),
            ));
        }
        let Some(program_id) = self.store_prepared_script(prepared)? else {
            return Err(self.type_error(&program, "dynamic program store is full".into()));
        };
        self.run_global_eval_program(&program, program_id)
    }

    /// Evaluates host source as a global Script of the active realm.
    pub(crate) fn evaluate_embedding_global_script(
        &mut self,
        source: &str,
        name: &str,
    ) -> Result<Value, JsError> {
        let program = self.embedding_program()?;
        let direct_eval = std::mem::replace(&mut self.eval.direct, false);
        let result = self.eval_script_source(&program, source, name);
        self.eval.direct = direct_eval;
        result
    }

    /// Builds and evaluates a `ResidualProgram` whose atoms extend the active VM's atom table.
    pub(crate) fn build_embedding_residual_program<E>(
        &mut self,
        name: &str,
        build: impl FnOnce(&mut crate::ProgramBuilder<'_>) -> Result<(), E>,
    ) -> Result<Result<Value, E>, JsError> {
        let mut builder = crate::ProgramBuilder::with_atom_prefix(name, self);
        if let Err(err) = build(&mut builder) {
            return Ok(Err(err));
        }
        let program = builder.finish().map_err(JsError::validation)?;
        self.evaluate_embedding_residual_program(program).map(Ok)
    }

    /// Evaluates a precompiled `ResidualProgram` in the active realm without JS source parsing.
    pub(crate) fn evaluate_embedding_residual_program(
        &mut self,
        program: ResidualProgram,
    ) -> Result<Value, JsError> {
        program
            .validate_unless_proven()
            .map_err(JsError::validation)?;
        let context = self.embedding_program()?;
        let Some(program_id) = self.store_dynamic_program(program) else {
            return Err(self.type_error(&context, "dynamic program store is full".into()));
        };
        let direct_eval = std::mem::replace(&mut self.eval.direct, false);
        let result = self.run_global_eval_program(&context, program_id);
        self.eval.direct = direct_eval;
        result
    }
}
