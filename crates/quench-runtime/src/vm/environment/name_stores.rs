//! Vm environment: name stores.

use super::*;
use crate::staged::{Sloppy, Strict, Strictness};

mod global_targets;

/// The name of local `slot` of `function` in `owner`, `None` when there is none.
fn local_slot_atom(owner: &ResidualProgram, function: u32, slot: u16) -> Option<Atom> {
    owner
        .function_get(function as usize)
        .and_then(|metadata| metadata.local_atoms.get(usize::from(slot)))
        .copied()
}

impl Vm {
    pub(in crate::vm) fn store_name_binding<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        binding: crate::bytecode::EvalBinding,
        value: Value,
    ) -> Result<(), JsError> {
        self.load_name_binding(p, owner, binding)?;
        if !self.check_named_binding_assignment::<S>(p, binding.kind)? {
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

    #[quench_macros::test_visible]
    pub(in crate::vm) fn store_resolved_name<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        if object == self.realm.globals
            && self.names_resolve_to_global_object(
                p,
                VarOwner::Frame(self.frames.len().saturating_sub(1)),
                atom,
            )
        {
            return self.store_resolved_global::<S>(p, atom, value);
        }
        if object == UNRESOLVABLE_NAME_REFERENCE {
            return self.store_unresolvable_name::<S>(p, atom, value);
        }
        if object == GLOBAL_LEXICAL_NAME_REFERENCE {
            return self.store_global_lexical_assignment(p, atom, value);
        }
        if let Some((environment, slot, kind)) = self.binding_reference(object) {
            return self.store_referenced_binding::<S>(p, environment, slot, kind, value);
        }
        if let Some(stored) = self.store_dynamic_scope_name::<S>(p, object, atom, value) {
            return stored;
        }
        let key = self.heap.alloc_string(self.atom_name(atom).into());
        // ResolveName has already selected a non-global object environment.
        // Preserve that reference even if evaluating the RHS removed the
        // binding before PutValue (the specification's captured Reference).
        if object != self.realm.globals {
            return self.store_object_environment_name::<S>(p, object, key, atom, value);
        }
        self.store_global_name::<S>(p, object, key, atom, value)
    }

    /// A store to a name no scope declares: a ReferenceError in strict code, else a sloppy
    /// property of the global object.
    fn store_unresolvable_name<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        if S::STRICT {
            Err(self.name_not_defined(p, atom))
        } else {
            self.set_property_with_program_mode::<Sloppy>(p, self.realm.globals, atom, value)
        }
    }

    /// A store to the environment binding a binding reference names: its initialization is checked
    /// (`check_named_binding_assignment`) after its current value loads.
    fn store_referenced_binding<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        environment: Value,
        slot: u16,
        kind: crate::bytecode::LexicalBindingKind,
        value: Value,
    ) -> Result<(), JsError> {
        self.load_environment_binding(p, environment, slot)?;
        if !self.check_named_binding_assignment::<S>(p, kind)? {
            return Ok(());
        }
        self.store_environment_binding(
            p,
            VarOwner::Frame(self.frames.len() - 1),
            environment,
            slot,
            value,
        )
    }

    /// A store to environment slot `slot` of `env`, in the strictness of the running function of `activation`.
    pub(super) fn store_environment_binding(
        &mut self,
        p: &ResidualProgram,
        activation: VarOwner,
        env: Value,
        slot: u16,
        value: Value,
    ) -> Result<(), JsError> {
        let running = p.function(self.owner_view(activation).function() as usize);
        match running.strict {
            true => self.store_environment_binding_as::<Strict>(p, activation, env, slot, value),
            false => self.store_environment_binding_as::<Sloppy>(p, activation, env, slot, value),
        }
    }

    fn store_environment_binding_as<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        activation: VarOwner,
        env: Value,
        slot: u16,
        value: Value,
    ) -> Result<(), JsError> {
        let (function, program, deleted) = self.environment_slot_record(env, slot)?;
        let running = self.owner_view(activation);
        let running_program = running.program();
        let owner_id = program
            .map(super::super::ProgramId::from_raw)
            .unwrap_or(running_program);
        let owner_program = self.programs.get(owner_id);
        let owner = owner_program.as_deref().unwrap_or(p);
        let atom = local_slot_atom(owner, function, slot);
        if deleted {
            return Err(self.uninitialized_binding_error(p, atom.unwrap_or_default()));
        }
        if self.check_environment_store::<S>(p, owner, function, atom)? {
            return Ok(());
        }
        if let Some(atom) = self.root_global_var_atom(owner, owner_id, function, usize::from(slot))
        {
            return self.store_root_global_var::<S>(p, atom, value);
        }
        let slot_index = usize::from(slot);
        self.write_environment_slot(env, slot_index, value)?;
        self.store_environment_mapped_argument(owner, function, env, slot_index, value);
        self.mirror_root_binding_store::<S>(p, owner, function, atom, value)
    }

    /// A store to a script's root `var`, which the global object holds: a global variable binding, or
    /// else the global object's property.
    fn store_root_global_var<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        if !self.store_global_var_binding::<S>(p, atom, value)? {
            self.set_property_with_program_mode::<S>(p, self.realm.globals, atom, value)?;
        }
        Ok(())
    }

    /// Writes `value` to the environment record's `slot_index`, which must hold a slot.
    fn write_environment_slot(
        &mut self,
        env: Value,
        slot_index: usize,
        value: Value,
    ) -> Result<(), JsError> {
        let slot = self
            .heap
            .environment_slot_mut(env, slot_index)
            .ok_or_else(|| JsError("invalid capture slot".into()))?;
        *slot = value;
        Ok(())
    }

    /// The function, its program's id and whether the slot is deleted, of `slot` in environment `env`.
    fn environment_slot_record(
        &self,
        env: Value,
        slot: u16,
    ) -> Result<(u32, Option<u32>, bool), JsError> {
        match self.heap.environment(env) {
            Some(crate::heap::EnvironmentRecord {
                function, scope, ..
            }) => Ok((
                *function,
                self.heap.scope_view(*scope).program(),
                self.heap
                    .environment_slot(env, usize::from(slot))
                    .is_some_and(Value::is_deleted),
            )),
            _ => Err(JsError("invalid capture".into())),
        }
    }

    /// The checks a store to a binding of `function` runs before it writes: `Ok(true)` for a sloppy
    /// write to the function's own name (which is ignored), an error for a write to that name in
    /// strict code or to a constant, and `Ok(false)` for a store that proceeds.
    fn check_environment_store<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        owner: &ResidualProgram,
        function: u32,
        atom: Option<Atom>,
    ) -> Result<bool, JsError> {
        if atom.is_some_and(|atom| self.is_self_binding(atom)) {
            if S::STRICT {
                return Err(self.type_error(p, "assignment to function name binding".into()));
            }
            return Ok(true);
        }
        if atom.is_some_and(|atom| {
            owner
                .function(function as usize)
                .global_immutable_atoms()
                .contains(&atom)
        }) {
            return Err(self.expected_error(p, Expected::AssignmentToConstantVariable));
        }
        Ok(false)
    }

    /// Mirrors a store to a root binding onto the global object, unless the root's global lexical
    /// record or a root local var binding holds the name.
    fn mirror_root_binding_store<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        owner: &ResidualProgram,
        function: u32,
        atom: Option<Atom>,
        value: Value,
    ) -> Result<(), JsError> {
        if function == 0
            && let Some(atom) = atom
            && !owner.function(0).declares_global_lexical(atom)
            && !self.root_local_var_binding(owner, function, atom)
        {
            self.set_property_with_program_mode::<S>(p, self.realm.globals, atom, value)?;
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
        match self.owner_is_strict(p, owner) {
            true => self.store_name_as::<Strict>(p, owner, atom, value, cache, initializing),
            false => self.store_name_as::<Sloppy>(p, owner, atom, value, cache, initializing),
        }
    }

    /// `store_name` in the strictness `S` of the owner's function.
    fn store_name_as<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
        value: Value,
        cache: u16,
        initializing: bool,
    ) -> Result<(), JsError> {
        let name = self.atom_name(atom).to_owned();
        if !name.starts_with('\0') && self.store_scoped_name::<S>(p, owner, atom, value, initializing)? {
            return Ok(());
        }
        if self.store_global_var_binding::<S>(p, atom, value)? {
            return Ok(());
        }
        self.store_global_object_name::<S>(
            p,
            owner,
            atom,
            value,
            cache,
            initializing,
            name.starts_with('\0'),
        )
    }

    /// A store to a name no scope binds: the global object's property, which a script's root var
    /// declares. `internal` names (`\0`-prefixed) are not checked for a global binding.
    fn store_global_object_name<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
        value: Value,
        cache: u16,
        initializing: bool,
        internal: bool,
    ) -> Result<(), JsError> {
        let root_declared = self.owner_view(owner).function() == super::super::ROOT_FUNCTION_ID
            && self.root_declares_binding(p, atom);
        if root_declared
            && self.own_property(self.realm.globals, atom).is_none()
            && self
                .object_data(self.realm.globals)
                .is_some_and(|object| !object.is_extensible(&self.heap.extras_arena))
        {
            return Ok(());
        }
        if S::STRICT && !initializing && !internal {
            self.require_global_assignment_binding(p, atom)?;
        }
        let result = self.set_field_cached::<S>(p, self.realm.globals, atom, value, cache);
        if result.is_ok() && root_declared {
            self.define_root_global_attributes(atom);
        }
        result
    }

    /// The attributes of a root `var` the global object holds: writable and enumerable, not configurable.
    fn define_root_global_attributes(&mut self, atom: Atom) {
        self.set_property_attributes(
            self.realm.globals,
            PropertyKey::string(atom),
            PropertyAttributes::data(true, true, false),
        );
    }

    /// A store to a name the running scope binds before the global object: the `with` objects, eval's
    /// bindings, the frame's locals and the outer scopes. `Ok(false)` when none of them binds `atom`.
    fn store_scoped_name<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
        value: Value,
        initializing: bool,
    ) -> Result<bool, JsError> {
        let function = self.owner_view(owner).function();
        if self.store_with_binding::<S>(p, owner, atom, value)? {
            return Ok(true);
        }
        if let Some((caller, binding)) = self.direct_eval_catch_binding(owner, atom) {
            self.store_catch_binding(caller, binding, value)?;
            return Ok(true);
        }
        if self.store_direct_eval_var_binding(owner, atom, value) {
            return Ok(true);
        }
        if self.store_owner_binding(owner, atom, value) {
            return Ok(true);
        }
        if self.store_frame_local_name::<S>(p, owner, function, atom, value, initializing)? {
            return Ok(true);
        }
        if self.store_outer_dynamic_binding(owner, atom, value) {
            return Ok(true);
        }
        self.store_declared_outer_name::<S>(p, owner, function, atom, value)
    }

    /// A store to a local of the frame `owner` whose `function` declares `atom` (`false` for any other
    /// name): a constant is refused unless it is initialized, a function's own name is ignored.
    fn store_frame_local_name<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        function: u32,
        atom: Atom,
        value: Value,
        initializing: bool,
    ) -> Result<bool, JsError> {
        if let Some(slot) = self.own_binding_slot(p, function, atom) {
            if p.function(function as usize)
                .global_immutable_atoms()
                .contains(&atom)
                && !initializing
            {
                return Err(self.expected_error(p, Expected::AssignmentToConstantVariable));
            }
            let binding = p.function(function as usize).local_atoms[slot];
            if self.is_self_binding(binding) {
                if S::STRICT {
                    return Err(self.type_error(p, "assignment to function name binding".into()));
                }
                return Ok(true);
            }
            if let Some(binding) = self.owner_binding_mut(p, owner, slot) {
                *binding = value;
            }
            self.mapped_argument_store(p, owner, slot, value);
            return Ok(true);
        }
        Ok(false)
    }

    /// A store to a name an enclosing scope declares: a name binding, a global lexical declaration,
    /// or a binding of a captured parent environment. `Ok(false)` when none of them holds `atom`.
    fn store_declared_outer_name<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        function: u32,
        atom: Atom,
        value: Value,
    ) -> Result<bool, JsError> {
        if let Some(binding) = self.name_binding(self.owner_view(owner), atom) {
            self.store_name_binding::<S>(p, owner, binding, value)?;
            return Ok(true);
        }
        if self.realm.declares(atom) {
            self.store_global_lexical_assignment(p, atom, value)?;
            return Ok(true);
        }
        if let Some((env, slot)) = self.outer_environment_binding(
            self.captured_parent_environment(self.owner_view(owner)),
            atom,
        ) {
            self.store_environment_binding(p, owner, env, slot as u16, value)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Stores `value` into the property `atom` of the global object, which a global var binding is.
    fn store_global_object_var(
        &mut self,
        p: &ResidualProgram,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        self.set_property_with_receiver(p, self.realm.globals, atom, value, self.realm.globals)?;
        Ok(())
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
        let atom = p
            .function(self.owner_view(owner).function() as usize)
            .local_atoms[slot];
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
        if self
            .global_object_var_atom(self.owner_view(owner), slot)
            .is_some()
        {
            return self.store_global_object_var(p, atom, value);
        }
        if !self.store_owner_slot(owner, slot, value) {
            return Err(JsError("invalid variable binding".into()));
        }
        Ok(())
    }
}
