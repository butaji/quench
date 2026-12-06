//! Vm environment: direct eval.

use super::*;

impl Vm {
    pub(in crate::vm) fn initialize_handler_binding(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        slot: u16,
        value: Value,
    ) -> Result<(), JsError> {
        self.clone_frame_environment(frame, &[slot], crate::bytecode::Resets::listed(&[]))?;
        *self
            .owner_binding_mut(p, VarOwner::Frame(frame), usize::from(slot))
            .ok_or_else(|| JsError("invalid handler binding".into()))? = value;
        Ok(())
    }

    /// The owner of the variable environment the eval whose root runs in `frame` declares `atom`
    /// in: its caller's, a frame's or, for an eval a lane activation called, that activation's
    /// record. `None` where `frame` is no eval root running in its caller's scope, or its
    /// program does not declare `atom`.
    pub(in crate::vm) fn direct_eval_variable_caller(
        &self,
        owner: VarOwner,
        atom: Atom,
    ) -> Option<VarOwner> {
        let program_id = self.program_state.direct_eval_var_program?;
        let frame = self.owner_frame(owner)?;
        let eval = self.call_stack.frames.get(frame)?;
        if eval.program != program_id || eval.function != super::super::ROOT_FUNCTION_ID {
            return None;
        }
        let program = self.program_state.programs.get(program_id)?;
        if !program
            .function(super::super::ROOT_FUNCTION_ID as usize)
            .global_var_atoms()
            .contains(&atom)
        {
            return None;
        }
        Some(match self.eval_record_at(frame) {
            Some(record) => VarOwner::Record(record),
            None => self.variable_environment_owner(VarOwner::Frame(frame.checked_sub(1)?)),
        })
    }

    pub(super) fn direct_eval_catch_binding(
        &self,
        owner: VarOwner,
        atom: Atom,
    ) -> Option<(VarOwner, crate::bytecode::EvalBinding)> {
        let caller = self.direct_eval_variable_caller(owner, atom)?;
        let binding = self.name_binding(self.owner_view(caller), atom)?;
        (binding.declaration == crate::bytecode::EvalBindingDeclaration::CatchParameter)
            .then_some((caller, binding))
    }

    /// `value` stored to the catch parameter `binding` of the activation `owner` names, which
    /// a direct eval's `var` of its name leaves visible to ordinary references (Annex B).
    pub(in crate::vm) fn store_catch_binding(
        &mut self,
        owner: VarOwner,
        binding: crate::bytecode::EvalBinding,
        value: Value,
    ) -> Result<(), JsError> {
        let invalid = || JsError("invalid catch binding".into());
        match (owner, binding.location) {
            // The binding is the caller's, whose program is not the eval's.
            (VarOwner::Frame(_), _) => {
                let program = self
                    .programs
                    .get(self.owner_view(owner).program())
                    .ok_or_else(invalid)?;
                self.store_name_binding(&program, owner, binding, value, false)
            }
            (
                VarOwner::Record(_) | VarOwner::Window,
                crate::bytecode::EvalBindingLocation::Local(slot),
            ) => self
                .store_owner_slot(owner, usize::from(slot), value)
                .then_some(())
                .ok_or_else(invalid),
            (
                VarOwner::Record(_) | VarOwner::Window,
                crate::bytecode::EvalBindingLocation::Capture { depth, slot },
            ) => {
                let environment = self.owner_capture_env(owner, depth).ok_or_else(invalid)?;
                *self
                    .heap
                    .environment_slot_mut(environment, usize::from(slot))
                    .ok_or_else(invalid)? = value;
                Ok(())
            }
        }
    }

    pub(in crate::vm) fn direct_eval_var_binding(
        &self,
        owner: VarOwner,
        slot: usize,
    ) -> Option<Value> {
        let frame = self.owner_frame(owner)?;
        let eval = self.call_stack.frames.get(frame)?;
        let program = self.program_state.programs.get(eval.program)?;
        let atom = *program
            .function_get(eval.function as usize)?
            .local_atoms
            .get(slot)?;
        let caller = self.direct_eval_variable_caller(owner, atom)?;
        // Annex B leaves the catch binding visible to ordinary references,
        // while declaration instantiation creates the separate variable binding.
        if let Some((caller, binding)) = self.direct_eval_catch_binding(owner, atom) {
            let view = self.owner_view(caller);
            let (environment, slot) = match binding.location {
                crate::bytecode::EvalBindingLocation::Local(slot) => {
                    if !view.owns_environment() {
                        return self.owner_local(caller, usize::from(slot));
                    }
                    (view.environment(), slot)
                }
                crate::bytecode::EvalBindingLocation::Capture { depth, slot } => {
                    (self.owner_capture_env(caller, depth)?, slot)
                }
            };
            return self
                .core
                .heap
                .environment_slot(environment, usize::from(slot));
        }
        (!self.program_state.parameter_eval)
            .then(|| self.owner_binding_value(caller, atom))
            .flatten()
            .or_else(|| self.dynamic_binding(self.owner_view(caller), atom))
    }

    /// The reference object to the eval-declared `binding` that the activation `owner` names.
    pub(super) fn eval_binding_reference(
        &mut self,
        owner: VarOwner,
        binding: crate::bytecode::EvalBinding,
    ) -> Result<Value, JsError> {
        let (environment, slot) = match binding.location {
            crate::bytecode::EvalBindingLocation::Local(slot) => (
                self.owner_binding_environment(owner)
                    .ok_or_else(|| JsError("invalid named reference".into()))?,
                slot,
            ),
            crate::bytecode::EvalBindingLocation::Capture { depth, slot } => (
                self.owner_capture_env(owner, depth)
                    .ok_or_else(|| JsError("invalid named reference".into()))?,
                slot,
            ),
        };
        let environment = self
            .heap
            .environment_slot_owner(environment, usize::from(slot))
            .ok_or_else(|| JsError("invalid named reference slot".into()))?;
        Ok(self.core.heap.alloc(Cell::BindingReference {
            environment,
            slot,
            kind: binding.kind,
        }))
    }

    /// The environment holding `owner`'s own bindings: a frame's, promoted if it has none, or a
    /// record's or a captured window's. `None` for a window that made none (`window_environment`).
    pub(super) fn owner_binding_environment(&mut self, owner: VarOwner) -> Option<Value> {
        if let Some(frame) = self.owner_frame(owner) {
            return Some(self.promote_frame_environment(frame));
        }
        let view = self.owner_view(owner);
        view.owns_environment().then(|| view.environment())
    }

    pub(in crate::vm) fn store_direct_eval_var_binding(
        &mut self,
        running: VarOwner,
        atom: Atom,
        value: Value,
    ) -> bool {
        let Some(owner) = self.direct_eval_variable_caller(running, atom) else {
            return false;
        };
        let slot = (!self.program_state.parameter_eval)
            .then(|| self.activation_binding_slot(self.owner_view(owner), atom))
            .flatten();
        if let Some(slot) = slot {
            return self.store_owner_slot(owner, slot, value);
        }
        self.store_owner_binding(owner, atom, value)
    }
}
