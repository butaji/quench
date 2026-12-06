//! Script evaluation: direct eval bindings.

use super::*;

impl Vm {
    /// Whether the running frame is the root of code whose variables are the
    /// realm's global bindings: a Script, an indirect eval or host script, or a
    /// sloppy direct eval called from such code. The root of a direct eval
    /// running in a function's or module's scope is not.
    /// Whether a call of `callee` flagged as a direct eval is one: the running realm's `eval`.
    pub fn calls_direct_eval(&self, callee: Value) -> bool {
        matches!(
            self.core.heap.function(callee),
            Some(record @ FunctionRecord { kind: FunctionKind::Native(Native::Eval), .. }) if self.record_realm(record) == self.core.realm.globals
        )
    }

    pub(in crate::vm) fn capture_binding_environment(
        &mut self,
        owner: VarOwner,
    ) -> Result<Value, JsError> {
        let caller = self.owner_view(owner);
        let site = caller
            .binding_site()
            .filter(|pc| self.site_has_bindings(caller.program(), caller.function(), *pc));
        let environment = self.promote_owner_environment(owner);
        self.site_environment(environment, site)
    }

    /// Whether the binding site resuming at `pc` of `function` of `program` records bindings,
    /// which a closure made there captures with its environment.
    pub fn site_has_bindings(&self, program: ProgramId, function: u32, pc: u32) -> bool {
        self.program_state
            .programs
            .get(program)
            .is_some_and(|program| {
                program
                    .function_get(function as usize)
                    .and_then(|function| {
                        function
                            .binding_sites
                            .binary_search_by_key(&pc, |site| site.resume_pc)
                            .ok()
                            .map(|index| &function.binding_sites[index])
                    })
                    .is_some_and(|site| !site.bindings.is_empty())
            })
    }

    /// `environment`, the captured environment of an activation making a closure at the binding
    /// site resuming at `site`: a copy that names the site, sharing the activation's dynamic
    /// bindings and slots, so the closure's by-name lookups find what the site scopes. The
    /// environment itself where there is no such site. A frame's closure
    /// (`capture_binding_environment`) and a window activation's (`scoped_names::scoped_closure_into`)
    /// make it the same way.
    pub fn site_environment(
        &mut self,
        environment: Value,
        site: Option<u32>,
    ) -> Result<Value, JsError> {
        let Some(binding_site_pc) = site else {
            return Ok(environment);
        };
        let crate::heap::EnvironmentRecord {
            parent,
            function,
            slots,
            scope,
        } = self.binding_site_environment_cell(environment, binding_site_pc)?;
        Ok(self
            .heap
            .alloc_environment(parent, function, slots, scope)
            .0)
    }

    /// The environment record `site_environment` allocates for a site at `binding_site_pc`.
    pub(super) fn binding_site_environment_cell(
        &mut self,
        environment: Value,
        binding_site_pc: u32,
    ) -> Result<crate::heap::EnvironmentRecord, JsError> {
        let slots = self
            .heap
            .clone_environment_slots(environment, &[], crate::bytecode::Resets::listed(&[]))
            .ok_or_else(|| JsError("invalid eval scope slots".into()))?;
        let owner = self
            .heap
            .environment_binding_owner(environment)
            .ok_or_else(|| JsError("invalid eval scope owner".into()))?;
        let Some(crate::heap::EnvironmentRecord {
            parent,
            function,
            scope,
            ..
        }) = self.core.heap.environment(environment)
        else {
            return Err(JsError("invalid eval scope environment".into()));
        };
        let record = crate::heap::EnvironmentRecord {
            parent: *parent,
            function: *function,
            slots,
            scope: crate::heap::EnvironmentScopeRef::new(crate::heap::EnvironmentScope {
                program: scope.program(),
                root_eval_scope: scope.root_eval_scope(),
                binding_site_pc: Some(binding_site_pc),
                dynamic_bindings: crate::heap::EnvironmentBindings::Shared(owner),
                with_objects: scope.with_objects().into(),
            }),
        };
        Ok(record)
    }

    pub(super) fn validate_eval_arguments_context(
        &mut self,
        p: &ResidualProgram,
        source: &str,
    ) -> Result<(), JsError> {
        if self.program_state.direct_eval
            && self.in_class_initializer(p)
            && crate::Engine::class_eval_references_arguments(source)
        {
            return self
                .syntax_error_result(
                    p,
                    "'arguments' is not allowed in class field initializer or static initialization block",
                )
                .map(drop);
        }
        Ok(())
    }

    pub(super) fn in_class_initializer(&self, p: &ResidualProgram) -> bool {
        self.eval_caller_function(p)
            .is_some_and(|function| function.class_initializer)
    }

    pub(super) fn direct_eval_function_context(&self, p: &ResidualProgram) -> bool {
        if !self.program_state.direct_eval {
            return false;
        }
        if self.in_class_initializer(p) {
            return true;
        }
        let new_target = self.atom_state.runtime_atoms.new_target;
        self.eval_caller()
            .is_some_and(|caller| self.dynamic_binding(caller, new_target).is_some())
    }

    pub(super) fn call_eval_closure(
        &mut self,
        program: &ResidualProgram,
        callee: Value,
        this: Value,
        direct: bool,
    ) -> Result<Value, JsError> {
        let (function, environment) = match self.call_target(callee)? {
            CallTarget::User(_, function, environment) => (function, environment),
            CallTarget::Native(_) => return Err(JsError("eval body is not a user closure".into())),
        };
        // An eval root is a root activation like a script's: global var stores and mirrors find
        // it through `active_roots` (`store_global_var_binding`), so it must sit at the index
        // pushed here, with no deferred lane activations materializing above it later.
        self.materialize_deferred_lane();
        self.call_stack
            .active_roots
            .push(self.call_stack.frames.len());
        let result = self.with_call_roots([callee, this], |vm| {
            vm.call_user(
                program,
                function,
                environment,
                this,
                &[],
                if direct {
                    CallContext::DirectEval(callee)
                } else {
                    CallContext::IndirectEval(callee)
                },
            )
        });
        self.call_stack.active_roots.pop();
        result
    }

    pub(in crate::vm) fn private_home_binding_atom(&mut self, private: Atom) -> Atom {
        self.intern_atom(&format!("\0quench:private-home:{private}"))
    }

    pub(super) fn direct_eval_context(
        &mut self,
        p: &ResidualProgram,
    ) -> Option<crate::compile::EvalContext> {
        if !self.program_state.direct_eval {
            return None;
        }
        let caller = self.eval_caller()?;
        let home_atom = p.function_get(caller.function() as usize)?.super_home_atom;
        let class_initializer = self.in_class_initializer(p);
        let atom = self.atom_state.runtime_atoms.lexical_this;
        let super_calls = home_atom.is_some()
            && !class_initializer
            && self
                .lexical_this_owner(caller, atom)
                .and_then(|(program, function, _)| {
                    self.program_state
                        .programs
                        .get(program)
                        .and_then(|program| {
                            program
                                .function_get(function as usize)
                                .map(|f| f.derived_constructor)
                        })
                })
                .unwrap_or(false);
        Some(crate::compile::EvalContext {
            in_function: self.direct_eval_function_context(p),
            home_atom,
            super_calls,
            class_initializer,
        })
    }

    pub(super) fn eval_home_binding(&mut self, p: &ResidualProgram) -> Option<Value> {
        let function = self.eval_caller()?.function();
        let home_atom = p.function_get(function as usize)?.super_home_atom?;
        // Use the same binding operation as compiled super access. Its retained
        // metadata resolves captures across both scope views and eval programs.
        let owner = self.running_owner();
        self.load_name(p, owner, home_atom, None).ok()
    }

    pub(super) fn direct_eval_binding(&self, atom: Atom) -> Option<crate::bytecode::EvalBinding> {
        self.name_binding(self.eval_caller()?, atom)
    }

    pub(super) fn prepare_direct_eval_var_bindings(&mut self, atoms: &[Atom]) {
        let Some(owner) = self
            .eval_owner()
            .map(|activation| self.variable_environment_owner(activation))
        else {
            return;
        };
        let caller = self.owner_view(owner);
        let Some(bindings) = self.own_dynamic_bindings(caller) else {
            return;
        };
        let mut additions = atoms
            .iter()
            .copied()
            .filter(|atom| {
                (self.program_state.parameter_eval
                    || self.activation_binding_slot(caller, *atom).is_none())
                    && !bindings.iter().any(|(candidate, _)| candidate == atom)
            })
            .map(|atom| (atom, Value::UNDEFINED))
            .collect::<Vec<_>>();
        for &(atom, _) in &additions {
            self.note_dynamic_scope_name(atom);
        }
        if let Some(bindings) = self.owner_bindings_mut(owner) {
            bindings.append(&mut additions);
        }
    }
}
