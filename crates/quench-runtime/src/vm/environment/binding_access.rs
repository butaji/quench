//! Vm environment: binding access.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn outer_environment_binding(
        &self,
        mut env: Value,
        atom: Atom,
    ) -> Option<(Value, usize)> {
        while let Some(crate::heap::EnvironmentRecord {
            parent,
            function,
            slots,
            scope,
        }) = self.heap.environment(env)
        {
            let program = &scope.program();
            if *function != u32::MAX
                && let Some(environment_program) = program.and_then(|program| {
                    self.programs
                        .get(super::super::program_store::ProgramId::from_raw(program))
                })
                && let Some(metadata) = environment_program.function_get(*function as usize)
                && if *function == super::super::ROOT_FUNCTION_ID {
                    metadata.declares_global_lexical(atom)
                        || self.root_local_var_binding(&environment_program, *function, atom)
                } else {
                    metadata.declares_environment_atom(atom)
                }
                && let Some(slot) = self.local_binding_slot(&environment_program, *function, atom)
                && slot < slots.len()
            {
                return Some((env, slot));
            }
            env = *parent;
        }
        None
    }

    pub(in crate::vm) fn delete_environment_binding(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        atom: Atom,
    ) -> Option<bool> {
        let activation = self.frames.get(frame)?;
        let metadata = p.function_get(activation.function as usize)?;
        if self.declares_local_binding(p, activation.function, metadata, atom) {
            return Some(false);
        }
        let caller = self.frame_caller(frame);
        if let Some(index) = self
            .own_dynamic_bindings(caller)?
            .iter()
            .rposition(|(candidate, _)| *candidate == atom)
        {
            self.owner_bindings_mut(VarOwner::Frame(frame))?
                .remove(index);
            return Some(true);
        }
        if self.name_binding(caller, atom).is_some() && self.dynamic_binding(caller, atom).is_none()
        {
            return Some(false);
        }
        let env = self.frames[frame].env;
        let static_owner = self
            .outer_environment_binding(env, atom)
            .map(|(env, _)| env);
        self.delete_chain_dynamic_binding(env, atom, static_owner)
    }

    /// Whether frame function `function`'s metadata declares `atom` as a local slot, which a deletion
    /// fails on.
    fn declares_local_binding(
        &self,
        p: &ResidualProgram,
        function: u32,
        metadata: &crate::bytecode::Function,
        atom: Atom,
    ) -> bool {
        (metadata.declares_environment_atom(atom)
            || metadata.declares_global_lexical(atom)
            || self.root_local_var_binding(p, function, atom))
            && self.local_binding_slot(p, function, atom).is_some()
    }

    /// Deletes `atom` from the dynamic bindings of the environment chain from `env`, stopping at the
    /// static owner (which a deletion fails on): `Some(true)` when deleted, `None` for an unknown record.
    fn delete_chain_dynamic_binding(
        &mut self,
        mut env: Value,
        atom: Atom,
        static_owner: Option<Value>,
    ) -> Option<bool> {
        while let Some(crate::heap::EnvironmentRecord { parent, .. }) = self.heap.environment(env) {
            let dynamic_bindings = self.heap.environment_bindings(env)?;
            if static_owner == Some(env) {
                return Some(false);
            }
            let parent = *parent;
            if let Some(index) = dynamic_bindings
                .iter()
                .rposition(|(candidate, _)| *candidate == atom)
            {
                if let Some(dynamic_bindings) = self.heap.environment_bindings_mut(env) {
                    dynamic_bindings.remove(index);
                }
                return Some(true);
            }
            env = parent;
        }
        None
    }

    /// `load_projected_environment_binding` where reading runs no guest code and throws
    /// nothing: a global var held as a data property of the global object or its prototypes
    /// (`Vm::plain_named_get`), or an initialized retained global
    /// lexical binding (`root_global_lexical_value`). `None` for any other projection or
    /// read.
    pub fn plain_projected_root_binding(&self, env: Value, slot: u16) -> Option<Value> {
        let crate::heap::EnvironmentRecord {
            function, scope, ..
        } = self.heap.environment(env)?;
        let owner_id = scope
            .program()
            .map_or(self.active_program, super::super::ProgramId::from_raw);
        let owner = self.programs.residual(owner_id)?;
        if let Some(atom) = self.root_global_var_atom(owner, owner_id, *function, usize::from(slot))
        {
            return self.plain_named_get(self.realm.globals, atom);
        }
        self.root_global_lexical_value(owner, *function, usize::from(slot))
            .filter(|value| !value.is_deleted())
    }

    /// The capture write when the binding is an initialized slot of a nested function's own
    /// environment in the executing program, and neither that function's self binding nor a
    /// parameter aliased by a mapped `arguments` object: then the slot write is the whole
    /// store. Root bindings, with-object layers and everything else return false for
    /// `store_environment_binding`.
    #[inline(always)]
    pub fn direct_store_environment(
        &mut self,
        p: &ResidualProgram,
        program: super::super::ProgramId,
        env: Value,
        slot: u16,
        value: Value,
    ) -> bool {
        let Some(crate::heap::EnvironmentRecord {
            function, scope, ..
        }) = self.heap.environment(env)
        else {
            return false;
        };
        debug_assert_eq!(program, self.active_program);
        if !environment_admits_direct_store(p, program, *function, scope, slot)
            && !root_binding_store(&self.programs, program, *function, scope, slot)
        {
            return false;
        }
        let slot = usize::from(slot);
        match self.heap.environment_slot_mut(env, slot) {
            Some(binding) if !binding.is_deleted() => {
                *binding = value;
                true
            }
            _ => false,
        }
    }

    /// `direct_store_environment` of a slot `env` owns: one lookup, which also makes the
    /// write barrier's note, for the running frameless activation's own environment. A
    /// slot another environment holds, or one holding any marker (an uninitialized binding),
    /// returns `false` for the general store.
    #[inline(always)]
    pub fn direct_store_own_environment(
        &mut self,
        p: &ResidualProgram,
        program: super::super::ProgramId,
        env: Value,
        slot: u16,
        value: Value,
    ) -> bool {
        let Some(crate::heap::EnvironmentRecord {
            function,
            scope,
            slots,
            ..
        }) = self.heap.environment_mut(env)
        else {
            return false;
        };
        if !environment_admits_direct_store(p, program, *function, scope, slot)
            && !root_binding_store(&self.programs, program, *function, scope, slot)
        {
            return false;
        }
        match slots.owned_mut(usize::from(slot)) {
            Some(binding) if !binding.is_internal_marker() => {
                *binding = value;
                true
            }
            _ => false,
        }
    }

    /// Whether `environment_admits_direct_store` admits a store to every slot of `env` in
    /// the executing program: its function has no self binding and maps no parameter.
    pub fn admits_every_direct_store(
        &self,
        p: &ResidualProgram,
        program: super::super::ProgramId,
        env: Value,
    ) -> bool {
        let Some(crate::heap::EnvironmentRecord {
            function, scope, ..
        }) = self.heap.environment(env)
        else {
            return false;
        };
        direct_store_owner(p, program, *function, scope)
            .is_some_and(owner_admits_every_direct_store)
    }
}
