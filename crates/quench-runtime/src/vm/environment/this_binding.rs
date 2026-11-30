//! Vm environment: this binding.

use super::*;

impl Vm {
    /// The activation owning lexical this also owns constructor initialization.
    pub(in crate::vm) fn lexical_this_owner(
        &self,
        caller: &dyn CallerView,
        atom: Atom,
    ) -> Option<(super::super::ProgramId, u32, Value)> {
        if self
            .own_dynamic_bindings(caller)?
            .iter()
            .any(|(key, _)| *key == atom)
        {
            return Some((
                caller.program(),
                caller.function(),
                self.captured_parent_environment(caller),
            ));
        }
        let (env, _) = self.outer_dynamic_binding(caller, atom)?;
        let crate::heap::EnvironmentRecord {
            function,
            parent,
            scope,
            ..
        } = self.heap.environment(env)?;
        Some((
            super::super::ProgramId::from_raw(scope.program()?),
            *function,
            *parent,
        ))
    }

    pub fn initialize_this_binding(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        value: Value,
    ) -> Result<(), JsError> {
        let atom = self.runtime_atoms.lexical_this;
        let owner = self.lexical_this_owner(self.frame_caller(frame), atom);
        if !self.store_owner_binding(VarOwner::Frame(frame), atom, value)
            && !self.store_outer_dynamic_binding(VarOwner::Frame(frame), atom, value)
        {
            return Err(self.reference_error(p, "this binding is unavailable".into()));
        }
        // The owning constructor's callers resolve none of its bindings: only its own
        // activation and those above it (arrows and eval code it encloses) can inherit the
        // update. Without a running owner, every activation is considered.
        let first = owner
            .and_then(|(program, function, _)| {
                (0..=frame).rev().find(|&index| {
                    self.frames[index].program == program && self.frames[index].function == function
                })
            })
            .unwrap_or(0);
        for index in first..=frame {
            // An ordinary activation's receiver is authoritative even when it
            // omits unobservable lexical-this bindings. Only activations that
            // resolve this through an environment can inherit super()'s update.
            if self.frames[index].fixed_this {
                continue;
            }
            if let Some(value) = self.dynamic_binding(self.frame_caller(index), atom) {
                self.frames[index].this = value;
            }
        }
        if let Some((program_id, function, parent)) = owner {
            let program = self
                .programs
                .get(program_id)
                .ok_or_else(|| JsError("constructor program is unavailable".into()))?;
            if let Some(initializer) = program.function(function as usize).instance_initializer() {
                let previous = self.replace_active_program(program_id);
                let result = self.call_user(
                    &program,
                    initializer,
                    parent,
                    value,
                    &[],
                    CallContext::Internal,
                );
                self.set_active_program(previous);
                result?;
            }
        }
        Ok(())
    }

    pub fn captured_lexical_this(&self, mut env: Value) -> Option<Value> {
        while let Some(crate::heap::EnvironmentRecord { parent, .. }) = self.heap.environment(env) {
            let dynamic_bindings = self.heap.environment_bindings(env)?;
            if let Some((_, value)) = dynamic_bindings
                .iter()
                .rev()
                .find(|(atom, _)| *atom == self.runtime_atoms.lexical_this)
            {
                return Some(*value);
            }
            env = *parent;
        }
        None
    }

    pub(in crate::vm) fn check_super_call(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        let atom = self.runtime_atoms.lexical_this;
        let frame = self
            .frames
            .len()
            .checked_sub(1)
            .ok_or_else(|| JsError("super call outside an activation".into()))?;
        match self.dynamic_binding(self.frame_caller(frame), atom) {
            Some(value) if value.is_deleted() => Ok(()),
            Some(_) => {
                Err(self.reference_error(p, "super constructor may only be called once".into()))
            }
            None => Err(self.reference_error(p, "super constructor binding is unavailable".into())),
        }
    }
}
