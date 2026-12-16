//! Vm environment: binding access.

use crate::heap::EnvironmentRead;
use super::*;
use crate::bytecode::RootSlotRule;
use super::super::program_store::RootBindingHint;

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
            let program = &self.heap.scope_view(*scope).program();
            if *function != u32::MAX
                && let Some(environment_program) = program.and_then(|program| {
                    self.programs
                        .get(super::super::program_store::ProgramId::from_raw(program))
                })
                && let Some(slot) = self.own_binding_slot(&environment_program, *function, atom)
                && slot < self.heap.environment_runs.len(*slots)
            {
                return Some((env, slot));
            }
            env = *parent;
        }
        None
    }

    /// Deletes `atom` from the bindings the activation `owner` reaches: `Some(false)` for a binding a
    /// deletion fails on, `Some(true)` once deleted, `None` when no environment binding holds it.
    pub(in crate::vm) fn delete_environment_binding(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        atom: Atom,
    ) -> Option<bool> {
        let caller = self.owner_view(owner);
        if self.own_binding_slot(p, caller.function(), atom).is_some() {
            return Some(false);
        }
        if let Some(index) = self
            .own_dynamic_bindings(caller)?
            .iter()
            .rposition(|(candidate, _)| *candidate == atom)
        {
            self.owner_bindings_mut(owner)?.remove(index);
            return Some(true);
        }
        if self.name_binding(caller, atom).is_some() && self.dynamic_binding(caller, atom).is_none()
        {
            return Some(false);
        }
        let env = caller.environment();
        let static_owner = self
            .outer_environment_binding(env, atom)
            .map(|(env, _)| env);
        self.delete_chain_dynamic_binding(env, atom, static_owner)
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
    /// nothing: a global var held as a data property of the global object (its cached hint,
    /// else `Vm::plain_named_get`), or an initialized retained global lexical binding (its cached
    /// index, else the realm's record). `None` for any other projection or read. A miss reads
    /// the binding by name and refills the slot's hint (`refill_root_binding`).
    pub fn plain_projected_root_binding(&self, env: Value, slot: u16) -> Option<Value> {
        let crate::heap::EnvironmentRecord { function, scope, .. } = self.heap.environment(env)?;
        if *function != super::super::ROOT_FUNCTION_ID {
            return None;
        }
        let owner_id = self
            .heap
            .scope_view(*scope)
            .program()
            .map_or(self.active.program, super::super::ProgramId::from_raw);
        match self.programs.root_binding_hint(owner_id, slot) {
            RootBindingHint::Var(hint) if self.eval.direct_var_program != Some(owner_id) => {
                if let Some(value) = self.global_field_hint_hit(hint) {
                    return Some(value);
                }
            }
            RootBindingHint::Lexical(index) => {
                if let RootSlotRule::GlobalLexical(atom) = self.programs.root_slot(owner_id, slot)
                    && let Some(value) = self.global_lexical_at(atom, index)
                {
                    return Some(value);
                }
            }
            RootBindingHint::Var(_) | RootBindingHint::Unknown => {}
        }
        self.refill_root_binding(owner_id, slot)
    }

    /// The by-name read of root `slot` of `owner` that `plain_projected_root_binding` misses on,
    /// which fills the slot's hint with the global object property or realm index it found.
    fn refill_root_binding(&self, owner: super::super::ProgramId, slot: u16) -> Option<Value> {
        match self.programs.root_slot(owner, slot) {
            RootSlotRule::GlobalVar(atom) if self.eval.direct_var_program != Some(owner) => {
                let hint = self.own_data_field_hint::<false>(self.realm.globals, atom);
                self.programs.set_root_binding_hint(
                    owner,
                    slot,
                    hint.map_or(RootBindingHint::Unknown, RootBindingHint::Var),
                );
                self.plain_named_get(self.realm.globals, atom)
            }
            RootSlotRule::GlobalLexical(atom) => {
                if let Some(index) = self
                    .realm.binding_index(atom)
                    .and_then(|index| u16::try_from(index).ok())
                {
                    self.programs
                        .set_root_binding_hint(owner, slot, RootBindingHint::Lexical(index));
                }
                self.realm.binding(atom)
                    .filter(|value| !value.is_deleted())
            }
            RootSlotRule::GlobalVar(_) | RootSlotRule::Binding | RootSlotRule::Import => None,
        }
    }

    /// The capture write when the binding is an initialized slot of a nested function's own
    /// environment in the executing program, and neither that function's self binding nor a
    /// parameter aliased by a mapped `arguments` object: then the slot write is the whole
    /// store. Root bindings, with-object layers and everything else return false for
    /// `store_environment_binding`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
        debug_assert_eq!(program, self.active.program);
        let scope = self.heap.scope_view(*scope);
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

    /// Whether a store to every slot of `env` in the executing program is the whole write
    /// (`environment_admits_every_direct_store`).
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
        let scope = self.heap.scope_view(*scope);
        environment_admits_every_direct_store(p, &self.programs, program, *function, scope)
    }
}
