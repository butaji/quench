//! Vm environment: name stores.

use super::*;

impl Vm {
    pub(in crate::vm) fn store_name_binding(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        binding: crate::bytecode::EvalBinding,
        value: Value,
        strict: bool,
    ) -> Result<(), JsError> {
        self.load_name_binding(p, owner, binding)?;
        if !self.check_named_binding_assignment(p, binding.kind, strict)? {
            return Ok(());
        }
        match binding.location {
            crate::bytecode::EvalBindingLocation::Capture { depth, slot } => {
                self.store_capture(p, owner, depth, slot, value)
            }
            crate::bytecode::EvalBindingLocation::Local(slot) => {
                if self.store_owner_slot(owner, usize::from(slot), value) {
                    Ok(())
                } else {
                    Err(JsError("invalid named binding".into()))
                }
            }
        }
    }

    pub(in crate::vm) fn store_resolved_name(&mut self, p: &ResidualProgram, object: Value, atom: Atom, value: Value, strict: bool) -> Result<(), JsError> {
        if object == self.realm.globals && self.names_resolve_to_global_object(p, VarOwner::Frame(self.frames.len().saturating_sub(1)), atom) { return self.store_resolved_global(p, atom, value, strict); }
        if object == UNRESOLVABLE_NAME_REFERENCE {
            return if strict {
                Err(self.name_not_defined(p, atom))
            } else {
                self.set_property_with_program_mode(p, self.realm.globals, atom, value, false)
            };
        }
        if object == GLOBAL_LEXICAL_NAME_REFERENCE {
            return self.store_global_lexical_assignment(p, atom, value);
        }
        if let Some((environment, slot, kind)) = self.binding_reference(object) {
            self.load_environment_binding(p, environment, slot)?;
            if !self.check_named_binding_assignment(p, kind, strict)? {
                return Ok(());
            }
            return self.store_environment_binding(
                p,
                VarOwner::Frame(self.frames.len() - 1),
                environment,
                slot,
                value,
            );
        }
        if let Some(dynamic_bindings) = self.heap.environment_bindings_mut(object) {
            if let Some((_, binding)) = dynamic_bindings.iter_mut().rev().find(|(candidate, _)| *candidate == atom) {
                *binding = value;
                return Ok(());
            }
            if !strict {
                dynamic_bindings.push((atom, value));
                self.note_dynamic_scope_name(atom);
                return Ok(());
            }
            return Err(self.name_not_defined(p, atom));
        }
        let key = self.heap.alloc_string(self.atom_name(atom).into());
        // ResolveName has already selected a non-global object environment.
        // Preserve that reference even if evaluating the RHS removed the
        // binding before PutValue (the specification's captured Reference).
        if object != self.realm.globals {
            let still_exists = self.has_property(p, object, key)?;
            if strict && !still_exists {
                return Err(self.name_not_defined(p, atom));
            }
            if let Some(success) = self.set_through_typed_array_prototype(p, object, atom, value)? {
                if !success && strict {
                    return Err(self.type_error(p, "cannot write typed array index".into()));
                }
                return Ok(());
            }
            return self.set_property_with_program_mode(p, object, atom, value, strict);
        }
        let with_base = self
            .frames
            .last()
            .map_or(self.with_stack.len(), |frame| frame.with_base)
            .min(self.with_stack.len());
        let with_objects = self.with_stack[with_base..].to_vec();
        let mut is_with_binding = false;
        for candidate in with_objects.into_iter().rev() {
            if candidate == object && self.with_binding(p, candidate, key, atom)? {
                is_with_binding = true;
                break;
            }
        }
        if is_with_binding {
            return self.set_property_with_program_mode(p, object, atom, value, strict);
        }

        // A global environment reference consults its declarative record at
        // PutValue, including declarations installed while evaluating the RHS.
        if self.realm.global_lexical_declarations.contains(&atom) {
            return self.store_global_lexical_assignment(p, atom, value);
        }

        if let Some(frame_index) = self.frames.len().checked_sub(1)
            && (self.frames[frame_index].function != 0
                || p.function(self.frames[frame_index].function as usize)
                    .declares_global_lexical(atom)
                || p.function(self.frames[frame_index].function as usize)
                    .declares_global_var(atom)
                || self.root_local_var_binding(p, self.frames[frame_index].function, atom))
            && let Some(slot) = self.local_binding_slot(p, self.frames[frame_index].function, atom)
        {
            let mirrors_global_var = self
                .root_global_var_atom(
                    p,
                    self.frames[frame_index].program,
                    self.frames[frame_index].function,
                    slot,
                )
                .is_some();
            if p.function(self.frames[frame_index].function as usize)
                .declares_global_immutable(atom)
            {
                return Err(self.type_error(p, "assignment to constant binding".into()));
            }
            if mirrors_global_var
                && !self.set_property_with_receiver(
                    p,
                    self.realm.globals,
                    atom,
                    value,
                    self.realm.globals,
                )?
            {
                return if strict {
                    Err(self.type_error(p, "cannot assign to read-only global binding".into()))
                } else {
                    Ok(())
                };
            }
            if self.frames[frame_index].captured {
                let env = self.frames[frame_index].env;
                if let Some(binding) = self.heap.environment_slot_mut(env, slot) {
                    *binding = value;
                }
            } else {
                self.frames[frame_index].locals[slot] = value;
            }
            self.mapped_argument_store(p, VarOwner::Frame(frame_index), slot, value);
            return Ok(());
        }
        if let Some(frame_index) = self.frames.len().checked_sub(1)
            && let Some((env, slot)) =
                self.outer_environment_binding(self.captured_parent_environment(self.frame_caller(frame_index)), atom)
        {
            return self.store_environment_binding(p, VarOwner::Frame(frame_index), env, slot as u16, value);
        }
        self.store_resolved_global(p, atom, value, strict)
    }

    pub(super) fn store_environment_binding(
        &mut self,
        p: &ResidualProgram,
        activation: VarOwner,
        env: Value,
        slot: u16,
        value: Value,
    ) -> Result<(), JsError> {
        let (function, program, deleted) = match self.heap.environment(env) {
            Some(crate::heap::EnvironmentRecord {
                function, scope, ..
            }) => (
                *function,
                scope.program(),
                self.heap
                    .environment_slot(env, usize::from(slot))
                    .is_some_and(Value::is_deleted),
            ),
            _ => return Err(JsError("invalid capture".into())),
        };
        let running = self.owner_view(activation);
        let (running_program, strict) = (running.program(), p.function(running.function() as usize).strict);
        let owner_id = program
            .map(super::super::ProgramId::from_raw)
            .unwrap_or(running_program);
        let owner_program = self.programs.get(owner_id);
        let owner = owner_program.as_deref().unwrap_or(p);
        let atom = owner
            .function_get(function as usize)
            .and_then(|metadata| metadata.local_atoms.get(usize::from(slot)))
            .copied();
        if deleted {
            let atom = owner
                .function_get(function as usize)
                .and_then(|metadata| metadata.local_atoms.get(usize::from(slot)))
                .copied()
                .unwrap_or_default();
            return Err(self.uninitialized_binding_error(p, atom));
        }
        if atom.is_some_and(|atom| self.is_self_binding(atom)) {
            if strict {
                return Err(self.type_error(p, "assignment to function name binding".into()));
            }
            return Ok(());
        }
        if atom.is_some_and(|atom| {
            owner.function(function as usize)
                .global_immutable_atoms()
                .contains(&atom)
        }) {
            return Err(self.type_error(p, "assignment to constant binding".into()));
        }
        if let Some(atom) = self.root_global_var_atom(owner, owner_id, function, usize::from(slot))
        {
            if !self.store_global_var_binding(p, atom, value, strict)? {
                self.set_property_with_program_mode(
                    p,
                    self.realm.globals,
                    atom,
                    value,
                    strict,
                )?;
            }
            return Ok(());
        }
        let slot_index = usize::from(slot);
        let slot = self
            .heap
            .environment_slot_mut(env, slot_index)
            .ok_or_else(|| JsError("invalid capture slot".into()))?;
        *slot = value;
        self.store_environment_mapped_argument(owner, function, env, slot_index, value);
        if function == 0
            && let Some(atom) = atom
            && !owner.function(0).declares_global_lexical(atom)
            && !self.root_local_var_binding(owner, function, atom)
        {
            self.set_property_with_program_mode(p, self.realm.globals, atom, value, strict)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn store_name(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
        value: Value,
        cache: u16,
        initializing: bool,
    ) -> Result<(), JsError> {
        let name = self.atom_name(atom).to_owned();
        if !name.starts_with('\0') {
            let function = self.owner_view(owner).function();
            if self.store_with_binding(p, owner, atom, value, p.function(function as usize).strict)? {
                return Ok(());
            }
            if let Some((caller, binding)) = self.direct_eval_catch_binding(owner, atom) {
                return self.store_catch_binding(caller, binding, value);
            }
            if self.store_direct_eval_var_binding(owner, atom, value) {
                return Ok(());
            }
            if self.store_owner_binding(owner, atom, value) {
                return Ok(());
            }
            if (function != 0
                || p.function(function as usize)
                    .global_lexical_atoms()
                    .contains(&atom)
                || self.root_local_var_binding(p, function, atom))
                && let Some(slot) = self.local_binding_slot(p, function, atom)
            {
                if p.function(function as usize)
                    .global_immutable_atoms()
                    .contains(&atom)
                    && !initializing
                {
                    return Err(self.type_error(p, "assignment to constant binding".into()));
                }
                let binding = p.function(function as usize).local_atoms[slot];
                if self.is_self_binding(binding) {
                    if p.function(function as usize).strict {
                        return Err(
                            self.type_error(p, "assignment to function name binding".into())
                        );
                    }
                    return Ok(());
                }
                if let Some(binding) = self.owner_binding_mut(p, owner, slot) {
                    *binding = value;
                }
                self.mapped_argument_store(p, owner, slot, value);
                return Ok(());
            }
            if self.store_outer_dynamic_binding(owner, atom, value) {
                return Ok(());
            }
            if let Some(binding) = self.name_binding(self.owner_view(owner), atom) {
                let strict = p.function(function as usize).strict;
                return self.store_name_binding(p, owner, binding, value, strict);
            }
            if self.realm.global_lexical_declarations.contains(&atom) {
                return self.store_global_lexical_assignment(p, atom, value);
            }
            if let Some((env, slot)) = self
                .outer_environment_binding(self.captured_parent_environment(self.owner_view(owner)), atom)
            {
                return self.store_environment_binding(p, owner, env, slot as u16, value);
            }
        }
        if self.store_global_var_binding(p, atom, value, self.owner_is_strict(p, owner))? {
            return Ok(());
        }
        let root_declared = self.owner_view(owner).function() == super::super::ROOT_FUNCTION_ID
            && self.root_declares_binding(p, atom);
        if root_declared
            && self.own_property(self.realm.globals, atom).is_none()
            && self
                .object_data(self.realm.globals)
                .is_some_and(|object| !object.is_extensible())
        {
            return Ok(());
        }
        let strict = self.owner_is_strict(p, owner);
        if strict && !initializing && !name.starts_with('\0') {
            self.require_global_assignment_binding(p, atom)?;
        }
        let result = self.set_field_cached(p, self.realm.globals, atom, value, cache, strict);
        if result.is_ok() && root_declared {
            self.set_property_attributes(
                self.realm.globals,
                PropertyKey::string(atom),
                PropertyAttributes {
                    writable: true,
                    enumerable: true,
                    configurable: false,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        result
    }

    /// Annex B targets the VariableEnvironment directly; object environments
    /// and the block's lexical binding do not participate in this write.
    pub(in crate::vm) fn store_var_binding(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        slot: usize,
        value: Value,
    ) -> Result<(), JsError> {
        let atom = p.function(self.owner_view(owner).function() as usize).local_atoms[slot];
        if let Some(caller) = self.direct_eval_variable_caller(owner, atom) {
            if !self.store_direct_eval_var_binding(owner, atom, value) {
                // Sloppy SetMutableBinding recreates a deleted eval variable
                // in the selected VariableEnvironment, not the global object.
                self.owner_bindings_mut(caller)
                    .ok_or_else(|| JsError("invalid eval variable environment".into()))?
                    .push((atom, value));
                self.note_dynamic_scope_name(atom);
            }
            return Ok(());
        }
        if self.global_object_var_atom(self.owner_view(owner), slot).is_some() {
            self.set_property_with_receiver(
                p,
                self.realm.globals,
                atom,
                value,
                self.realm.globals,
            )?;
            return Ok(());
        }
        if !self.store_owner_slot(owner, slot, value) {
            return Err(JsError("invalid variable binding".into()));
        }
        Ok(())
    }
}
