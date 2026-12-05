//! Script evaluation: global script evaluation.

use super::*;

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
        {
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
                    return self.syntax_error_result(p, &message);
                }
                Err(error) => return Err(JsError::validation(error.to_string())),
            };
            if let Some(native) = native {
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
                return self.run_global_script_program(id);
            }
        }
        self.require_source_compilation(p)?;
        if only_trivia(source) {
            return Ok(Value::UNDEFINED);
        }
        let residual = match crate::Engine::specialize_script_with_atom_prefix(
            source,
            source_name,
            &*self,
            crate::compile::ReleasedRecords::Dropped,
        ) {
            Ok(residual) => residual,
            Err(diagnostics) => {
                if diagnostics
                    .iter()
                    .any(crate::compile::Diagnostic::is_stack_exhausted)
                {
                    return Err(self.stack_exhaustion_error());
                }
                let message = diagnostics.first().map_or_else(
                    || "invalid script source".to_owned(),
                    |diagnostic| diagnostic.syntax_message().to_owned(),
                );
                return self.syntax_error_result(p, &message);
            }
        };
        let Some(program_id) = self.store_dynamic_program(residual) else {
            return Err(self.type_error(p, "dynamic program store is full".into()));
        };
        self.run_global_script_program(program_id)
    }

    pub(super) fn run_global_script_program(
        &mut self,
        program_id: super::super::ProgramId,
    ) -> Result<Value, JsError> {
        let residual = self
            .programs
            .get(program_id)
            .ok_or_else(|| JsError::validation("global Script program is unavailable".into()))?;
        let eval_script_context = std::mem::replace(&mut self.eval_script_context, true);
        let active_program = self.replace_active_program(program_id);
        let result = (|| {
            self.instantiate_global_declarations(&residual)?;
            let root = self.closure(&residual, 0, Value::NULL)?;
            self.call_root(&residual, root, self.realm.globals)
        })();
        self.set_active_program(active_program);
        self.eval_script_context = eval_script_context;
        result
    }

    pub(in crate::vm) fn eval_global_script(
        &mut self,
        p: &ResidualProgram,
        source: &str,
        strict: bool,
    ) -> Result<Value, JsError> {
        let source_name = format!("<Eval:{}>", self.programs.len());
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
        #[cfg_attr(not(feature = "jit"), allow(unused_variables))] source_name: &str,
        mut cache_source: Option<eval_source::EvalSource>,
        shared_text: Option<eval_source::SharedText>,
    ) -> Result<Value, JsError> {
        self.require_source_compilation(p)?;
        let mut facts = self.eval_caller_facts(p, source, strict, cache_source.as_ref())?;
        let cached = match &facts.key {
            Some(key) => self.programs.cached_direct_eval(key),
            None => cache_source
                .as_ref()
                .and_then(|source| self.programs.cached_global_eval(source)),
        };
        if let Some(program) = cached {
            return self.run_global_eval_program(p, program);
        }
        // A strict direct eval of a text compiled before: a new program, its own Script with
        // its own origin, over the earlier program's code (jsdom-d3-startup evaluates each
        // 3.4 MB bundle text twice, inside a class method, so strict).
        if let Some(key) = &facts.key
            && let Some(code) = self.programs.cached_strict_direct_eval_code(key)
        {
            let key = facts.key.take().expect("checked above");
            let caller = key.caller.clone();
            let Some(program_id) = self.store_dynamic_program_shared(code) else {
                return Err(self.type_error(p, "dynamic program store is full".into()));
            };
            self.programs.cache_strict_direct_eval_code(key, program_id);
            return self.run_global_eval_instance(p, program_id, None, Some(caller));
        }
        // The eval string's own ASCII storage, which the program keeps when it compiled exactly
        // that text, so no copy of the text is made for it.
        #[cfg_attr(not(feature = "jit"), allow(unused_variables))]
        let provided_text = shared_text
            .as_ref()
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
        let residual: Result<crate::ResidualProgram, Vec<crate::compile::Diagnostic>> =
            Err(Vec::new());
        let mut residual = residual.map_err(|diagnostics| {
            if diagnostics
                .iter()
                .any(crate::compile::Diagnostic::is_stack_exhausted)
            {
                return self.stack_exhaustion_error();
            }
            let message = diagnostics.first().map_or_else(
                || "invalid eval source".to_owned(),
                |diagnostic| diagnostic.syntax_message().to_owned(),
            );
            self.syntax_error_result(p, &message)
                .expect_err("dynamic eval syntax errors must throw")
        })?;
        self.keep_eval_text(
            &mut residual,
            shared_text,
            facts.key.as_mut(),
            cache_source.as_mut(),
        );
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
            self.programs.cache_direct_eval(key, program_id);
        }
        if let Some(key) = strict_code_key {
            self.programs.cache_strict_direct_eval_code(key, program_id);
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
        self.programs.set_origin(
            program_id,
            super::super::program_store::CompilationOrigin::Eval {
                caller: Some(caller.origin),
            },
        );
        // Eval code belongs to its caller's Script or Module (PerformEval).
        self.programs
            .set_script_or_module(program_id, caller.script_or_module);
        if let Some(source) = cache_source {
            self.programs.cache_global_eval(source, program_id);
        }
        self.run_global_eval_program(p, program_id)
    }

    pub(super) fn running_global_code(&self) -> bool {
        self.eval_caller().is_some_and(|caller| {
            caller.function() == super::super::ROOT_FUNCTION_ID
                && self.programs.declares_global_variables(caller.program())
        })
    }

    pub(super) fn run_global_eval_program(
        &mut self,
        p: &ResidualProgram,
        program_id: super::super::ProgramId,
    ) -> Result<Value, JsError> {
        let class_initializer = self.direct_eval && self.in_class_initializer(p);
        let residual = self
            .programs
            .get(program_id)
            .ok_or_else(|| self.type_error(p, "dynamic program is unavailable".into()))?;
        let active_program = self.replace_active_program(program_id);
        let direct_eval = std::mem::replace(&mut self.direct_eval, false);
        if !direct_eval {
            self.programs.mark_global_scope(program_id);
        }
        let root_function = residual
            .function(super::super::ROOT_FUNCTION_ID as usize)
            .clone();
        let root_scope = self.running_global_code();
        let caller_scope = direct_eval && !root_scope && !root_function.strict;
        if direct_eval && !root_function.strict {
            // A sloppy direct eval declares its variables where its caller does,
            // so direct evals nested in it do too.
            if root_scope {
                self.programs.mark_global_variables(program_id);
            } else {
                self.programs.mark_caller_scope(program_id);
            }
        }
        let previous_eval_var_program = std::mem::replace(
            &mut self.direct_eval_var_program,
            caller_scope.then_some(program_id),
        );
        let result = (|| {
            if !root_function.strict {
                let global_function_atoms = residual
                    .function(super::super::ROOT_FUNCTION_ID as usize)
                    .global_function_atoms()
                    .to_vec();
                for atom in &global_function_atoms {
                    if (!caller_scope && self.realm.global_lexical_declarations.contains(atom))
                        || (direct_eval
                            && self
                                .direct_eval_binding(*atom)
                                .is_some_and(|binding| binding.conflicts_with_var()))
                    {
                        return self.syntax_error_result(
                            p,
                            "eval function declaration conflicts with lexical binding",
                        );
                    }
                    if caller_scope {
                        continue;
                    }
                    let globals = self.realm.globals;
                    let name = self.atom_name(*atom).to_owned();
                    self.check_global_eval_declaration(p, globals, &name, true)?;
                }
                for atom in residual
                    .function(super::super::ROOT_FUNCTION_ID as usize)
                    .global_var_atoms()
                    .iter()
                    .copied()
                {
                    if caller_scope
                        && self.parameter_eval
                        && self
                            .eval_caller_function(p)
                            .is_some_and(|function| function.parameter_atoms.contains(&atom))
                    {
                        return self.syntax_error_result(
                            p,
                            "eval var declaration conflicts with parameter binding",
                        );
                    }

                    if global_function_atoms.contains(&atom) {
                        continue;
                    }
                    if (!caller_scope && self.realm.global_lexical_declarations.contains(&atom))
                        || (direct_eval
                            && self
                                .direct_eval_binding(atom)
                                .is_some_and(|binding| binding.conflicts_with_var()))
                    {
                        return self.syntax_error_result(
                            p,
                            "eval var declaration conflicts with lexical binding",
                        );
                    }
                    if caller_scope {
                        continue;
                    }
                    let globals = self.realm.globals;
                    let name = self.atom_name(atom).to_owned();
                    self.check_global_eval_declaration(p, globals, &name, false)?;
                }
                if !caller_scope {
                    let globals = self.realm.globals;
                    for atom in &global_function_atoms {
                        let attributes =
                            self.property_attributes(globals, PropertyKey::string(*atom));
                        if attributes.is_some_and(|attributes| attributes.configurable) {
                            self.define_global_eval_binding(p, *atom, Value::UNDEFINED)?;
                        } else if self.own_property(globals, *atom).is_some() {
                            self.set_property_with_program(p, globals, *atom, Value::UNDEFINED)?;
                        } else {
                            self.define_global_eval_binding(p, *atom, Value::UNDEFINED)?;
                        }
                    }
                    for atom in root_function.global_var_atoms().iter().copied() {
                        if global_function_atoms.contains(&atom) {
                            continue;
                        }
                        if self.own_property(globals, atom).is_none() {
                            self.set_property_with_attributes(
                                globals,
                                atom,
                                Value::UNDEFINED,
                                PropertyAttributes {
                                    writable: true,
                                    enumerable: true,
                                    configurable: true,
                                    accessor: false,
                                    getter: None,
                                    setter: None,
                                },
                            )?;
                        }
                    }
                }
            }
            if caller_scope {
                self.prepare_direct_eval_var_bindings(root_function.global_var_atoms());
            }
            let parent = if direct_eval {
                match self.eval_owner() {
                    Some(owner) => self.capture_binding_environment(owner)?,
                    None => Value::NULL,
                }
            } else {
                Value::NULL
            };
            let parent = if direct_eval && (root_scope || class_initializer) {
                let dynamic_bindings = if class_initializer {
                    vec![
                        (self.runtime_atoms.new_target, Value::UNDEFINED),
                        (
                            self.runtime_atoms.lexical_this,
                            self.eval_caller()
                                .map_or(self.realm.globals, |caller| caller.this()),
                        ),
                    ]
                } else {
                    Vec::new()
                };
                self.heap
                    .alloc_environment(
                        parent,
                        u32::MAX,
                        Vec::<Value>::new().into_boxed_slice().into(),
                        crate::heap::EnvironmentScopeRef::new(crate::heap::EnvironmentScope {
                            program: None,
                            root_eval_scope: root_scope,
                            binding_site_pc: None,
                            dynamic_bindings: dynamic_bindings.into(),
                            with_objects: Box::default(),
                        }),
                    )
                    .0
            } else {
                parent
            };
            let this = if direct_eval {
                self.eval_caller()
                    .map_or(self.realm.globals, |caller| caller.this())
            } else {
                self.realm.globals
            };
            let callee = self.closure(&residual, super::super::ROOT_FUNCTION_ID, parent)?;
            self.call_eval_closure(&residual, callee, this, direct_eval)
        })();
        self.direct_eval_var_program = previous_eval_var_program;
        self.direct_eval = direct_eval;
        self.set_active_program(active_program);
        result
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
        let text = self.heap.alloc_string(message.into());
        let error = self.construct_error_native(p, Native::SyntaxError, &[text])?;
        Err(JsError::thrown(error, format!("SyntaxError: {message}")))
    }

    pub(super) fn define_global_eval_binding(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        let value_root = self.heap.root(value);
        let key = self.heap.alloc_string(self.atom_value(atom));
        let value = self.heap.root_value(value_root).unwrap();
        let result = self.define_property_or_throw(
            p,
            self.realm.globals,
            key,
            PropertyDescriptorRecord::data(value),
        );
        self.heap.release_root(value_root);
        result
    }
}
