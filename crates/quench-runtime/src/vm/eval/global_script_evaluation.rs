//! Script evaluation: global script evaluation.

use super::*;

#[path = "global_script_evaluation/eval_program.rs"]
mod eval_program;

impl Vm {
    #[quench_macros::test_visible]
    /// Evaluates `source` as a global Script of the active realm: its
    /// top-level lexical declarations join the realm's global lexical scope.
    pub(in crate::vm) fn eval_script_source(
        &mut self,
        p: &ResidualProgram,
        source: &str,
        source_name: &str,
    ) -> Result<Value, JsError> {
        #[cfg(feature = "native-execution")]
        if let Some(result) = self.eval_native_global_script(p, source, source_name) {
            return result;
        }
        self.require_source_compilation(p)?;
        if only_trivia(source) {
            return Ok(Value::UNDEFINED);
        }
        let residual = crate::Engine::specialize_script_with_atom_prefix(
            source,
            source_name,
            &*self,
            crate::compile::ReleasedRecords::Dropped,
        )
        .map_err(|diagnostics| self.compile_error(p, diagnostics, "invalid script source"))?;
        let Some(program_id) = self.store_dynamic_program(residual) else {
            return Err(self.type_error(p, "dynamic program store is full".into()));
        };
        self.run_global_script_program(program_id)
    }

    /// Runs `source` as a native global Script; `None` when the native tier has no program for it.
    #[cfg(feature = "native-execution")]
    fn eval_native_global_script(
        &mut self,
        p: &ResidualProgram,
        source: &str,
        source_name: &str,
    ) -> Option<Result<Value, JsError>> {
        let native = match self.resolve_native_program(
            crate::GLOBAL_SCRIPT_SOURCE_NAME,
            &[
                self.specialization_part(),
                crate::GLOBAL_SCRIPT_GOAL,
                source,
            ],
        ) {
            Ok(native) => native,
            Err(crate::NativeSourceError::Syntax(message)) => {
                return Some(self.syntax_error_result(p, &message));
            }
            Err(error) => return Some(Err(JsError::validation(error.to_string()))),
        }?;
        Some(self.run_native_global_script(p, native, source, source_name))
    }

    #[cfg(feature = "native-execution")]
    fn run_native_global_script(
        &mut self,
        p: &ResidualProgram,
        native: crate::NativeJsProgram,
        source: &str,
        source_name: &str,
    ) -> Result<Value, JsError> {
        if native.residual().kind != crate::bytecode::ProgramKind::Script {
            return Err(JsError::validation(
                "native global Script has a different parse goal".into(),
            ));
        }
        let mut prepared = self.prepare_native_script(native)?;
        if only_trivia(source) {
            return Ok(Value::UNDEFINED);
        }
        source_name.clone_into(&mut Rc::make_mut(&mut prepared.program).source_name);
        let Some(id) = self.store_prepared_script(&prepared)? else {
            return Err(self.type_error(p, "dynamic program store is full".into()));
        };
        self.run_global_script_program(id)
    }

    /// The SyntaxError that an eval or Script rejected with `message` throws.
    fn syntax_error(&mut self, p: &ResidualProgram, message: &str) -> JsError {
        self.syntax_error_result(p, message)
            .expect_err("syntax error results throw")
    }

    /// The error that a rejected compilation of eval or Script source throws: a stack
    /// exhaustion, or the SyntaxError of the first diagnostic (`fallback` when there is none).
    fn compile_error(
        &mut self,
        p: &ResidualProgram,
        diagnostics: Vec<crate::compile::Diagnostic>,
        fallback: &str,
    ) -> JsError {
        if diagnostics
            .iter()
            .any(crate::compile::Diagnostic::is_stack_exhausted)
        {
            return self.stack_exhaustion_error();
        }
        let message = diagnostics.first().map_or_else(
            || fallback.to_owned(),
            |diagnostic| diagnostic.syntax_message().to_owned(),
        );
        self.syntax_error(p, &message)
    }

    pub(super) fn run_global_script_program(
        &mut self,
        program_id: super::super::ProgramId,
    ) -> Result<Value, JsError> {
        let residual = self
            .programs
            .get(program_id)
            .ok_or_else(|| JsError::validation("global Script program is unavailable".into()))?;
        let eval_script_context =
            std::mem::replace(&mut self.program_state.eval_script_context, true);
        let active_program = self.replace_active_program(program_id);
        let result = (|| {
            self.instantiate_global_declarations(&residual)?;
            let root = self.closure(&residual, 0, Value::NULL)?;
            self.call_root(&residual, root, self.core.realm.globals)
        })();
        self.set_active_program(active_program);
        self.program_state.eval_script_context = eval_script_context;
        result
    }

    pub(in crate::vm) fn eval_global_script(
        &mut self,
        p: &ResidualProgram,
        source: &str,
        strict: bool,
    ) -> Result<Value, JsError> {
        let source_name = format!("<Eval:{}>", self.program_state.programs.len());
        self.eval_global_script_named(p, source, strict, &source_name)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn eval_global_script_named(
        &mut self,
        p: &ResidualProgram,
        source: &str,
        strict: bool,
        source_name: &str,
    ) -> Result<Value, JsError> {
        self.eval_global_script_with_cache(p, source, strict, source_name, None, None)
    }

    pub(super) fn eval_global_script_with_cache(
        &mut self,
        p: &ResidualProgram,
        source: &str,
        strict: bool,
        source_name: &str,
        mut cache_source: Option<eval_source::EvalSource>,
        shared_text: Option<eval_source::SharedText>,
    ) -> Result<Value, JsError> {
        self.require_source_compilation(p)?;
        let mut facts = self.eval_caller_facts(p, source, strict, cache_source.as_ref())?;
        if let Some(program) = self.cached_eval_program(&facts, cache_source.as_ref()) {
            return self.run_global_eval_program(p, program);
        }
        if let Some(result) = self.run_cached_strict_direct_eval(p, &mut facts) {
            return result;
        }
        let mut residual = self.specialize_eval_source(
            p,
            source,
            source_name,
            strict,
            &facts,
            shared_text.as_ref(),
        )?;
        self.keep_eval_text(
            &mut residual,
            shared_text,
            facts.key.as_mut(),
            cache_source.as_mut(),
        );
        self.install_eval_program(p, source, residual, facts, cache_source)
    }

    /// The program that a cached eval of `facts`' text, or of the global eval `cache_source`, runs.
    fn cached_eval_program(
        &self,
        facts: &eval_source::CallerFacts,
        cache_source: Option<&eval_source::EvalSource>,
    ) -> Option<ProgramId> {
        match &facts.key {
            Some(key) => self.program_state.programs.cached_direct_eval(key),
            None => cache_source
                .and_then(|source| self.program_state.programs.cached_global_eval(source)),
        }
    }

    /// A strict direct eval of a text compiled before: a new program, its own Script with
    /// its own origin, over the earlier program's code (jsdom-d3-startup evaluates each
    /// 3.4 MB bundle text twice, inside a class method, so strict).
    fn run_cached_strict_direct_eval(
        &mut self,
        p: &ResidualProgram,
        facts: &mut eval_source::CallerFacts,
    ) -> Option<Result<Value, JsError>> {
        let code = self
            .programs
            .cached_strict_direct_eval_code(facts.key.as_ref()?)?;
        let key = facts.key.take().expect("checked above");
        let caller = key.caller.clone();
        let Some(program_id) = self.store_dynamic_program_shared(code) else {
            return Some(Err(
                self.type_error(p, "dynamic program store is full".into())
            ));
        };
        self.program_state
            .programs
            .cache_strict_direct_eval_code(key, program_id);
        Some(self.run_global_eval_instance(p, program_id, None, Some(caller)))
    }

    /// The residual program of the eval `source` compiled under the caller `facts`, which keeps
    /// the eval string's ASCII storage `shared_text` when that is the whole text.
    #[cfg_attr(not(feature = "jit"), allow(unused_variables))]
    fn specialize_eval_source(
        &mut self,
        p: &ResidualProgram,
        source: &str,
        source_name: &str,
        strict: bool,
        facts: &eval_source::CallerFacts,
        shared_text: Option<&eval_source::SharedText>,
    ) -> Result<ResidualProgram, JsError> {
        let provided_text = shared_text
            .and_then(eval_source::SharedText::whole_ascii)
            .map(crate::bytecode::SourceText::Local);
        #[cfg(feature = "jit")]
        let residual = crate::Engine::specialize_eval_with_context(
            source,
            source_name,
            &*self,
            strict,
            facts.context,
            &facts.private_names,
            &facts.annex_b_forbidden_names,
            provided_text,
        );
        // An execution-only build (no `jit`) compiles no source at run time.
        #[cfg(not(feature = "jit"))]
        let residual: Result<ResidualProgram, Vec<crate::compile::Diagnostic>> = Err(Vec::new());
        residual.map_err(|diagnostics| self.compile_error(p, diagnostics, "invalid eval source"))
    }

    /// Stores the compiled eval `residual` as a program, caches it where its text may serve a
    /// later eval, and runs it.
    fn install_eval_program(
        &mut self,
        p: &ResidualProgram,
        source: &str,
        residual: ResidualProgram,
        mut facts: eval_source::CallerFacts,
        cache_source: Option<eval_source::EvalSource>,
    ) -> Result<Value, JsError> {
        let cacheable = eval_source::is_cacheable(&residual, source);
        let strict_code_key = facts
            .key
            .as_ref()
            .filter(|_| eval_source::is_strict_code_cacheable(&residual))
            .cloned();
        let cache_source = cache_source.filter(|_| cacheable && facts.key.is_none());
        let direct_key = facts.key.take().filter(|_| cacheable);
        let caller = direct_key.as_ref().map(|key| key.caller.clone());
        let Some(program_id) = self.store_dynamic_program(residual) else {
            return Err(self.type_error(p, "dynamic program store is full".into()));
        };
        if let Some(key) = direct_key {
            self.program_state
                .programs
                .cache_direct_eval(key, program_id);
        }
        if let Some(key) = strict_code_key {
            self.program_state
                .programs
                .cache_strict_direct_eval_code(key, program_id);
        }
        self.run_global_eval_instance(p, program_id, cache_source, caller)
    }

    /// Install the caller/source identity once for either a compiled or native
    /// eval instance, then enter the same global declaration/evaluation path.
    pub(super) fn run_global_eval_instance(
        &mut self,
        p: &ResidualProgram,
        program_id: ProgramId,
        cache_source: Option<eval_source::EvalSource>,
        caller: Option<eval_source::EvalCaller>,
    ) -> Result<Value, JsError> {
        let caller = match caller {
            Some(caller) => caller,
            None => self.eval_caller_identity(p)?,
        };
        self.program_state.programs.set_origin(
            program_id,
            super::super::program_store::CompilationOrigin::Eval {
                caller: Some(caller.origin),
            },
        );
        // Eval code belongs to its caller's Script or Module (PerformEval).
        self.program_state
            .programs
            .set_script_or_module(program_id, caller.script_or_module);
        if let Some(source) = cache_source {
            self.program_state
                .programs
                .cache_global_eval(source, program_id);
        }
        self.run_global_eval_program(p, program_id)
    }

    pub(super) fn running_global_code(&self) -> bool {
        self.eval_caller().is_some_and(|caller| {
            caller.function() == super::super::ROOT_FUNCTION_ID
                && self
                    .program_state
                    .programs
                    .declares_global_variables(caller.program())
        })
    }

    pub(super) fn check_global_eval_declaration(
        &mut self,
        p: &ResidualProgram,
        globals: Value,
        name: &str,
        function: bool,
    ) -> Result<(), JsError> {
        let atom = self.intern_atom(name);
        if self.own_property(globals, atom).is_none() {
            if self
                .object_data(globals)
                .is_some_and(|object| !object.is_extensible())
            {
                return Err(self.type_error(p, format!("cannot define global {name}")));
            }
            return Ok(());
        }
        let Some(attributes) =
            self.property_attributes(globals, crate::vm::property_key::PropertyKey::string(atom))
        else {
            return Ok(());
        };
        if function && !attributes.permits_global_function_declaration() {
            return Err(self.type_error(p, format!("cannot redefine global {name}")));
        }
        Ok(())
    }

    pub(in crate::vm) fn syntax_error_result(
        &mut self,
        p: &ResidualProgram,
        message: &str,
    ) -> Result<Value, JsError> {
        let text = self.core.heap.alloc_string(message.into());
        let error = self.construct_error_native(p, Native::SyntaxError, &[text])?;
        Err(JsError::thrown(error, format!("SyntaxError: {message}")))
    }

    pub(super) fn define_global_eval_binding(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        let value_root = self.core.heap.root(value);
        let key = self.core.heap.alloc_string(self.atom_value(atom));
        let value = self.core.heap.root_value(value_root).unwrap();
        let result = self.define_property_or_throw(
            p,
            self.core.realm.globals,
            key,
            PropertyDescriptorRecord::data(value),
        );
        self.core.heap.release_root(value_root);
        result
    }
}
