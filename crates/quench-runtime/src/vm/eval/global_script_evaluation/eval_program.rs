//! Running an eval program: declaring its bindings in the scope its eval kind gives them,
//! then calling its root.

use super::*;

/// The eval kind of one run of an eval program, which decides where its bindings go.
#[derive(Clone, Copy)]
struct EvalRun {
    direct_eval: bool,
    /// The eval runs in the global scope's root (a global script's code).
    root_scope: bool,
    /// The eval's var and function declarations go to its caller's scope.
    caller_scope: bool,
    class_initializer: bool,
}

impl Vm {
    /// Runs the eval program `program_id`: declares its bindings, then calls its root.
    pub(in crate::vm::eval) fn run_global_eval_program(
        &mut self,
        p: &ResidualProgram,
        program_id: ProgramId,
    ) -> Result<Value, JsError> {
        let class_initializer = self.program_state.direct_eval && self.in_class_initializer(p);
        let residual = self
            .programs
            .get(program_id)
            .ok_or_else(|| self.type_error(p, "dynamic program is unavailable".into()))?;
        let active_program = self.replace_active_program(program_id);
        let direct_eval = std::mem::replace(&mut self.program_state.direct_eval, false);
        if !direct_eval {
            self.program_state.programs.mark_global_scope(program_id);
        }
        let root_scope = self.running_global_code();
        let strict = residual
            .function(crate::vm::ROOT_FUNCTION_ID as usize)
            .strict;
        let caller_scope = direct_eval && !root_scope && !strict;
        if direct_eval && !strict {
            self.mark_sloppy_eval_scope(program_id, root_scope);
        }
        let run = EvalRun {
            direct_eval,
            root_scope,
            caller_scope,
            class_initializer,
        };
        let previous_eval_var_program = std::mem::replace(
            &mut self.program_state.direct_eval_var_program,
            caller_scope.then_some(program_id),
        );
        let result = self.run_eval_root(p, &residual, run);
        self.program_state.direct_eval_var_program = previous_eval_var_program;
        self.program_state.direct_eval = direct_eval;
        self.set_active_program(active_program);
        result
    }

    /// Marks the program of a sloppy direct eval with the scope its variables go to. A sloppy
    /// direct eval declares its variables where its caller does, so direct evals nested in it
    /// do too.
    fn mark_sloppy_eval_scope(&mut self, program_id: ProgramId, root_scope: bool) {
        if root_scope {
            self.program_state
                .programs
                .mark_global_variables(program_id);
        } else {
            self.program_state.programs.mark_caller_scope(program_id);
        }
    }

    /// Declares the bindings of `residual`, then calls its root closure in the environment
    /// its eval kind gives it.
    fn run_eval_root(
        &mut self,
        p: &ResidualProgram,
        residual: &ResidualProgram,
        run: EvalRun,
    ) -> Result<Value, JsError> {
        let root = residual.function(crate::vm::ROOT_FUNCTION_ID as usize);
        if !root.strict {
            self.declare_sloppy_eval_bindings(p, residual, run)?;
        }
        if run.caller_scope {
            self.prepare_direct_eval_var_bindings(root.global_var_atoms());
        }
        let parent = self.eval_root_parent(run)?;
        let this = if run.direct_eval {
            self.eval_caller()
                .map_or(self.core.realm.globals, |caller| caller.this())
        } else {
            self.core.realm.globals
        };
        let callee = self.closure(residual, crate::vm::ROOT_FUNCTION_ID, parent)?;
        self.call_eval_closure(residual, callee, this, run.direct_eval)
    }

    /// Checks and declares the function and var bindings of a sloppy eval program.
    fn declare_sloppy_eval_bindings(
        &mut self,
        p: &ResidualProgram,
        residual: &ResidualProgram,
        run: EvalRun,
    ) -> Result<(), JsError> {
        let functions = residual
            .function(crate::vm::ROOT_FUNCTION_ID as usize)
            .global_function_atoms();
        let vars = residual
            .function(crate::vm::ROOT_FUNCTION_ID as usize)
            .global_var_atoms();
        self.check_eval_function_declarations(p, run, functions)?;
        self.check_eval_var_declarations(p, run, functions, vars)?;
        if !run.caller_scope {
            self.define_global_eval_functions(p, functions)?;
            self.define_global_eval_vars(functions, vars)?;
        }
        Ok(())
    }

    fn check_eval_function_declarations(
        &mut self,
        p: &ResidualProgram,
        run: EvalRun,
        functions: &[Atom],
    ) -> Result<(), JsError> {
        for &atom in functions {
            if self.conflicts_with_lexical(atom, run) {
                return Err(self.syntax_error(
                    p,
                    "eval function declaration conflicts with lexical binding",
                ));
            }
            if run.caller_scope {
                continue;
            }
            let globals = self.core.realm.globals;
            let name = self.atom_name(atom).to_owned();
            self.check_global_eval_declaration(p, globals, &name, true)?;
        }
        Ok(())
    }

    fn check_eval_var_declarations(
        &mut self,
        p: &ResidualProgram,
        run: EvalRun,
        functions: &[Atom],
        vars: &[Atom],
    ) -> Result<(), JsError> {
        for &atom in vars {
            if run.caller_scope
                && self.program_state.parameter_eval
                && self
                    .eval_caller_function(p)
                    .is_some_and(|function| function.parameter_atoms.contains(&atom))
            {
                return Err(
                    self.syntax_error(p, "eval var declaration conflicts with parameter binding")
                );
            }
            if functions.contains(&atom) {
                continue;
            }
            if self.conflicts_with_lexical(atom, run) {
                return Err(
                    self.syntax_error(p, "eval var declaration conflicts with lexical binding")
                );
            }
            if run.caller_scope {
                continue;
            }
            let globals = self.core.realm.globals;
            let name = self.atom_name(atom).to_owned();
            self.check_global_eval_declaration(p, globals, &name, false)?;
        }
        Ok(())
    }

    /// Whether a sloppy eval's declaration of `atom` conflicts with a lexical binding: a global
    /// lexical declaration of its caller, or the direct eval's own binding of it.
    fn conflicts_with_lexical(&self, atom: Atom, run: EvalRun) -> bool {
        (!run.caller_scope && self.core.realm.global_lexical_declarations.contains(&atom))
            || (run.direct_eval
                && self
                    .direct_eval_binding(atom)
                    .is_some_and(|binding| binding.conflicts_with_var()))
    }

    /// Defines the global object's properties for a sloppy global eval's functions.
    fn define_global_eval_functions(
        &mut self,
        p: &ResidualProgram,
        functions: &[Atom],
    ) -> Result<(), JsError> {
        let globals = self.core.realm.globals;
        for &atom in functions {
            let attributes = self.property_attributes(globals, PropertyKey::string(atom));
            if attributes.is_some_and(|attributes| attributes.configurable) {
                self.define_global_eval_binding(p, atom, Value::UNDEFINED)?;
            } else if self.own_property(globals, atom).is_some() {
                self.set_property_with_program(p, globals, atom, Value::UNDEFINED)?;
            } else {
                self.define_global_eval_binding(p, atom, Value::UNDEFINED)?;
            }
        }
        Ok(())
    }

    /// Defines the global object's properties for a sloppy global eval's vars, which the
    /// functions already define are left as they are.
    fn define_global_eval_vars(
        &mut self,
        functions: &[Atom],
        vars: &[Atom],
    ) -> Result<(), JsError> {
        let globals = self.core.realm.globals;
        for &atom in vars {
            if functions.contains(&atom) {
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
        Ok(())
    }

    /// The environment that the root closure of an eval is created in: its caller's binding
    /// environment, extended with a fresh scope for a root eval scope or a class initializer.
    fn eval_root_parent(&mut self, run: EvalRun) -> Result<Value, JsError> {
        let parent = if run.direct_eval {
            match self.eval_owner() {
                Some(owner) => self.capture_binding_environment(owner)?,
                None => Value::NULL,
            }
        } else {
            Value::NULL
        };
        if !(run.direct_eval && (run.root_scope || run.class_initializer)) {
            return Ok(parent);
        }
        let dynamic_bindings = if run.class_initializer {
            self.class_initializer_bindings()
        } else {
            Vec::new()
        };
        Ok(self
            .heap
            .alloc_environment(
                parent,
                u32::MAX,
                Vec::<Value>::new().into_boxed_slice().into(),
                crate::heap::EnvironmentScopeRef::new(crate::heap::EnvironmentScope {
                    program: None,
                    root_eval_scope: run.root_scope,
                    binding_site_pc: None,
                    dynamic_bindings: dynamic_bindings.into(),
                    with_objects: Box::default(),
                }),
            )
            .0)
    }

    /// The bindings a class initializer's eval sees: `new.target` is undefined and `this` is the
    /// eval caller's.
    fn class_initializer_bindings(&self) -> Vec<(Atom, Value)> {
        vec![
            (self.atom_state.runtime_atoms.new_target, Value::UNDEFINED),
            (
                self.atom_state.runtime_atoms.lexical_this,
                self.eval_caller()
                    .map_or(self.core.realm.globals, |caller| caller.this()),
            ),
        ]
    }
}
